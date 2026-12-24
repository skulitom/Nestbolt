import { lengthText } from './units';
import type { AppState } from './use-app';

/** What a LightBurn project keeps of its own. */
export function LightburnLayers({ app }: { app: AppState }) {
  const { job, set, unit } = app;
  const { library, lightburnOutline } = job;
  if (!library?.lightburn) return null;
  return (
    <details open class="import-channels">
      <summary>LightBurn layers — preserved</summary>
      <p class="hint">Groups stay together. Preview shows the space each unit occupies; exported projects retain editable artwork and settings.</p>
      <table class="lightburn-layers"><thead><tr><th>Layer</th><th>Mode</th><th>Output</th><th>Kerf ({unit})</th></tr></thead>
        <tbody>{library.lightburn.layers.map(l => <tr key={`${l.image}-${l.index}`}>
          <td>{l.image ? 'Image' : 'Layer'} {l.index}{l.name ? `: ${l.name}` : ''}</td><td>{l.mode || (l.image ? 'Image' : '—')}</td><td>{l.output ? 'On' : 'Off'}</td><td>{lengthText(l.kerf_mm, unit)}</td>
        </tr>)}</tbody></table>
      <label><input type="checkbox" checked={lightburnOutline} onChange={e => set({ lightburnOutline: (e.target as HTMLInputElement).checked })} />Include sheet outline on T1</label>
    </details>
  );
}
