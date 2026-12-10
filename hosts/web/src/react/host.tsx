/** Adapts the Tertium app session to the upstream React renderer. */
import { A2uiSurface, type ReactCatalogComponent } from '@a2ui/react';
import { batchWrite, DataModel, MessageProcessor, type ActionPayload, type Catalog, type SurfaceModel } from '@a2ui/web_core';
import { flushSync } from 'react-dom';
import { createRoot, type Root } from 'react-dom/client';
import { startRequest, type HostRequest, type Outcome } from '../requests.ts';
import { mountShell, type HistoryMode, type ShellOptions } from './shell.ts';
import { builtInCatalogs } from './catalogs.ts';
import { mountTheme, type ThemeOptions } from './theme.ts';

/** Version the Web adapter requests when it opens an app session. */
export const APP_SESSION_VERSION = 3;
const A2UI_VERSION = '1.0';
const MAX_QUEUED_EVENTS = 256;

type ModelPatch = { pageInstanceId: number; surfaceId: string; path: string; value: unknown };
type Batch = {
  sessionId: number;
  sequence: number;
  updates: ModelPatch[];
  requests: HostRequest[];
  routeRequest?: { requestId: number; path: string; mode: HistoryMode };
  routePage?: { path: string; pattern?: string; state: 'page' | 'notFound' | 'forbidden'; page?: Snapshot };
};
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
  | { kind: 'tick' }
  | { kind: 'startup'; path: string | null }
  | { kind: 'navigate'; path: string; mode: HistoryMode }
  | { kind: 'routeCommit'; requestId: number };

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
  /** Open a local URL in this session. Pass `replace` to reuse the current history entry. */
  navigate(url: string, replace?: boolean): void;
  /** Queue a fresh page instance. Requires a test-enabled session. */
  reopenForTest(): void;
};

