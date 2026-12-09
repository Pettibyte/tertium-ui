/** Build and exercise the shared M3 sample outside the framework checkout. */
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { once } from 'node:events';
import { cp, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium, expect, firefox } from '@playwright/test';

const checkout = fileURLToPath(new URL('../../../', import.meta.url));
const cli = resolve(process.argv[2] ?? join(checkout, 'target/debug/ttm'));
const scratch = await mkdtemp(join(tmpdir(), 'tertium-approval-list-'));
const app = join(scratch, 'approval-list');
const port = process.env.APPROVAL_TEST_PORT ?? '4374';
const url = `http://127.0.0.1:${port}/`;
const run = (cwd, ...args) => execFileSync(cli, args, { cwd, stdio: 'inherit' });

const web = '.tertium/hosts/web';
const vite = `${web}/node_modules/vite/bin/vite.js`;

async function serve(test) {
  const child = spawn(process.execPath, [
    vite, 'preview', web, '--config', `${web}/vite.config.mjs`,
    '--host', '127.0.0.1', '--port', port, '--strictPort',
  ], { cwd: app, stdio: 'inherit', detached: true });
  try {
    for (let n = 0; ; n++) {
      if (child.exitCode !== null || n === 200) throw new Error(`Server did not start: ${url}`);
      if (await fetch(url).then(r => r.ok, () => false)) break;
      await new Promise(resolve => setTimeout(resolve, 200));
    }
    await test();
  } finally {
    if (child.exitCode === null && child.signalCode === null) {
      const exited = once(child, 'exit');
      process.kill(-child.pid, 'SIGTERM');
      await exited;
    }
  }
}

const text = (page, value) => page.getByText(value, { exact: true });
const filterField = page => page.getByRole('textbox', { name: 'Filter', exact: true });
const button = (page, name) => page.getByRole('button', { name, exact: true });

async function assertDraft(field, value, start, end, original) {
  await expect(field).toBeFocused();
  await expect(field).toHaveValue(value);
  assert.deepEqual(await field.evaluate(node => [node.selectionStart, node.selectionEnd]), [start, end]);
  if (original) assert.equal(await field.evaluate((node, before) => node === before, original), true);
}

// Hold only the fixture's slow adapter timer. Other browser timers run normally.
async function holdSlowTimer(page) {
  await page.addInitScript(() => {
    const schedule = window.setTimeout.bind(window);
    const cancel = window.clearTimeout.bind(window);
    let release;
    let starts = 0;
    window.setTimeout = (callback, ms, ...args) => {
      if (ms !== 2000) return schedule(callback, ms, ...args);
      const timer = schedule(callback, 120_000, ...args);
      starts++;
      release = () => { cancel(timer); callback(...args); };
      return timer;
    };
    window.approvalTimer = { release: () => release(), starts: () => starts };
  });
}

async function listStates(page) {
  await holdSlowTimer(page);
  await page.goto(url);
  await expect(text(page, 'Approve laptop purchase')).toBeVisible();
  const field = filterField(page);
  const refresh = button(page, 'Refresh');
  await field.fill('empty');
  await refresh.click();
  await expect(text(page, 'No approvals found.')).toBeVisible();
  await expect(text(page, 'Approve laptop purchase')).toHaveCount(0);

  await field.fill('retry');
  await refresh.click();
  const failure = text(page, 'Could not load approvals. Select Refresh to retry.');
  await expect(failure).toBeVisible();
  // This checks the live region markup, not an actual screen reader announcement.
  await expect(failure.locator('xpath=ancestor-or-self::*[@aria-live="polite"][1]')).toHaveCount(1);
  await refresh.click();
  await expect(text(page, 'Approve travel request')).toBeVisible();

  // Keep the fixture timer pending until after the draft edit and the second action.
  await field.fill('slow');
  await refresh.click();
  await expect(text(page, 'Loading approvals…')).toBeVisible();
  await field.fill('laptop');
  await field.evaluate(node => node.setSelectionRange(1, 4));
  const original = await field.elementHandle();
  // Programmatic activation leaves the field focused, so only a patch could move focus here.
  await refresh.evaluate(node => node.click());
  assert.equal(await page.evaluate(() => window.approvalTimer.starts()), 1);
  await page.evaluate(() => window.approvalTimer.release());
  await expect(text(page, 'Approve office supplies')).toBeVisible();
  await expect(text(page, 'Approve laptop purchase')).toHaveCount(0);
  await assertDraft(field, 'laptop', 1, 4, original);
  await original?.dispose();

  await refresh.click();
  await expect(text(page, 'Approve laptop purchase')).toBeVisible();
  await expect(text(page, 'Approve office supplies')).toHaveCount(0);
}

