/** A directory picker also returns every subdirectory. An old revision in a backup folder
 * must never replace a drawing in the folder the operator picked. Only inspect names here. */
export function inFolder(files: File[]) {
  const drawings: File[] = [], orders: File[] = [], svg: File[] = [], lightburn: File[] = [];
  let nested = 0;
  for (const file of files) {
    const path = file.webkitRelativePath.split('/');
    if (path.length !== 2 || !path[0] || path[1] !== file.name) { nested++; continue; }
    if (file.name.startsWith('._')) continue; // Finder metadata on removable drives
    if (/\.dxf$/i.test(file.name)) drawings.push(file);
    if (/\.(csv|tsv)$/i.test(file.name)) orders.push(file);
    if (/\.svg$/i.test(file.name)) svg.push(file);
    if (/\.lbrn2?$/i.test(file.name)) lightburn.push(file);
  }
  const compare = new Intl.Collator('en', { numeric: true });
  const byName = (a: File, b: File) => compare.compare(a.name, b.name);
  return { folder: files[0].webkitRelativePath.split('/')[0], nested,
    drawings: drawings.sort(byName), orders: orders.sort(byName),
    /** Drawings that this window does not open. */
    svg: svg.sort(byName), lightburn: lightburn.sort(byName) };
}
