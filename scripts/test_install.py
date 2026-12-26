"""Run the installer for this system against a local release made from the debug build."""
import functools
import hashlib
import http.server
import io
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile
import threading
import unittest
import zipfile

ROOT = Path(__file__).resolve().parents[1]
WINDOWS = sys.platform == 'win32'
SUFFIX = '.exe' if WINDOWS else ''
TARGET = {'win32': 'x86_64-pc-windows-msvc', 'linux': 'x86_64-unknown-linux-gnu', 'darwin': 'aarch64-apple-darwin'}[sys.platform]
NAMES = [f'nestbolt{SUFFIX}', f'nestbolt-mcp{SUFFIX}']


class Quiet(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *_):
        pass


def pack(programs):
    data = io.BytesIO()
    if WINDOWS:
        with zipfile.ZipFile(data, 'w', zipfile.ZIP_STORED) as archive:
            for name, body in programs.items():
                archive.writestr(name, body)
    else:
        with tarfile.open(fileobj=data, mode='w:gz', compresslevel=1) as archive:
            for name, body in programs.items():
                entry = tarfile.TarInfo(name)
                entry.size, entry.mode = len(body), 0o755
                archive.addfile(entry, io.BytesIO(body))
    return data.getvalue()


class Install(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.programs = {name: (ROOT/'target/debug'/name).read_bytes() for name in NAMES}
        cls.archive = pack(cls.programs)

    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.tmp, ignore_errors=True)
        self.dir = self.tmp/'my tools'
        server = http.server.ThreadingHTTPServer(('127.0.0.1', 0), functools.partial(Quiet, directory=str(self.tmp/'www')))
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        self.url = f'http://127.0.0.1:{server.server_port}'

    def release(self, archive, listed=None, target=TARGET):
        name = f'nestbolt-v9.8.7-{target}.{"zip" if WINDOWS else "tar.gz"}'
        # Beside other assets of a release, which the scripts must pass over.
        others = ''.join(f'{"0" * 64}  {other}\n' for other in (
            'nestbolt-app.html', 'nestbolt-app-windows-x64.zip', 'nestbolt-v9.8.7-source.tar.gz'))
        sums = f'{others}{hashlib.sha256(listed or archive).hexdigest()}  {name}\n'
        for folder in ('latest/download', 'download/v9.8.7'):
            path = self.tmp/'www'/folder
            path.mkdir(parents=True, exist_ok=True)
            (path/'SHA256SUMS').write_text(sums, encoding='utf-8', newline='\n')
        (path/name).write_bytes(archive)

    def install(self, **env):
        env = {**os.environ, 'NESTBOLT_RELEASES': self.url, 'NESTBOLT_INSTALL_DIR': str(self.dir), **env}
        # Piped in, as the documented one-liners do.
        script = ROOT/'scripts'/('install.ps1' if WINDOWS else 'install.sh')
        command = ['powershell', '-NoProfile', '-Command', f"Get-Content -Raw '{script}' | Invoke-Expression"] if WINDOWS else ['sh']
        return subprocess.run(command, env=env, input=None if WINDOWS else script.read_text(encoding='utf-8'),
                              capture_output=True, text=True, timeout=120)

    def test_installs_both_programs_and_replaces_a_running_server(self):
        self.release(self.archive)
        first = self.install()
        self.assertEqual(first.returncode, 0, first.stderr)
        self.assertIn('Installed nestbolt and nestbolt-mcp 9.8.7', first.stdout)
        self.assertIn('not on your PATH', first.stdout)
        server = subprocess.Popen([self.dir/NAMES[1]], stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        try:
            again = self.install(NESTBOLT_VERSION='v9.8.7', PATH=os.environ['PATH'] + os.pathsep + str(self.dir))
            self.assertEqual(again.returncode, 0, again.stderr)
            self.assertNotIn('not on your PATH', again.stdout)
        finally:
            server.stdin.close()
            server.wait(30)
        for name, body in self.programs.items():
            self.assertEqual((self.dir/name).read_bytes(), body)
        self.assertEqual(subprocess.run([self.dir/NAMES[0], '--version'], capture_output=True).returncode, 0)

    def test_a_damaged_download_installs_nothing(self):
        self.release(self.archive[:-1], listed=self.archive)
        result = self.install()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('does not match its checksum', ' '.join(result.stderr.split()))
        self.assertFalse(self.dir.exists())

    def test_an_incomplete_archive_leaves_the_installed_programs_alone(self):
        self.release(self.archive)
        self.assertEqual(self.install().returncode, 0)
        self.release(pack({NAMES[0]: self.programs[NAMES[0]]}))
        result = self.install()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('archive is incomplete', ' '.join(result.stderr.split()))
        self.assertEqual(sorted(p.name for p in self.dir.iterdir()), sorted(NAMES))

    def test_a_release_without_this_system_is_refused(self):
        self.release(self.archive, target='other-system')
        result = self.install()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('has no build for', ' '.join(result.stderr.split()))
        self.assertFalse(self.dir.exists())


if __name__ == '__main__':
    unittest.main()
