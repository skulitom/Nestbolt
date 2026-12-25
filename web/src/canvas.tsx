import { partGeometry } from './types';
import { useEffect, useMemo, useRef } from 'preact/hooks';
import { artworkIn } from './engraving';
import { PALETTE, sheetUsage } from './preview';
import type { Layout, Library, NestRequest, Point, RequestSheet } from './types';

const ring = (path: Path2D, points: Point[]) => {
  points.forEach(([x, y], i) => (i ? path.lineTo(x, y) : path.moveTo(x, y)));
  path.closePath();
};

/**
 * The live preview: one sheet drawn on a canvas from cached part paths, so that
 * copies reuse geometry while the workers search. Exact extents are shared
 * with the final SVG preview and computed once per received layout.
 */
export function SheetCanvas(props: { library: Library; request: NestRequest; layout: Layout; sheet: string; number: number; stock: RequestSheet }) {
  const { library, request, layout, sheet, number, stock } = props;
  const canvas = useRef<HTMLCanvasElement>(null);
  const artwork = useMemo(() => artworkIn(library, layout), [library, layout]);
  const paths = useMemo(() => new Map(library.parts.map((p, i) => {
    const path = new Path2D();
    for (const polygon of partGeometry(p)) for (const r of [polygon.outer, ...polygon.holes]) ring(path, r);
    const engraving = new Path2D();
    const filled: { shape: Path2D; fill: string; rule?: 'evenodd' }[] = [];
    for (const { d, matrix, fill, rule } of artwork(p)) {
      const shape = new Path2D();
      (fill ? shape : engraving).addPath(new Path2D(d), new DOMMatrix(matrix));
      if (fill) filled.push({ shape, fill, rule });
    }
    return [p.id, { path, engraving, filled, color: PALETTE[i % PALETTE.length] }];
  })), [library, artwork]);
  const usage = sheetUsage(library, request, layout, sheet);
  const { width_mm: width, height_mm: height } = stock;
  useEffect(() => {
    const c = canvas.current;
    const ctx = c?.getContext('2d');
    if (!c || !ctx) return;
    // The bitmap keeps the sheet's proportions, and its box has them too (sheet-figure.tsx).
    const pixels = Math.min(1600, Math.max(1, Math.round((c.parentElement?.clientWidth || 600) * (window.devicePixelRatio || 1))));
    const scale = pixels / width;
    c.width = pixels;
    c.height = Math.round(height * scale);
    const style = getComputedStyle(c);
    // Sheet coordinates have Y up: flip once for the whole drawing.
    ctx.setTransform(scale, 0, 0, -scale, 0, c.height);
    ctx.fillStyle = style.getPropertyValue('--stock') || '#efe8d8';
    ctx.fillRect(0, 0, width, height);
    if (usage && usage.offcut > 0.01 * height) {
      ctx.fillStyle = style.getPropertyValue('--offcut') || 'rgba(89,161,79,0.18)';
      ctx.fillRect(0, height - usage.offcut, width, usage.offcut);
    }
    ctx.lineWidth = 1 / scale;
    ctx.strokeStyle = 'rgba(0,0,0,0.45)';
    for (const p of layout.placements) {
      if (p.sheet_id !== sheet) continue;
      const part = paths.get(p.part_id);
      if (!part) continue;
      const t = p.transform;
      const [c0, s0] = [Math.cos(t.rotation_radians), Math.sin(t.rotation_radians)];
      const m = t.mirrored ? -1 : 1;
      ctx.save();
      ctx.transform(c0 * m, s0 * m, -s0, c0, t.translation[0], t.translation[1]);
      ctx.fillStyle = part.color;
      ctx.fill(part.path, 'evenodd');
      ctx.stroke(part.path);
      for (const { shape, fill, rule } of part.filled) {
        ctx.fillStyle = fill;
        ctx.fill(shape, rule);
      }
      ctx.strokeStyle = '#1a1a1a';
      ctx.stroke(part.engraving);
      ctx.restore();
    }
    if (usage) {
      const [x0, y0, x1, y1] = usage.box;
      ctx.setLineDash([5 / scale, 4 / scale]);
      ctx.strokeStyle = style.getPropertyValue('--accent') || '#2f6db5';
      ctx.strokeRect(x0, y0, x1 - x0, y1 - y0);
      ctx.setLineDash([]);
    }
  }, [layout, sheet, paths, width, height]);
  return <canvas ref={canvas} class="sheet live-sheet" role="img" aria-label={`Live layout of sheet ${number}`} />;
}

