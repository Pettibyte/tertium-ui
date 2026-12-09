/** Adapts the Tertium app session to the upstream React renderer. */
import { A2uiSurface, type ReactCatalogComponent } from '@a2ui/react';
import { batchWrite, DataModel, MessageProcessor, type ActionPayload, type SurfaceModel } from '@a2ui/web_core';
import { basicCatalog } from '@a2ui/web_core/catalogs/basic/v1';
import { flushSync } from 'react-dom';
import { createRoot, type Root } from 'react-dom/client';
import { startRequest, type HostRequest, type Outcome } from '../requests.ts';
import { tertiumCatalog } from './visibility.tsx';

/** Version the Web adapter requests when it opens an app session. */
export const APP_SESSION_VERSION = 2;
const A2UI_VERSION = '1.0';
const MAX_QUEUED_EVENTS = 256;

type ModelPatch = { pageInstanceId: number; surfaceId: string; path: string; value: unknown };
type Batch = { sessionId: number; sequence: number; updates: ModelPatch[]; requests: HostRequest[] };
type Snapshot = {
  sessionId: number;
  sequence: number;
  pageInstanceId: number;
  surfaceJson: string;
  rustSeeded: boolean;
  model: Record<string, unknown>;
};
type Event =
  | ({ kind: 'action'; pageInstanceId: number } & Pick<ActionPayload, 'name' | 'surfaceId' | 'sourceComponentId' | 'context'>)
  | { kind: 'attached'; pageInstanceId: number }
  | { kind: 'lifecycle'; foreground: boolean }
  | { kind: 'result'; sessionId: number; pageInstanceId: number; requestId: number; requestKind: HostRequest['kind']; outcome: Outcome }
  | { kind: 'tick' };

/** JSON interface exposed by the Web session binding. The host owns close and free. */
export type AppSession = {
  snapshot_json(): string;
  dispatch_event_json(event: string): string;
  recover_json(watermark: number): string;
  reopen_json?(): string;
  set_session_id?(id: number): void;
  close(): void;
  free(): void;
};

/** Callable session cleanup with controls for recreating the view or testing a fresh page. */
export type MountedApp = (() => void) & {
  /** Attach a view to the current page if there is no view. */
  attach(): void;
  /** Unmount the view, keeping the session, model and pending requests. */
  detach(): void;
  /** Queue a fresh instance of the startup page. Requires a test-enabled session. */
  reopenForTest(): void;
};

function readSnapshot(json: string): Snapshot {
  const snapshot: Snapshot = JSON.parse(json);
  if (![snapshot.sessionId, snapshot.sequence, snapshot.pageInstanceId].every(isCounter) || !isObject(snapshot.model)) {
    throw new Error('Invalid Tertium session snapshot');
  }
  return snapshot;
}

function isCounter(value: number): boolean {
  return Number.isSafeInteger(value) && value >= 0;
}

function isObject(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === 'object' && !Array.isArray(value);
}

function childPath(path: string, key: string): string {
  return `${path}/${key.replaceAll('~', '~0').replaceAll('/', '~1')}`;
}

