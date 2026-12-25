// One Nestbolt engine per worker: the main thread never runs geometry.
import init, { add_list, decode_drawing, decode_list, export_offcut, export_sheet, extract_offcuts, import_files_with_options, import_sheet, inspect_files, job_sheet, memory_bytes, mirror_part, name_files, nest, nest_job, part_labels, part_names, quote_layout, validate } from './pkg/nestbolt_wasm.js';

const ready = init();

self.onmessage = async (event: MessageEvent) => {
  const { id, type, args } = event.data;
  try {
    await ready;
  } catch (error) {
    self.postMessage({ id, type: 'error', broken: 'did not load', message: error instanceof Error ? error.message : String(error) });
    return;
  }
  try {
    let value: string;
    switch (type) {
      case 'decode':
        value = decode_drawing(args.name, args.bytes);
        break;
      case 'decode_list':
        value = decode_list(args.name, args.bytes, args.sheet);
        break;
      case 'add_list':
        value = add_list(args.library, args.name, args.text, args.options);
        break;
      case 'mirror_part':
        value = mirror_part(JSON.stringify(args.part));
        break;
      case 'name_files':
        value = name_files(JSON.stringify(args.names), JSON.stringify(args.taken));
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
          ...(args.scale !== undefined ? { scale: args.scale } : {}),
          ...(args.solidParts?.length ? { solid_parts: args.solidParts } : {}),
        });
        value = type === 'import_sheet' ? import_sheet(args.file.name, args.file.text, options)
          : import_files_with_options(JSON.stringify(args.files), options);
        break;
      }
      case 'nest':
        value = nest(args.library, args.request, args.seconds, args.seed, args.repeatable, args.live ?? 0,
          (t: number, material: number, layout?: string) => self.postMessage({ id, type: 'progress', t, material, layout }), args.firstLook);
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
        value = quote_layout(args.library, args.request, args.layout, args.pricing ?? '{}');
        break;
      case 'part_names':
        value = part_names(args.library, args.request);
        break;
      case 'part_labels':
        value = part_labels(args.library, args.request);
        break;
      case 'job_sheet':
        value = job_sheet(args.library, args.request, args.layout, args.options);
        break;
      default:
        throw new Error(`unknown request ${type}`);
    }
    self.postMessage({ id, type: 'done', value, memory: memory_bytes() });
  } catch (error) {
    // The engine reports what is wrong with a job as text. A trap is a fault of its own, and its memory cannot be trusted after one.
    self.postMessage(error instanceof WebAssembly.RuntimeError ? { id, type: 'error', broken: 'stopped', message: error.message }
      : { id, type: 'error', message: String(error) });
  }
};
