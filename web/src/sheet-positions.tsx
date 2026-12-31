import { useId, useLayoutEffect, useRef } from 'preact/hooks';
import type { CuttingList } from './cutting-list';
import { pathData } from './preview';
import { previewParts, svgMatrix } from './preview-geometry';
import { NAME } from './language';

type Sheet = CuttingList[number];
type Row = Sheet['parts'][number];
interface Props { sheet: Sheet; row: Row }

/** Use the same sheet origin and transforms as the editable layout. Small
 * maps draw only this row, so a list of N different parts takes N uses. */
export function Positions({ sheet, row, context = false }: Props & { context?: boolean }) {
  const id = useId();
  const { stock, library } = sheet;
  const { width_mm: width, height_mm: height } = stock;
  const shapes = previewParts(library);
  const rows = context ? [...sheet.parts.filter(other => other !== row), row] : [row];
  return <svg class="position-map" viewBox={`0 0 ${width} ${height}`} aria-hidden="true">
    <defs>{rows.map(({ design }, i) =>
      <path id={`${id}-shape-${i}`} d={shapes.get(design.id)!.path} vector-effect="non-scaling-stroke" />)}</defs>
    {stock.outline_mm?.length
      ? stock.outline_mm.map(p => <path class="map-stock" d={pathData(p, null, height)} fill-rule="evenodd" />)
      : <rect class="map-stock" width={width} height={height} />}
    {stock.defects_mm.map(p => <path class="map-defect" d={pathData(p, null, height)} fill-rule="evenodd" />)}
    {rows.map((item, i) => <g class={item === row ? 'map-chosen' : 'map-other'} fill-rule="evenodd">
      {item.placements.map(p => <use href={`#${id}-shape-${i}`}
        transform={`matrix(${svgMatrix(p.transform, height).join(' ')})`} />)}
    </g>)}
  </svg>;
}

export function PositionDetail({ sheet, row, close }: Props & { close: () => void }) {
  const box = useRef<HTMLElement>(null);
  useLayoutEffect(() => { box.current?.scrollIntoView({ block: 'nearest' }); }, []);
  const { file, id } = row.design;
  return <tr class="position-detail"><td colSpan={4}>
    <figure ref={box}>
      <figcaption>
        <div><strong {...NAME}>{file || id}</strong> · {row.count} on {sheet.board ? sheet.board + ' · ' : ''}{sheet.id}
          <small>{id} · Filled shapes show this design. For sorting only.</small>
        </div>
        <button type="button" onClick={close}>Hide map</button>
      </figcaption>
      <Positions sheet={sheet} row={row} context />
    </figure>
  </td></tr>;
}
