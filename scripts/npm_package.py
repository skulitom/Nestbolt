"""Copy the existing web-target WebAssembly build and licences into npm/.

Run with --from DIR to select another wasm-bindgen output folder or --test
to exercise the packaged engine and type-check its public declarations.
"""
import argparse
from pathlib import Path
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_SOURCE = ROOT / 'web/src/pkg'


def copy(source=DEFAULT_SOURCE):
    """Fill the package from a matching pair of generated engine files."""
    package = ROOT / 'npm'
    engine = package / 'engine'
    files = [(Path(source) / name, engine / name)
             for name in ('nestbolt_wasm.js', 'nestbolt_wasm_bg.wasm')]
    for name in ('LICENSE', 'THIRD_PARTY_NOTICES', 'crates/core/Sparrow_LICENSE'):
        files.append((ROOT / name, package / Path(name).name))
    for src, _ in files:
        if not src.is_file():
            sys.exit(f'Missing npm package source file: {src}')
    engine.mkdir(exist_ok=True)
    for src, dest in files:
        shutil.copyfile(src, dest)
    print(f'Copied {len(files)} files into npm/.', flush=True)


def test():
    """Run the Node suite and check the declarations using web/'s TypeScript."""
    subprocess.run(['node', '--test', '--test-concurrency=2', 'npm/test/*.test.mjs'],
                   cwd=ROOT, check=True)
    subprocess.run(['npx', 'tsc', '-p', '../npm/tsconfig.json'], cwd=ROOT / 'web',
                   check=True, shell=sys.platform == 'win32')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--from', dest='source', type=Path, default=DEFAULT_SOURCE)
    parser.add_argument('--test', action='store_true')
    args = parser.parse_args()
    copy(args.source)
    if args.test:
        test()


if __name__ == '__main__':
    main()