function checkedSnapshot(snapshot: Snapshot | undefined): Snapshot {
  if (!snapshot || ![snapshot.sessionId, snapshot.sequence, snapshot.pageInstanceId].every(isCounter) || !isObject(snapshot.model)) {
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

/** Runtime catalogs and theme settings from the generated Web entry point. */
export type WebOptions = { catalogs?: Catalog<ReactCatalogComponent>[]; theme?: ThemeOptions };

/** Mount a session. Preview uses checked screens; namespace enables storage. Pass shell options for a routed session. */
export function mountApp(
  container: HTMLElement,
  session: AppSession,
  previewScreen?: string | Readonly<Record<string, string>>,
  namespace?: string,
  shellOptions?: ShellOptions,
  { catalogs = builtInCatalogs, theme }: WebOptions = {},
): MountedApp {
  const document = container.ownerDocument;
  type Processor = MessageProcessor<ReactCatalogComponent>;
  let processor: Processor | undefined;
  let surface: SurfaceModel<ReactCatalogComponent>;
  // The last host-written model has no local edits. Compare against it during recovery only.
  let baseline: DataModel;
  let root: Root | undefined;
  let shell: ReturnType<typeof mountShell> | undefined;
  let unmountTheme: (() => void) | undefined;
  let sessionId: number | undefined;
  // Rust tags pre-page startup requests with zero.
  let pageInstanceId: number | undefined = 0;
  let watermark = 0;
  let routePattern: string | undefined;
  let viewAttached = true;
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
    processor = new MessageProcessor<ReactCatalogComponent>(catalogs, (action) => {
      const { name, surfaceId, sourceComponentId, context } = action;
      enqueue({ kind: 'action', pageInstanceId: page, name, surfaceId, sourceComponentId, context });
    });
    const override = typeof previewScreen === 'string'
      ? previewScreen
      : routePattern && previewScreen && Object.hasOwn(previewScreen, routePattern)
        ? previewScreen[routePattern] : undefined;
    apply(JSON.parse(override ?? snapshot.surfaceJson));
    const [opened] = processor.getSurfaces().values();
    if (!opened) throw new Error('The Tertium app session did not open a surface');
    surface = opened;
    baseline = new DataModel(surface.dataModel.get('/'));
    // The checked screen owns legacy JSON seed values; the snapshot owns Rust seed values.
    if (snapshot.rustSeeded) applySnapshotModel(snapshot, false);
  }

  function handOff(request: HostRequest, sessionId: number) {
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
    // Legacy sessions provide their ID in the initial snapshot. Routed sessions can
    // start without a snapshot; trust the first ordered startup batch if unset.
    if (sessionId === undefined && event.kind === 'startup' && isCounter(batch.sessionId)) sessionId = batch.sessionId;
    if (event.kind === 'routeCommit' && (batch.sessionId !== sessionId || batch.sequence !== watermark + 1 || !batch.routePage)) {
      throw new Error('Tertium did not acknowledge the route commit');
    }
    if (batch.sessionId !== sessionId) return;
    if (!isCounter(batch.sequence)) throw new Error('Invalid Tertium batch sequence');
    if (batch.sequence <= watermark) return;
    if (batch.sequence !== watermark + 1) {
      if (!processor || batch.routeRequest || batch.routePage) throw new Error('Tertium route sequence gap');
      // Rust also refuses recovery if a skipped batch contained a route change.
      const snapshot = checkedSnapshot(JSON.parse(session.recover_json(watermark)));
      if (snapshot.sessionId !== sessionId || snapshot.pageInstanceId !== pageInstanceId || snapshot.sequence < batch.sequence) {
        throw new Error('Invalid Tertium recovery snapshot');
      }
      applySnapshotModel(snapshot, true);
      syncLanguage();
      watermark = snapshot.sequence;
      // The runtime interrupts skipped requests. Poll their futures before dispatch resumes.
      enqueue({ kind: 'tick' }, true);
      return;
    }

    if (batch.routePage) {
      if (event.kind !== 'routeCommit' || !shell || batch.routeRequest) throw new Error('Unexpected Tertium route commit');
      enterRoute(shell, batch.routePage, batch.sequence);
    }
    batchWrite(() => {
      for (const update of batch.updates) {
        if (update.pageInstanceId !== pageInstanceId) continue;
        if (!processor || update.surfaceId !== surface.id) throw new Error('Unknown Tertium surface');
        write(update.path, update.value);
      }
    });
    if (batch.updates.length > 0) syncLanguage();
    if (closed) return;
    for (const request of batch.requests) {
      if (request.pageInstanceId === pageInstanceId) handOff(request, batch.sessionId);
    }
    // Adapter starts above can queue results, but no result can dispatch before this commit.
    watermark = batch.sequence;
    if (batch.routeRequest) {
      if (!shell || !isCounter(batch.routeRequest.requestId)) throw new Error('Invalid Tertium route request');
      const { requestId, path, mode } = batch.routeRequest;
      shell.commitHistory(path, mode);
      // Report the commit before another event can supersede it. Never replay history.
      enqueue({ kind: 'routeCommit', requestId }, true);
    }
  }

  function enterRoute(shell: ReturnType<typeof mountShell>, route: NonNullable<Batch['routePage']>, sequence: number) {
    const oldPage = pageInstanceId;
    // The commit closed the old page in Rust. Only now cancel its host requests.
    clearPage();
    routePattern = route.pattern;
    switch (route.state) {
      case 'page': {
        const snapshot = checkedSnapshot(route.page);
        if (snapshot.sessionId !== sessionId || snapshot.sequence !== sequence || snapshot.pageInstanceId === 0 || snapshot.pageInstanceId === oldPage) {
          throw new Error('Invalid Tertium route snapshot');
        }
        openPage(snapshot);
        shell.showRoute(route.path, route.state);
        if (viewAttached) renderView(true);
        break;
      }
      case 'notFound':
      case 'forbidden':
        shell.showRoute(route.path, route.state);
        break;
      default: throw new Error('Invalid Tertium route state');
    }
  }

  function enqueue(event: (typeof queue)[number], next = false) {
    if (closed) return;
    if (queue.length >= MAX_QUEUED_EVENTS) {
      close();
      throw new Error('Tertium event queue is full');
    }
    if (next) queue.unshift(event);
    else queue.push(event);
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
    if (closed) return;
    viewAttached = true;
    renderView();
  }

  function syncLanguage() {
    const page = (shell?.outlet ?? container).querySelector<HTMLElement>('[data-tertium-app]');
    if (!page || !processor) return;
    // The app commits the content language. Do not keep a second locale in the host.
    const tag = baseline.get('/languageTag');
    let language: string | undefined;
    if (typeof tag === 'string') {
      try { [language] = Intl.getCanonicalLocales(tag); } catch { /* Inherit the document language. */ }
    }
    if (language) page.lang = language;
    else page.removeAttribute('lang');
  }

  function renderView(enteringRoute = false) {
    if (root || !processor || pageInstanceId === undefined) return;
    const outlet = shell?.outlet ?? container;
    const view = createRoot(outlet);
    root = view;
    // The attached event can start load. Commit the initial view before queuing it.
    flushSync(() => view.render(<div data-tertium-app tabIndex={-1}><A2uiSurface surface={surface} /></div>));
    syncLanguage();
    // A queued navigation must not overtake attachment of the newly committed route.
    enqueue({ kind: 'attached', pageInstanceId }, enteringRoute);
    if (enteringRoute) outlet.querySelector<HTMLElement>('[data-tertium-app]')?.focus();
  }

  function detach() {
    viewAttached = false;
    unmountView();
  }

  function unmountView() {
    const view = root;
    root = undefined;
    view?.unmount();
  }

  function abortRequests() {
    for (const entry of pending.values()) entry.cancel();
    pending.clear();
  }

  function clearPage() {
    abortRequests();
    try {
      unmountView();
    } finally {
      processor?.dispose();
      processor = undefined;
      pageInstanceId = undefined;
      shell?.outlet.replaceChildren();
    }
  }

  function reopen() {
    const snapshot = checkedSnapshot(JSON.parse(session.reopen_json!()));
    if (snapshot.sessionId !== sessionId || snapshot.pageInstanceId === pageInstanceId || snapshot.sequence < watermark) {
      throw new Error('Invalid Tertium reopened page');
    }
    // Rust invalidates the old page before the host cancels its requests and removes its view.
    clearPage();
    openPage(snapshot);
    if (viewAttached) renderView();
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
        clearPage();
      } finally {
        shell?.dispose();
        unmountTheme?.();
        session.free();
      }
    }
  }

  try {
    unmountTheme = mountTheme(container, theme);
    // WASM restarts on reload, so use a browser-generated ID instead of its reset counter.
    if (session.set_session_id) {
      sessionId = crypto.getRandomValues(new Uint32Array(1))[0];
      session.set_session_id(sessionId);
    }
    if (shellOptions) {
      shell = mountShell(container, shellOptions, (path, mode) => enqueue({ kind: 'navigate', path, mode }));
      enqueue({ kind: 'startup', path: shell.startupPath });
    } else {
      const snapshot = checkedSnapshot(JSON.parse(session.snapshot_json()));
      sessionId = snapshot.sessionId;
      openPage(snapshot);
    }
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
    navigate(url: string, replace = false) {
      if (closed) return;
      if (!shell) throw new Error('This Tertium session does not support navigation');
      const location = document.defaultView!.location;
      const destination = new URL(url, location.href);
      if (destination.protocol !== location.protocol || destination.origin !== location.origin) {
        throw new Error('Tertium navigation requires a local URL');
      }
      enqueue({ kind: 'navigate', path: destination.pathname, mode: replace ? 'replace' : 'push' });
    },
    reopenForTest() {
      if (closed) return;
      if (!session.reopen_json) throw new Error('This Tertium session cannot reopen its startup page');
      enqueue({ kind: 'reopen' });
    },
  });
}
