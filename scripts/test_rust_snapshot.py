"""Record source archives of a small repository on a local remote."""
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

SCRIPT = Path(__file__).resolve().parent/'rust_snapshot.py'
PATHS = ['Cargo.toml', 'crates']
IDENTITY = {f'GIT_{role}_{field}': value for role in ('AUTHOR', 'COMMITTER')
            for field, value in (('NAME', 'Release'), ('EMAIL', 'release@example.com'))}


class Snapshot(unittest.TestCase):
    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.tmp, ignore_errors=True)
        self.env = {**os.environ, **IDENTITY, 'GIT_CONFIG_GLOBAL': os.devnull, 'GIT_CONFIG_NOSYSTEM': '1'}
        self.work = self.tmp/'work'
        self.git('init', '--quiet', '--bare', str(self.tmp/'remote.git'), cwd=self.tmp)
        self.git('init', '--quiet', '-b', 'main', str(self.work), cwd=self.tmp)
        self.git('remote', 'add', 'origin', str(self.tmp/'remote.git'))
        self.write('.gitattributes', b'* text=auto eol=lf\n*.dxf -text\n')
        self.write('Cargo.toml', b'[workspace]\n')
        self.write('crates/core/a part.dxf', b'0\r\nEOF\r\n')
        self.write('crates/core/pe\u00e7a.rs', b'// first\n')
        self.write('crates/core/run.sh', b'#!/bin/sh\n')
        self.write('benchmarks/large.json', b'{}\n')
        self.release('v1.0.0', 'crates/core/run.sh')

    def git(self, *args, cwd=None):
        done = subprocess.run(['git', *args], cwd=cwd or self.work, env=self.env, check=True, capture_output=True)
        return done.stdout.decode().strip()

    def write(self, name, body):
        path = self.work/name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(body)

    def release(self, version, executable=None):
        """Commit the working tree and pack it as the release workflow does."""
        self.git('add', '--all')
        if executable:
            # Windows keeps the bit in Git's index only; elsewhere Git compares the file's own mode too.
            (self.work/executable).chmod(0o755)
            self.git('update-index', '--chmod=+x', executable)
        self.git('commit', '--quiet', '-m', version)
        self.git('tag', version)
        self.git('push', '--quiet', 'origin', 'main')
        self.archive = self.tmp/f'nestbolt-{version}-source.tar.gz'
        self.git('archive', '--format=tar.gz', f'--prefix=nestbolt-{version}-source/', '-o', str(self.archive),
                 'HEAD', '--', *PATHS)

    def run_script(self, *args):
        return subprocess.run([sys.executable, str(SCRIPT), str(self.archive), *args], cwd=self.work, env=self.env,
                              capture_output=True, text=True)

    def snapshot(self, *args):
        done = self.run_script(*args)
        self.assertEqual(done.returncode, 0, done.stderr)
        core, validator = done.stdout.splitlines()
        self.assertTrue(core.startswith('nestbolt-core = ') and validator.startswith('nestbolt-validator = '))
        revision = core.split('"')[3]
        self.assertEqual(validator.split('"')[3], revision)
        return revision

    def branch(self):
        """The remote branch's commits, newest first."""
        lines = self.git('ls-remote', 'origin', 'refs/heads/codex/rust-source')
        if not lines:
            return []
        self.git('fetch', '--quiet', 'origin', 'refs/heads/codex/rust-source')
        return self.git('rev-list', 'FETCH_HEAD').splitlines()

    def assert_holds(self, revision, version):
        """Same modes, names and blobs as the release, and nothing else."""
        self.assertEqual(self.git('ls-tree', '-r', revision), self.git('ls-tree', '-r', version, '--', *PATHS))

    def test_each_release_is_one_commit_with_the_archives_files(self):
        first = self.snapshot('--push', '--start')
        self.assert_holds(first, 'v1.0.0')
        self.assertIn('100755', self.git('ls-tree', first, 'crates/core/run.sh'))
        message = self.git('show', '--no-patch', '--format=%B', first)
        self.assertIn('Nestbolt v1.0.0', message)
        self.assertIn(self.git('rev-parse', 'v1.0.0'), message)

        (self.work/'crates/core/a part.dxf').unlink()
        self.write('crates/core/pe\u00e7a.rs', b'// second\n')
        self.release('v1.1.0-rc.1')
        # --start leaves a branch that exists as it is.
        second = self.snapshot('--push', '--start')
        self.assert_holds(second, 'v1.1.0-rc.1')
        # The benchmark history must never become reachable from the branch.
        self.assertEqual(self.branch(), [second, first])

    def test_a_repeated_run_keeps_the_first_commit(self):
        first = self.snapshot('--push', '--start')
        self.write('Cargo.toml', b'[workspace]\nmembers = []\n')
        self.release('v1.1.0')
        second = self.snapshot('--push')
        self.archive = self.tmp/'nestbolt-v1.0.0-source.tar.gz'
        self.assertEqual(self.snapshot('--push'), first)
        self.assertEqual(self.branch(), [second, first])

    def test_without_push_the_remote_stays_as_it_was(self):
        self.assert_holds(self.snapshot(), 'v1.0.0')
        self.assertEqual(self.branch(), [])
        self.assertEqual(self.git('status', '--porcelain'), '')

    def test_a_missing_branch_is_not_started_again(self):
        done = self.run_script('--push')
        self.assertNotEqual(done.returncode, 0)
        self.assertIn('has no codex/rust-source branch', done.stderr)
        self.assertEqual(done.stdout, '')
        self.assertEqual(self.branch(), [])

    def test_another_archive_is_refused(self):
        self.archive = self.tmp/'other.tar.gz'
        self.git('archive', '--format=tar.gz', '--prefix=other/', '-o', str(self.archive), 'HEAD')
        done = self.run_script('--push')
        self.assertNotEqual(done.returncode, 0)
        self.assertIn('not a source archive', done.stderr)
        self.assertEqual(self.branch(), [])


if __name__ == '__main__':
    unittest.main()
