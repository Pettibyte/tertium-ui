import { expect, test } from '@playwright/test';
import { startRequest, type HostRequest, type Outcome } from '../src/requests.ts';

type Request = Pick<HostRequest, 'requestId' | 'pageInstanceId'>;
const ids: Request = { requestId: 1, pageInstanceId: 1 };

function run(document: Document, namespace: string | undefined, request: HostRequest): Promise<Outcome> {
  return new Promise(resolve => startRequest(document, namespace, request, resolve));
}

function withStorage(localStorage: Partial<Storage>): Document {
  return { defaultView: { localStorage } } as Document;
}

test('storage preserves JSON strings and isolates namespaces', async () => {
  const values = new Map<string, string>();
  const document = withStorage({
    getItem: key => values.get(key) ?? null,
    setItem: (key, value) => { values.set(key, value); },
    removeItem: key => { values.delete(key); },
  });
  const get = { ...ids, kind: 'storageGet', key: 'filter' } as const;
  const remove = { ...get, kind: 'storageRemove' } as const;
  expect(await run(document, 'appA', get)).toEqual({ kind: 'missing' });
  expect(await run(document, 'appA', { ...get, kind: 'storageSet', value: 'null' })).toEqual({ kind: 'ok' });
  expect(await run(document, 'appB', get)).toEqual({ kind: 'missing' });
  expect(await run(document, 'appA', get)).toEqual({ kind: 'ok', value: 'null' });
  expect(await run(document, 'appA', remove)).toEqual({ kind: 'ok' });
  expect(await run(document, 'appA', get)).toEqual({ kind: 'missing' });
  expect(await run(document, 'appA', remove)).toEqual({ kind: 'ok' });
});

test('storage reports quota and unavailable outcomes', async () => {
  const quota = withStorage({ setItem: () => { throw new DOMException('', 'QuotaExceededError'); } });
  const blocked = withStorage({ getItem: () => { throw new DOMException('', 'SecurityError'); } });
  expect(await run(quota, 'app', { ...ids, kind: 'storageSet', key: 'filter', value: '1' })).toEqual({ kind: 'error', code: 'quota' });
  expect(await run(blocked, 'app', { ...ids, kind: 'storageGet', key: 'filter' })).toEqual({ kind: 'error', code: 'unavailable' });
  expect(await run(blocked, undefined, { ...ids, kind: 'storageGet', key: 'filter' })).toEqual({ kind: 'error', code: 'unavailable' });
});

test('delay completion can be cancelled', async () => {
  const document = withStorage({});
  let completed = false;
  const request = { ...ids, kind: 'delay', ms: 0 } as const;
  const cancel = startRequest(document, undefined, request, () => { completed = true; });
  cancel();
  expect(await run(document, undefined, request)).toEqual({ kind: 'ok' });
  expect(completed).toBe(false);
});
