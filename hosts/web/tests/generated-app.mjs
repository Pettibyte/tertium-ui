/** Exercise the generated project outside the framework checkout. */
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { chromium, firefox } from '@playwright/test';

const cli = resolve(process.argv[2] ?? 'target/debug/ttm');
const scratch = await mkdtemp(join(tmpdir(), 'tertium-web-'));
const app = join(scratch, 'example');
const screenPath = join(app, 'app/index.t.json');
const run = (cwd, ...args) => execFileSync(cli, args, { cwd, stdio: 'inherit' });

async function serve(command, args, url, test) {
  const child = spawn(command, args, { cwd: app, stdio: 'inherit', detached: true });
  try {
    for (let n = 0; ; n++) {
      if (child.exitCode !== null || n === 200) throw new Error(`Server did not start: ${url}`);
      if (await fetch(url).then(r => r.ok, () => false)) break;
      await new Promise(resolve => setTimeout(resolve, 200));
    }
    await test();
  } finally {
    if (child.exitCode === null) process.kill(-child.pid, 'SIGTERM');
  }
}

async function inBrowser(engine, test) {
  const browser = await engine.launch();
  try {
    const page = await browser.newPage();
    page.setDefaultTimeout(6000);
    page.on('pageerror', error => console.error(error));
    await test(page);
  } finally { await browser.close(); }
}