async function storage(page) {
  const field = filterField(page);
  const save = button(page, 'Save filter');
  await field.fill('travel');
  await save.click();
  await expect(text(page, 'Filter saved.')).toBeVisible();

  await field.fill('unsaved');
  await page.reload();
  await expect(text(page, 'Approve travel request')).toBeVisible();
  await expect(field).toHaveValue('travel');
  await expect(text(page, 'Approve laptop purchase')).toHaveCount(0);

  for (const [failure, message] of [
    ['QuotaExceededError', 'Storage is full. Filter not saved.'],
    ['SecurityError', 'Storage is unavailable. Filter not saved.'],
  ]) {
    await page.evaluate(name => {
      // Simulate a quota failure on write or a blocked browser storage getter.
      const target = name === 'QuotaExceededError' ? Storage.prototype : window;
      const key = name === 'QuotaExceededError' ? 'setItem' : 'localStorage';
      const original = Object.getOwnPropertyDescriptor(target, key);
      const fail = () => { throw new DOMException('Injected storage failure', name); };
      Object.defineProperty(target, key, name === 'QuotaExceededError'
        ? { ...original, value: fail }
        : { ...original, get: fail });
      window.restoreStorage = () => Object.defineProperty(target, key, original);
    }, failure);
    try {
      await field.fill(`draft ${failure}`);
      await save.evaluate(node => node.click());
      await expect(text(page, message)).toBeVisible();
      await expect(text(page, 'Filter saved.')).toHaveCount(0);
      await expect(field).toBeFocused();
      await expect(field).toHaveValue(`draft ${failure}`);
    } finally {
      await page.evaluate(() => { window.restoreStorage(); delete window.restoreStorage; });
    }
  }

  await page.reload();
  await expect(field).toHaveValue('travel');
  await expect(text(page, 'Approve travel request')).toBeVisible();
  await button(page, 'Forget saved filter').click();
  await expect(text(page, 'Saved filter removed.')).toBeVisible();
  await expect(field).toHaveValue('travel');
  await page.reload();
  await expect(text(page, 'Approve laptop purchase')).toBeVisible();
  await expect(field).toHaveValue('');
}

// Inject only into the scratch bootstrap. The release build above uses no test hooks.
function mountForTest(mount, container, session, ...args) {
  const dispatch = session.dispatch_event_json.bind(session);
  const recover = session.recover_json.bind(session);
  const trace = { events: [], requests: [], recoveries: [], skipped: null };
  let lastBatch;
  let skipNextSave = false;
  let visibility = 'visible';

  Object.defineProperty(document, 'visibilityState', { get: () => visibility });
  session.dispatch_event_json = json => {
    const event = JSON.parse(json);
    const result = dispatch(json);
    const batch = JSON.parse(result);
    trace.events.push(event);
    trace.requests.push(...batch.requests);
    if (skipNextSave && event.kind === 'action' && event.name === 'save_filter') {
      // Hide the save batch and deliver the last batch again. The next event reveals the gap.
      skipNextSave = false;
      trace.skipped = batch.requests[0];
      return lastBatch;
    }
    lastBatch = result;
    return result;
  };
  session.recover_json = watermark => {
    const result = recover(watermark);
    trace.recoveries.push({ watermark, sequence: JSON.parse(result).sequence });
    return result;
  };
  const mounted = mount(container, session, ...args);
  window.__tertiumTest = {
    trace,
    snapshot: () => JSON.parse(session.snapshot_json()),
    detach: mounted.detach,
    attach: mounted.attach,
    reopen: mounted.reopenForTest,
    dropNextSave: () => { skipNextSave = true; },
    visibility: next => {
      visibility = next;
      document.dispatchEvent(new Event('visibilitychange'));
    },
  };
  return mounted;
}

async function instrumentBuild() {
  const path = join(app, web, 'app.ts');
  const source = await readFile(path, 'utf8');
  assert.ok(source.includes('const close = mountApp('), 'Generated bootstrap call changed');
  await writeFile(path, source.replace('const close = mountApp(',
    `const close = (${mountForTest.toString()})(mountApp, `));
  execFileSync(process.execPath, [vite, 'build', web, '--config', `${web}/vite.config.mjs`], {
    cwd: app, stdio: 'inherit',
  });
}

const trace = page => page.evaluate(() => window.__tertiumTest.trace);
const snapshot = page => page.evaluate(() => window.__tertiumTest.snapshot());
const countEvents = (trace, kind) => trace.events.filter(event => event.kind === kind).length;
const countLoads = trace => trace.requests.filter(request => request.kind === 'storageGet').length;

