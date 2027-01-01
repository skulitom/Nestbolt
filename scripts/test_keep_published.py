"""Publish small releases one after another to a folder served on this computer."""
from datetime import datetime, timedelta, timezone
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
import contextlib
import io
import json
from pathlib import Path
import shutil
import tempfile
import threading
import unittest

import keep_published

START = datetime(2027, 1, 1, tzinfo=timezone.utc)


class Quiet(SimpleHTTPRequestHandler):
    def log_message(self, *_):
        pass


class KeepPublished(unittest.TestCase):
    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.tmp, ignore_errors=True)
        self.site = self.tmp/'site'
        self.site.mkdir()
        server = ThreadingHTTPServer(('127.0.0.1', 0), partial(Quiet, directory=str(self.site)))
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        self.url = f'http://127.0.0.1:{server.server_port}/'

    def publish(self, days, *names):
        """Build and publish a release `days` after the first; the site then holds exactly this folder."""
        dist = self.tmp/'dist'
        shutil.rmtree(dist, ignore_errors=True)
        (dist/'assets').mkdir(parents=True)
        for name in names:
            (dist/'assets'/name).write_bytes(b'made for ' + name.encode())
        with contextlib.redirect_stdout(io.StringIO()) as said:
            keep_published.keep(dist, self.url, START + timedelta(days=days))
        for old in self.site.iterdir():
            shutil.rmtree(old)
        shutil.copytree(dist/'assets', self.site/'assets')
        return said.getvalue()

    def served(self):
        return {path.name for path in (self.site/'assets').iterdir()} - {keep_published.LIST}

    def test_an_open_page_finds_its_files_for_a_week_after_they_were_replaced(self):
        self.publish(0, 'worker-AAAAAAAA.js', 'main-SAMESAME.css')
        self.publish(20, 'worker-BBBBBBBB.js', 'main-SAMESAME.css')
        # A release that stood for long is kept from the day it was replaced.
        self.assertEqual(self.served(), {'worker-AAAAAAAA.js', 'worker-BBBBBBBB.js', 'main-SAMESAME.css'})
        self.assertEqual((self.site/'assets/worker-AAAAAAAA.js').read_bytes(), b'made for worker-AAAAAAAA.js')
        self.publish(26, 'worker-C_-CCCCC.js', 'main-SAMESAME.css')
        self.assertEqual(self.served(), {'worker-AAAAAAAA.js', 'worker-BBBBBBBB.js', 'worker-C_-CCCCC.js', 'main-SAMESAME.css'})
        self.publish(27, 'worker-DDDDDDDD.js', 'main-SAMESAME.css')
        self.assertEqual(self.served(), {'worker-BBBBBBBB.js', 'worker-C_-CCCCC.js', 'worker-DDDDDDDD.js', 'main-SAMESAME.css'})
        # A file that a release brings back is its own again.
        self.publish(28, 'worker-BBBBBBBB.js', 'main-SAMESAME.css')
        self.publish(34.5, 'worker-EEEEEEEE.js', 'main-SAMESAME.css')
        self.assertIn('worker-BBBBBBBB.js', self.served())

    def test_a_list_or_file_that_is_missing_never_stops_a_release(self):
        self.assertIn('no list of earlier files', self.publish(0, 'worker-AAAAAAAA.js'))
        (self.site/'assets/worker-AAAAAAAA.js').unlink()
        self.assertIn('worker-AAAAAAAA.js is not kept', self.publish(1, 'worker-BBBBBBBB.js'))
        self.assertEqual(self.served(), {'worker-BBBBBBBB.js'})
        for broken in ('not json', '[]', '{"worker-BBBBBBBB.js": "yesterday"}', '{"worker-BBBBBBBB.js": 3}', '{"worker-BBBBBBBB.js": "2027-01-01"}'):
            (self.site/'assets'/keep_published.LIST).write_text(broken, encoding='utf-8')
            self.assertIn('no list of earlier files', self.publish(2, 'worker-CCCCCCCC.js'), broken)

    def test_only_built_names_are_fetched(self):
        self.publish(0, 'worker-AAAAAAAA.js')
        names = ['../index-AAAAAAAA.js', 'https://example.com/worker-AAAAAAAA.js', 'page-AAAAAAAA.html', 'worker-AAAAAAAA.js/..']
        (self.site/'assets'/keep_published.LIST).write_text(json.dumps(dict.fromkeys(names)), encoding='utf-8')
        self.assertEqual(self.publish(1, 'worker-BBBBBBBB.js'), '')
        self.assertEqual(self.served(), {'worker-BBBBBBBB.js'})


if __name__ == '__main__':
    unittest.main()
