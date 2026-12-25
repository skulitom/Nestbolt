import { type Page } from '@playwright/test';
import type { Project } from '../src/types.js';
import { zipEntry } from './zip-entry.js';

/** Under "Open", the row of a project: one of the last ones, or one that is saved in this browser. */
export const projectRow = (page: Page, list: 'Last projects' | 'Saved in this browser', name: string) =>
  page.getByRole('region', { name: list }).getByRole('listitem').filter({ has: page.getByText(name, { exact: true }) });

export async function openSaved(page: Page, name: string) {
  await page.getByRole('button', { name: 'Open', exact: true }).click();
  await projectRow(page, 'Saved in this browser', name).locator('.project-row').click();
}

/** The path of the ZIP that "Save as a file" writes. */
export async function saveAsFile(page: Page): Promise<string> {
  const [file] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Save as a file' }).click()]);
  return file.path();
}

/** What "Save as a file" keeps of the project. */
export const projectIn = async (page: Page): Promise<Project> => JSON.parse(zipEntry(await saveAsFile(page), 'project.json'));

/** Choose a project file, as "Open" and "A project file…" do. */
export const openFile = (page: Page, file: string | { name: string; mimeType: string; buffer: Buffer }) =>
  page.locator('input[type=file][accept=".zip"]').setInputFiles(file);
