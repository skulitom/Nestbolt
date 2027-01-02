// One Nestbolt engine per worker: the main thread never runs geometry.
import { faultIn, loadAgain, unloaded } from './fault';
import init, { decode_drawing, export_offcut, export_sheet, extract_offcuts, import_files_with_options, import_sheet, inspect_files, memory_bytes, mirror_part, nest, nest_job, quote_layout, validate } from './pkg/nestbolt_wasm.js';

let loaded = false;
const ready = loadAgain(() => init()).then(() => { loaded = true; });

self.onmessage = async (event: MessageEvent) => {
  const { id, type, args } = event.data;
  try {
    await ready;
    let value: string;
    switch (type) {
      case 'decode':
        value = decode_drawing(args.name, args.bytes);
        break;
      case 'mirror_part':
        value = mirror_part(JSON.stringify(args.part));
        break;
      case 'inspect':
        value = inspect_files(JSON.stringify(args.files), '{}');
        break;
      case 'import':
      case 'import_sheet': {
        const options = JSON.stringify({
          ...(args.tolerance > 0 ? { tolerance: args.tolerance } : {}),
          ...(args.closeGapsMm !== undefined ? { close_gaps_mm: args.closeGapsMm } : {}),
          ...(args.layers !== undefined ? { layers: args.layers } : {}),
          ...(args.colors !== undefined ? { colors: args.colors } : {}),
          ...(args.dxfUnitMm !== undefined ? { dxf_unit: args.dxfUnitMm } : {}),
          ...(args.svgUnitMm !== undefined ? { svg_user_unit: args.svgUnitMm } : {}),
          ...(args.sheetLayers !== undefined ? { sheet_layers: args.sheetLayers } : {}),
          ...(args.engraveLayers?.length ? { engrave_layers: args.engraveLayers } : {}),
        });
        value = type === 'import_sheet' ? import_sheet(args.file.name, args.file.text, options)
          : import_files_with_options(JSON.stringify(args.files), options);
        break;
      }
      case 'nest':
        value = nest(args.library, args.request, args.seconds, args.seed, args.repeatable, args.live ?? 0,
          (t: number, material: number, layout?: string, stage?: string) => self.postMessage({ id, type: 'progress', t, material, layout, stage }),
          args.firstLook, args.timeLimitSeconds);
        break;
      case 'nest_job':
        value = nest_job(args.job, args.seconds, args.seed, args.repeatable,
          (t: number, material: number) => self.postMessage({ id, type: 'progress', t, material }));
        break;
      case 'validate':
        value = validate(args.library, args.request, args.layout);
        break;
      case 'export':
        value = export_sheet(args.library, args.request, args.layout, args.sheet, args.format, args.outline);
        break;
      case 'extract_offcuts':
        value = extract_offcuts(args.library, args.request, args.layout, args.sheet ?? '', args.options ?? '{}');
        break;
      case 'export_offcut':
        value = export_offcut(args.remnant, args.format);
        break;
      case 'quote':
        value = quote_layout(args.library, args.request, args.layout, args.pricing ?? '{}', args.since);
        break;
      default:
        throw new Error(`unknown request ${type}`);
    }
    self.postMessage({ id, type: 'done', value, memory: memory_bytes() });
  } catch (error) {
    self.postMessage({ id, type: 'error', message: String(error), fault: loaded ? faultIn(error) : unloaded(error as Error) });
  }
};