/** Mount a session. The checked screen override is for preview; namespace enables storage. */
export function mountApp(container: HTMLElement, session: AppSession, previewScreen?: string, namespace?: string): MountedApp {
  const document = container.ownerDocument;
  type Processor = MessageProcessor<ReactCatalogComponent>;
  let processor: Processor | undefined;
  let surface: SurfaceModel<ReactCatalogComponent>;
  // The last host-written model has no local edits. Compare against it during recovery only.
  let baseline: DataModel;
  let root: Root | undefined;
  let sessionId: number;
  let pageInstanceId: number;
  let watermark: number;
  let foreground: boolean | undefined;
  let closed = false;
  let draining = false;
  const queue: (Event | { kind: 'reopen' })[] = [];
  const pending = new Map<number, { cancel: () => void }>();

  function apply(message: unknown) {
    const errors = processor!.processMessagesWithErrors(message);
    if (errors.length > 0) throw new Error(`A2UI rejected a message: ${JSON.stringify(errors)}`);
  }

  function write(path: string, value: unknown) {
    apply({ version: A2UI_VERSION, updateDataModel: { surfaceId: surface.id, path, value } });
    baseline.set(path, value);
  }

  function applySnapshotModel(snapshot: Snapshot, recovering: boolean) {
    function reconcile(path: string, value: unknown) {
      const live: unknown = surface.dataModel.get(path);
      const previous: unknown = baseline.get(path);
      const edited = JSON.stringify(live) !== JSON.stringify(previous);
      if (isObject(value) && (!snapshot.rustSeeded || edited) && (isObject(live) || live === undefined)) {
        // Descend through partial legacy snapshots and objects containing live drafts.
        const keys = new Set(Object.keys(value));
        if (snapshot.rustSeeded && isObject(previous)) {
          for (const key of Object.keys(previous)) keys.add(key);
        }
        for (const key of keys) {
          reconcile(childPath(path, key), Object.hasOwn(value, key) ? value[key] : null);
        }
      } else if (!edited) {
        write(path, value);
      } else {
        // Keep the live value, but record what the runtime now owns for later comparisons.
        baseline.set(path, value);
      }
    }

    batchWrite(() => {
      for (const [key, value] of Object.entries(snapshot.model)) {
        const path = childPath('', key);
        if (recovering) reconcile(path, value);
        else write(path, value);
      }
    });
  }

  function openPage(snapshot: Snapshot) {
    pageInstanceId = snapshot.pageInstanceId;
    watermark = snapshot.sequence;
    const page = pageInstanceId;
    processor = new MessageProcessor<ReactCatalogComponent>([basicCatalog, tertiumCatalog], (action) => {
      const { name, surfaceId, sourceComponentId, context } = action;
      enqueue({ kind: 'action', pageInstanceId: page, name, surfaceId, sourceComponentId, context });
    });
    apply(JSON.parse(previewScreen ?? snapshot.surfaceJson));
    const [opened] = processor.getSurfaces().values();
    if (!opened) throw new Error('The Tertium app session did not open a surface');
    surface = opened;
    baseline = new DataModel(surface.dataModel.get('/'));
    // The checked screen owns legacy JSON seed values; the snapshot owns Rust seed values.
    if (snapshot.rustSeeded) applySnapshotModel(snapshot, false);
  }

  function handOff(request: HostRequest) {
    const id = request.requestId;
    // Entry identity also guards against a late callback for a reused request ID.
    const entry = { cancel: () => {} };
    if (pending.has(id)) throw new Error('Duplicate pending Tertium request');
    pending.set(id, entry);
    function complete(outcome: Outcome) {
      if (closed || pending.get(id) !== entry) return;
      pending.delete(id);
      enqueue({ kind: 'result', sessionId, pageInstanceId: request.pageInstanceId, requestId: id, requestKind: request.kind, outcome });
    }
    try {
      entry.cancel = startRequest(document, namespace, request, complete);
    } catch {
      complete({ kind: 'error', code: 'unavailable' });
    }
  }

  function dispatch(event: Event) {
    if ('pageInstanceId' in event && event.pageInstanceId !== pageInstanceId) return;
    const batch: Batch = JSON.parse(session.dispatch_event_json(JSON.stringify(event)));
    if (batch.sessionId !== sessionId) return;
    if (!isCounter(batch.sequence)) throw new Error('Invalid Tertium batch sequence');
    if (batch.sequence <= watermark) return;
    if (batch.sequence !== watermark + 1) {
      const snapshot = readSnapshot(session.recover_json(watermark));
      if (snapshot.sessionId !== sessionId || snapshot.pageInstanceId !== pageInstanceId || snapshot.sequence < batch.sequence) {
        throw new Error('Invalid Tertium recovery snapshot');
      }
      applySnapshotModel(snapshot, true);
      watermark = snapshot.sequence;
      // The runtime interrupts skipped requests. Poll their futures before dispatch resumes.
      queue.unshift({ kind: 'tick' });
      return;
    }

    batchWrite(() => {
      for (const update of batch.updates) {
        if (update.pageInstanceId !== pageInstanceId) continue;
        if (update.surfaceId !== surface.id) throw new Error('Unknown Tertium surface');
        write(update.path, update.value);
      }
    });
    for (const request of batch.requests) {
      if (request.pageInstanceId === pageInstanceId) handOff(request);
    }
    // Adapter starts above can queue results, but no result can dispatch before this commit.
    if (!closed) watermark = batch.sequence;
  }

  function enqueue(event: (typeof queue)[number]) {
    if (closed) return;
    if (queue.length >= MAX_QUEUED_EVENTS) {
      close();
      throw new Error('Tertium event queue is full');
    }
    queue.push(event);
    if (draining) return;
    draining = true;
    queueMicrotask(() => {
      try {
        while (!closed && queue.length > 0) {
          const next = queue.shift()!;
          if (next.kind === 'reopen') reopen();
          else dispatch(next);
        }
      } catch (error) {
        close();
        throw error;
      } finally {
        draining = false;
      }
    });
  }

  function visibilityChanged() {
    const next = document.visibilityState === 'visible';
    if (next === foreground) return;
    foreground = next;
    enqueue({ kind: 'lifecycle', foreground });
  }

  function attach() {
    if (closed || root) return;
    const view = createRoot(container);
    root = view;
    // The attached event can start load. Commit the initial view before queuing it.
    flushSync(() => view.render(<div data-tertium-app tabIndex={-1}><A2uiSurface surface={surface} /></div>));
    enqueue({ kind: 'attached', pageInstanceId });
  }

  function detach() {
    const view = root;
    root = undefined;
    view?.unmount();
  }

  function abortRequests() {
    for (const entry of pending.values()) entry.cancel();
    pending.clear();
  }

  function reopen() {
    const attached = root !== undefined;
    const snapshot = readSnapshot(session.reopen_json!());
    if (snapshot.sessionId !== sessionId || snapshot.pageInstanceId === pageInstanceId || snapshot.sequence < watermark) {
      throw new Error('Invalid Tertium reopened page');
    }
    // Rust invalidates the old page before the host cancels its requests and removes its view.
    abortRequests();
    detach();
    processor?.dispose();
    openPage(snapshot);
    if (attached) attach();
  }

  function close() {
    if (closed) return;
    closed = true;
    queue.length = 0;
    document.removeEventListener('visibilitychange', visibilityChanged);
    try {
      session.close();
    } finally {
      try {
        abortRequests();
        try {
          detach();
        } finally {
          processor?.dispose();
        }
      } finally {
        session.free();
      }
    }
  }

  try {
    // WASM restarts on reload, so use a browser-generated ID instead of its reset counter.
    if (session.set_session_id) {
      session.set_session_id(crypto.getRandomValues(new Uint32Array(1))[0]);
    }
    const snapshot = readSnapshot(session.snapshot_json());
    sessionId = snapshot.sessionId;
    openPage(snapshot);
    document.addEventListener('visibilitychange', visibilityChanged);
    visibilityChanged();
    attach();
  } catch (error) {
    close();
    throw error;
  }

  return Object.assign(close, {
    attach,
    detach,
    reopenForTest() {
      if (closed) return;
      if (!session.reopen_json) throw new Error('This Tertium session cannot reopen its startup page');
      enqueue({ kind: 'reopen' });
    },
  });
}
