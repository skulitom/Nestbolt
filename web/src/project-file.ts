import type { Project } from './types';
import { unzip } from './zip';

/** The project in a file that "Save as a file" wrote. */
export async function readProjectFile(file: File): Promise<Project> {
  let project: Partial<Project> | undefined;
  try {
    project = JSON.parse(new TextDecoder().decode(unzip(new Uint8Array(await file.arrayBuffer())).get('project.json')));
  } catch { /* not such a file */ }
  if (project?.version !== 1 || !Array.isArray(project.request?.parts) || !Array.isArray(project.request.sheets)) {
    throw new Error(`${file.name} is not a Nestbolt project. “Save as a file” writes one: a ZIP with a project.json in it.`);
  }
  return project as Project;
}