try {
  run(scratch, 'new', 'example');
  const customCatalog = 'https://example.test/catalogs/external/v1.json';
  await mkdir(join(app, 'controls'));
  await writeFile(join(app, 'tertium.json'), JSON.stringify({
    name: 'example', targets: ['web'], controls: [{ catalog: 'controls/catalog.json', components: {
      AppButton: { implementations: { web: 'controls/external.tsx' }, bindings: { label: 'string' } },
    } }],
  }));
  await writeFile(join(app, 'controls/catalog.json'), JSON.stringify({
    $schema: 'https://json-schema.org/draft/2020-12/schema', $id: customCatalog,
    catalogId: customCatalog, protocolVersion: '1.0', components: { AppButton: {
      type: 'object', properties: { component: { const: 'AppButton' }, label: {
        $ref: 'common_types.json#/$defs/DynamicString',
      }, action: { $ref: 'common_types.json#/$defs/Action' } }, required: ['component', 'label', 'action'],
    } }, $defs: { anyComponent: { $ref: '#/components/AppButton' }, anyFunction: { not: {} } },
  }));
  await writeFile(join(app, 'controls/name.ts'), 'export const componentName = "AppButton";\n');
  await writeFile(join(app, 'controls/external.tsx'), `
    import { createComponentImplementation } from '@a2ui/react';
    import { dynamicString, ActionSchema } from '@a2ui/web_core/v1_0';
    import { z } from 'zod';
    import { componentName } from './name';
    export default createComponentImplementation({
      name: componentName, schema: z.object({ label: dynamicString(), action: ActionSchema }),
    }, ({ props }) => <button type="button" onClick={() => void props.action()}>{props.label}</button>);
  `);
  const screen = JSON.parse(await readFile(screenPath, 'utf8'));
  const { components, dataModel } = screen.createSurface;
  components[0].children.push('business', 'personal', 'section', 'rows', 'submit_mode', 'app_button');
  components.push({ id: 'app_button', component: 'AppButton', '@catalogId': customCatalog,
    label: { '@path': '/external_label' },
    action: { event: { name: 'external_check', context: { reference: { '@path': '/reference' } } } },
  });
  const button = (name, label) => [
    { id: name, component: 'Button', child: `${name}_label`, action: { event: {name} } },
    { id: `${name}_label`, component: 'Text', text: label },
  ];
  components.push(...button('business', 'Business'), ...button('personal', 'Personal'),
    { id: 'section', component: 'VisibilityContainer', '@catalogId': 'https://tertium.dev/catalogs/tertium/v1/catalog.json', child: 'tax', visible: { '@path': '/business' } },
    { id: 'tax', component: 'TextField', label: 'Tax ID', value: { '@path': '/tax' } },
    { id: 'rows', component: 'List', children: { path: '/rows', componentId: 'row' } },
    { id: 'row', component: 'Text', text: { '@path': 'label' } },
    { id: 'submit_mode', component: 'Button', child: 'submit_mode_label', action: { event: {
      name: 'submit_mode', context: { business: { '@path': '/business' }, tax: { '@path': '/tax' } },
    } } },
    { id: 'submit_mode_label', component: 'Text', text: 'Save mode' },
  );
  Object.assign(dataModel, { business: false, tax: '', external_label: 'Run external check', rows: [{ label: 'Bound list row' }] });
  const controllerPath = join(app, 'app/index.t.rs');
  const controller = (await readFile(controllerPath, 'utf8'))
    .replace('struct Form {', 'struct Form { business: bool, tax: String, external_label: String, rows: Vec<Row>,')
    .replace('struct ValidationForm;', '#[derive(tertium::PageModel)]\nstruct Row { label: String }\nstruct ValidationForm;')
    .replace('impl ValidationForm {', `impl ValidationForm {
        fn external_check(reference: String) -> Updates {
            vec![("/status".into(), json!(format!("External check: {reference}")))]
        }
        fn business() -> Updates { vec![("/business".into(), json!(true))] }
        fn personal() -> Updates { vec![("/business".into(), json!(false))] }
        fn submit_mode(business: bool, tax: String) -> Updates {
          let status = if !business { "Personal saved." } else if tax.is_empty() { "Enter a tax ID." } else { "Business saved." };
          vec![("/status".into(), json!(status))]
        }`);
  await writeFile(screenPath, JSON.stringify(screen));
  await writeFile(controllerPath, controller);
  run(app, 'check');
  run(app, 'build', 'web');
  const built = 'http://127.0.0.1:4373/';
  await serve('node', ['.tertium/hosts/web/node_modules/vite/bin/vite.js', 'preview', '.tertium/hosts/web', '--config', '.tertium/hosts/web/vite.config.mjs', '--host', '127.0.0.1', '--port', '4373', '--strictPort'], built, async () => {
    for (const engine of [chromium, firefox]) await inBrowser(engine, async page => {
      await page.goto(built);
      const reference = page.getByRole('textbox', {name: 'Reference code'});
      await reference.fill('AB');
      await page.getByRole('button', {name: 'Check code'}).click();
      await page.getByText('Enter at least three characters.').waitFor();
      await reference.press('End');
      await reference.press('C');
      await page.getByRole('button', {name: 'Check code'}).click();
      await page.getByText('Code accepted.').waitFor();
      await page.getByRole('button', {name: 'Run external check'}).click();
      await page.getByText('External check: ABC').waitFor();
      await page.getByText('Bound list row').waitFor();
      await page.getByRole('button', {name: 'Business'}).click();
      const tax = page.getByRole('textbox', {name: 'Tax ID'});
      const save = page.getByRole('button', {name: 'Save mode'});
      await save.click();
      await page.getByText('Enter a tax ID.').waitFor();
      await tax.fill('draft');
      await tax.focus();
      const height = await page.locator('main').evaluate(node => node.offsetHeight);
      await page.getByRole('button', {name: 'Personal'}).evaluate(button => button.click());
      await tax.waitFor({state:'hidden'});
      assert.equal(await page.locator('[data-tertium-app]').evaluate(node => node === document.activeElement), true);
      assert.ok((await page.locator('main').evaluate(node => node.offsetHeight)) < height);
      assert.ok(!(await page.locator('main').ariaSnapshot()).includes('Tax ID'));
      await save.click();
      await page.getByText('Personal saved.').waitFor();
      await page.getByRole('button', {name: 'Business'}).click();
      assert.equal(await tax.inputValue(), 'draft');
      await save.click();
      await page.getByText('Business saved.').waitFor();
      assert.equal(await reference.inputValue(), 'ABC');
    });
  });
  const dev = 'http://localhost:3000/';
  await serve(cli, ['dev', 'web'], dev, () => inBrowser(chromium, async page => {
    const wasm = join(app, '.tertium/hosts/web/pkg/app_bg.wasm');
    const { stat } = await import('node:fs/promises');
    const initialWasm = (await stat(wasm)).mtimeMs;
    await page.goto(dev);
    await page.getByRole('textbox', {name: 'Reference code'}).waitFor();
    await page.getByRole('button', {name: 'Run external check'}).waitFor();
    const source = JSON.stringify(screen);
    await writeFile(screenPath, source.replace('Reference code', 'Updated label'));
    await page.getByRole('textbox', {name: 'Updated label'}).waitFor();
    await writeFile(screenPath, source.replaceAll('/reference', '/missing'));
    await page.getByText(/index\.t\.json.*\/missing/).waitFor();
    await page.getByRole('textbox', {name: 'Updated label'}).waitFor();
    await writeFile(screenPath, source);
    await page.getByRole('textbox', {name: 'Reference code'}).waitFor();
    assert.equal((await stat(wasm)).mtimeMs, initialWasm);
  }));
  console.log('Generated Web builds and preview passed');
} finally {
  await rm(scratch, { recursive: true, force: true });
}
