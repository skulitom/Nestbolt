"""Copy the existing web-target WebAssembly build and licences into npm/.

Run with --from DIR to select another wasm-bindgen output folder or --test
to exercise the packaged engine and type-check its public declarations.
--pack DIR then packs npm/ into DIR with `npm pack`, installs the packed file
in a new, empty folder and runs the README's Node example there. Nothing is
published.
"""
import argparse
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_SOURCE = ROOT / 'web/src/pkg'
EXAMPLE = re.compile(r'<!-- example:node -->\s*```js\r?\n([\s\S]*?)\r?\n```\s*<!-- /example:node -->')
EXAMPLE_OUTPUT = 'valid=true, placed=2'


def run(command, cwd, **kwargs):
    print('+', ' '.join(map(str, command)), flush=True)
    return subprocess.run(command, cwd=cwd, check=True,
                          shell=sys.platform == 'win32' and command[0] in ('npm', 'npx'), **kwargs)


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


def pack(destination, expect_version=None):
    """Pack npm/ as it stands and prove the packed file works from an empty folder."""
    package = ROOT / 'npm'
    manifest = json.loads((package / 'package.json').read_text(encoding='utf-8'))
    if manifest.get('private') is not True:
        sys.exit('npm/package.json must keep "private": true: this package is attached to releases, not published')
    if expect_version is not None and manifest['version'] != expect_version:
        sys.exit(f'npm/package.json has version {manifest["version"]}, the release needs {expect_version}')
    destination = Path(destination).resolve()
    destination.mkdir(parents=True, exist_ok=True)
    # npm's own file name: a scope loses its @ and its / becomes a hyphen.
    name = f'{manifest["name"].lstrip("@").replace("/", "-")}-{manifest["version"]}.tgz'
    packed = destination / name
    packed.unlink(missing_ok=True)  # npm would overwrite it; a stale file must not pass the check below
    run(['npm', 'pack', '--pack-destination', str(destination)], cwd=package)
    if not packed.is_file():
        sys.exit(f'npm pack did not write {packed}')
    example = EXAMPLE.search((package / 'README.md').read_text(encoding='utf-8'))
    if not example:
        sys.exit('npm/README.md has no marked Node example')
    with tempfile.TemporaryDirectory(prefix='nestbolt-wasm-install-', ignore_cleanup_errors=True) as folder:
        run(['npm', 'init', '--yes'], cwd=folder, stdout=subprocess.DEVNULL)
        run(['npm', 'install', '--no-audit', '--no-fund', str(packed)], cwd=folder)
        # An .mjs file is a module whatever type `npm init` wrote.
        Path(folder, 'example.mjs').write_text(example.group(1) + '\n', encoding='utf-8')
        # Only stdout is read, so a failing example's error and stack reach the log.
        output = run(['node', 'example.mjs'], cwd=folder, stdout=subprocess.PIPE, text=True).stdout.strip()
    if output != EXAMPLE_OUTPUT:
        sys.exit(f'The README example printed {output!r}, not {EXAMPLE_OUTPUT!r}')
    print(f'{packed.name}: {packed.stat().st_size} bytes; installed from the file, the README example printed '
          f'{output!r}.', flush=True)
    return packed


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--from', dest='source', type=Path, default=DEFAULT_SOURCE)
    parser.add_argument('--test', action='store_true')
    parser.add_argument('--pack', type=Path, metavar='DIR',
                        help='after copying the engine from --from into npm/, pack npm/ into DIR, install the '
                             'file in an empty folder and run the README example')
    parser.add_argument('--expect-version', help='with --pack: the version npm/package.json must have')
    args = parser.parse_args()
    copy(args.source)
    if args.test:
        test()
    if args.pack:
        pack(args.pack, args.expect_version)


if __name__ == '__main__':
    main()
