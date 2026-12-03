import { expect, test } from '@playwright/test';
import { readFile } from 'node:fs/promises';

const formPath = new URL('../../../samples/validation-form/', import.meta.url);

test('the upstream renderer applies Rust validation without replacing input', async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  page.on('console', (message) => {
    if (message.type() === 'error') errors.push(message.text());
  });
  const form = JSON.parse(await readFile(new URL('app/index.t.json', formPath), 'utf8'));
  const fixture = JSON.parse(await readFile(new URL('fixtures/validation-update.json', formPath), 'utf8'));
  const components = form.createSurface.components;
  const [fieldLabel, buttonLabel] = [
    components.find(({ id }: { id: string }) => id === 'reference').label,
    components.find(({ id }: { id: string }) => id === 'submit_label').text,
  ];
  const wasm = page.waitForResponse((response) => response.url().endsWith('.wasm'));
  await page.goto('/');
  expect((await wasm).ok()).toBe(true);
  const field = page.getByRole('textbox', { name: fieldLabel });
  const submit = page.getByRole('button', { name: buttonLabel });
  const status = page.locator('[aria-live="polite"]').filter({ hasText: fixture.updateDataModel.value });

  await field.fill('AB');
  const original = await field.elementHandle();
  // Programmatic activation keeps focus on the field while the patch arrives.
  await submit.evaluate((element) => {
    if (!(element instanceof HTMLElement)) throw new Error('Expected an HTML button');
    element.click();
  });
  await expect(status).toBeVisible();
  await expect(field).toHaveValue('AB');
  await expect(field).toBeFocused();
  expect(await field.evaluate((node, previous) => node === previous, original)).toBe(true);

  await field.press('End');
  await field.press('C');
  await submit.focus();
  await submit.press('Enter');
  await expect(page.locator('[aria-live="polite"]').filter({ hasText: 'Code accepted.' })).toBeVisible();
  await expect(status).toHaveCount(0);
  await expect(field).toHaveValue('ABC');
  await expect(submit).toBeFocused();
  expect(await field.evaluate((node, previous) => node === previous, original)).toBe(true);
  expect(errors).toEqual([]);
});
