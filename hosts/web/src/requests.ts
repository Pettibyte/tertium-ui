/** Executes Web host requests without calling back into the WASM session. */
export type HostRequest = { pageInstanceId: number; requestId: number } & (
  | { kind: 'storageGet' | 'storageRemove'; key: string }
  | { kind: 'storageSet'; key: string; value: string }
  | { kind: 'delay'; ms: number }
);

/** Result of a Web host request. JSON values in storage remain strings on the wire. */
export type Outcome =
  | { kind: 'ok'; value?: string }
  | { kind: 'missing' }
  | { kind: 'error'; code: 'quota' | 'unavailable' | 'timeout' };

const TIMEOUT_MS = 10_000;

/** Start one request and return a cancellation function. Cancellation cannot undo a storage write. */
export function startRequest(
  document: Document,
  namespace: string | undefined,
  request: HostRequest,
  complete: (outcome: Outcome) => void,
): () => void {
  if (request.kind === 'delay') {
    const timer = setTimeout(
      () => complete(request.ms > TIMEOUT_MS ? { kind: 'error', code: 'timeout' } : { kind: 'ok' }),
      Math.min(request.ms, TIMEOUT_MS),
    );
    return () => clearTimeout(timer);
  }

  // JSON encoding keeps namespace/key pairs distinct, regardless of delimiters in either string.
  const key = `tertium:${JSON.stringify([namespace, request.key])}`;
  function storageOutcome(): Outcome {
    try {
      // The getter itself can throw, for example in a browser that blocks storage.
      const storage = namespace && document.defaultView?.localStorage;
      if (!storage) return { kind: 'error', code: 'unavailable' };
      switch (request.kind) {
        case 'storageGet': {
          const value = storage.getItem(key);
          return value === null ? { kind: 'missing' } : { kind: 'ok', value };
        }
        case 'storageSet':
          storage.setItem(key, request.value);
          return { kind: 'ok' };
        case 'storageRemove':
          storage.removeItem(key);
          return { kind: 'ok' };
        default:
          return { kind: 'error', code: 'unavailable' };
      }
    } catch (error) {
      const quota = request.kind === 'storageSet' && (error as { name?: string } | null)?.name === 'QuotaExceededError';
      const code = quota ? 'quota' : 'unavailable';
      return { kind: 'error', code };
    }
  }

  const outcome = storageOutcome();
  let cancelled = false;
  queueMicrotask(() => { if (!cancelled) complete(outcome); });
  return () => { cancelled = true; };
}