async function lifecycleAndRecovery(page) {
  // Hold both the started and the cancelled timer without waiting for wall-clock time.
  await holdSlowTimer(page);
  await page.goto(url);
  await expect(text(page, 'Approve laptop purchase')).toBeVisible();
  const field = filterField(page);
  const refresh = button(page, 'Refresh');
  const initial = await snapshot(page);
  await field.fill('slow');
  await refresh.click();
  await expect(text(page, 'Loading approvals…')).toBeVisible();

  await field.fill('unsaved draft');
  await field.evaluate(node => node.setSelectionRange(2, 6));
  const original = await field.elementHandle();
  await page.evaluate(() => window.__tertiumTest.dropNextSave());
  await button(page, 'Save filter').evaluate(node => node.click());
  await page.evaluate(() => {
    window.__tertiumTest.visibility('hidden');
    window.__tertiumTest.visibility('hidden');
    window.__tertiumTest.visibility('visible');
  });
  await expect(text(page, 'Could not save the filter.')).toBeVisible();
  await assertDraft(field, 'unsaved draft', 2, 6, original);
  await original?.dispose();
  const recovered = await trace(page);
  const running = recovered.requests.find(request => request.kind === 'delay' && request.ms === 2000);
  assert.ok(running);
  assert.equal(await page.evaluate(() => window.approvalTimer.starts()), 1,
    'duplicate must not start the same request twice');
  assert.equal(recovered.skipped.kind, 'storageSet');
  assert.equal(recovered.recoveries.length, 1);
  assert.equal(countEvents(recovered, 'lifecycle'), 3, 'deduplicated visibility plus startup');
  assert.equal(countEvents(recovered, 'action'), 2);
  assert.equal(countLoads(recovered), 1);
  assert.equal(await page.evaluate(() => localStorage.length), 0, 'skipped save must not write');

  // Recreate the view while the started request is still pending.
  await page.evaluate(() => window.__tertiumTest.detach());
  await expect(field).toHaveCount(0);
  await page.evaluate(() => window.__tertiumTest.attach());
  await expect(field).toHaveValue('unsaved draft');
  assert.equal((await snapshot(page)).pageInstanceId, initial.pageInstanceId);
  await page.evaluate(() => window.approvalTimer.release());
  await expect(text(page, 'Approve office supplies')).toBeVisible();
  const completed = await trace(page);
  assert.equal(completed.events.filter(event => event.kind === 'result' && event.requestId === running.requestId).length, 1);
  assert.equal(completed.events.filter(event => event.kind === 'result' && event.requestId === recovered.skipped.requestId).length, 0);
  assert.equal(countEvents(completed, 'action'), 2);
  assert.equal(countLoads(completed), 1);

  await field.fill('slow');
  await refresh.click();
  await expect(text(page, 'Loading approvals…')).toBeVisible();
  const abandoned = (await trace(page)).requests.at(-1);
  await page.evaluate(() => window.__tertiumTest.reopen());
  const reopened = await snapshot(page);
  assert.equal(reopened.sessionId, initial.sessionId);
  assert.notEqual(reopened.pageInstanceId, initial.pageInstanceId);
  // Deliberately call the old adapter callback after its cancellation.
  await page.evaluate(() => window.approvalTimer.release());
  await expect(text(page, 'Approve laptop purchase')).toBeVisible();
  await expect(text(page, 'Approve office supplies')).toHaveCount(0);
  await expect(field).toHaveValue('');
  const current = await trace(page);
  assert.equal(countLoads(current), 2);
  assert.equal(current.events.filter(event => event.kind === 'result' &&
    event.pageInstanceId === abandoned.pageInstanceId && event.requestId === abandoned.requestId).length, 0);

  await field.fill('unsaved again');
  await page.reload();
  await expect(text(page, 'Approve laptop purchase')).toBeVisible();
  const reloaded = await snapshot(page);
  assert.notEqual(reloaded.sessionId, reopened.sessionId);
  // Instance IDs are scoped to a session and can start at the same value after reload.
  assert.equal(countLoads(await trace(page)), 1);
  await expect(field).toHaveValue('');
}

async function inBothBrowsers(label, test) {
  await serve(async () => {
    for (const engine of [chromium, firefox]) {
      const browser = await engine.launch();
      try {
        const page = await browser.newPage();
        page.setDefaultTimeout(6000);
        const errors = [];
        page.on('pageerror', error => errors.push(error));
        await test(page);
        assert.deepEqual(errors, []);
        console.log(`Generated approval list ${label} passed (${engine.name()} ${browser.version()})`);
      } finally { await browser.close(); }
    }
  });
}

try {
  run(scratch, 'new', 'approval-list');
  await cp(join(checkout, 'samples/approval-list/app'), join(app, 'app'), { recursive: true });
  run(app, 'check');
  run(app, 'build', 'web');
  await inBothBrowsers('list and storage', async page => {
    await listStates(page);
    await storage(page);
  });
  await instrumentBuild();
  await inBothBrowsers('lifecycle and recovery', lifecycleAndRecovery);
} finally {
  await rm(scratch, { recursive: true, force: true });
}
