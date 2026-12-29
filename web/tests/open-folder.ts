import { errors, expect, type Page } from '@playwright/test';
import { basename } from 'node:path';

export async function openDxfFolder(page: Page, directory: string) {
  const review = page.getByRole('dialog').locator('.folder-review');
  await expect(review).toHaveCount(0);
  await chooseFolder(page, directory, 'Open DXF folder', '.folder-review');
}

export async function checkDxfFolder(page: Page, directory: string) {
  await chooseFolder(page, directory, 'Choose DXF folder', '.zip-pick');
}

async function chooseFolder(page: Page, directory: string, name: string, selector: string) {
  const folder = page.getByRole('dialog').locator(selector).getByText(basename(directory), { exact: true });
  const [picker] = await Promise.all([
    page.waitForEvent('filechooser'),
    page.getByRole('button', { name, exact: true }).click(),
  ]);
  expect(picker.isMultiple()).toBe(true);
  await expect(folder).toHaveCount(0);
  const firefox = page.context().browser()?.browserType().name() === 'firefox';
  try {
    await picker.setFiles(directory, firefox ? { timeout: 10_000 } : {});
  } catch (error) {
    // On Firefox Playwright can still be waiting for the directory input
    // event after Nestbolt has received the files and opened the review.
    // Accept only that timeout, with a fresh review of the exact folder.
    if (!firefox || !(error instanceof errors.TimeoutError) || !await folder.isVisible()) throw error;
    console.warn('Firefox opened the selected folder before Playwright timed out waiting for the input event.');
  }
  await expect(folder).toBeVisible();
}
