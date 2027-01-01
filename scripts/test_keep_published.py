"""Publish small releases one after another to a site on this computer."""
from datetime import datetime, timedelta, timezone
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
import contextlib
import io
import json
from pathlib import Path
import shutil
import tempfile
import threading
import time
import unittest
from unittest import mock

import keep_published

START = datetime(2027, 1, 1, tzinfo=timezone.utc)


class Site(SimpleHTTPRequestHandler):
    def do_GET(self):
        self.directory = str(self.server.folder)
        bad = self.server.bad.get(self.path.rpartition('/')[2])
        if not bad:
            return super().do_GET()
        self.server.asked.append(bad)
        if bad == 'silent':
            time.sleep(0.5)
            return
        self.send_response(200)
        if bad == 'cut in the headers':
            self.send_header('Content-Le', '')
            self.flush_headers()
            return
        self.send_header('Content-Length', '100')
        self.end_headers()
        for _ in range(50):
            self.wfile.write(b'.')
            self.wfile.flush()
            time.sleep(0.05 if bad == 'slow' else 0)

    def log_message(self, *_):
        pass


class KeepPublished(unittest.TestCase):
    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.tmp, ignore_errors=True)
        self.server = server = ThreadingHTTPServer(('127.0.0.1', 0), Site)
        server.daemon_threads = True
        server.handle_error = lambda *_: None
        server.folder, server.bad, server.asked = self.tmp/'none', {}, []
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        self.url = f'http://127.0.0.1:{server.server_port}/'
        self.releases = 0

    @property
    def site(self):
        return self.server.folder

    def publish(self, days, *names):
        """Build and publish a release `days` after the first; the site then holds exactly this folder."""
        self.releases += 1
        dist = self.tmp/f'release-{self.releases}'
        (dist/'assets').mkdir(parents=True)
        for name in names:
            (dist/'assets'/name).write_bytes(b'made for ' + name.encode())
        with contextlib.redirect_stdout(io.StringIO()) as said:
            keep_published.keep(dist, self.url, START + timedelta(days=days))
        self.server.folder = dist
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

    def test_an_answer_that_is_cut_short_is_tried_again_and_never_published(self):
        self.publish(0, 'worker-AAAAAAAA.js', 'engine-AAAAAAAA.wasm')
        for day, bad in enumerate(['cut', 'cut in the headers'], 1):
            self.server.bad = {'engine-AAAAAAAA.wasm': bad}
            self.assertIn('engine-AAAAAAAA.wasm is not kept', self.publish(day, 'worker-BBBBBBBB.js'))
            self.assertEqual(self.served(), {'worker-AAAAAAAA.js', 'worker-BBBBBBBB.js'})
            self.assertEqual(self.server.asked, [bad] * 3)
            self.server.bad, self.server.asked = {}, []
            self.publish(0, 'worker-AAAAAAAA.js', 'engine-AAAAAAAA.wasm')
        self.server.bad = {keep_published.LIST: 'cut'}
        self.assertIn('no list of earlier files', self.publish(2, 'worker-CCCCCCCC.js'))
        self.assertEqual(self.served(), {'worker-CCCCCCCC.js'})

    def test_a_slow_or_silent_site_ends_in_time_and_the_list_is_written(self):
        for bad in ('slow', 'silent'):
            self.server.bad = {}
            self.publish(0, *(f'worker-{n}AAAAAAA.js' for n in range(9)))
            self.server.bad = {f'worker-{n}AAAAAAA.js': bad for n in range(1, 9)}
            with mock.patch.object(keep_published, 'SECONDS', 1):
                began = time.monotonic()
                said = self.publish(1, 'worker-BBBBBBBB.js')
            self.assertLess(time.monotonic() - began, 5, bad)
            self.assertEqual(said.count('is not kept'), 8, bad)
            self.assertEqual(self.served(), {'worker-0AAAAAAA.js', 'worker-BBBBBBBB.js'}, bad)

    def test_only_built_names_are_fetched(self):
        self.publish(0, 'worker-AAAAAAAA.js')
        names = ['../index-AAAAAAAA.js', 'https://example.com/worker-AAAAAAAA.js', 'page-AAAAAAAA.html', 'worker-AAAAAAAA.js/..']
        (self.site/'assets'/keep_published.LIST).write_text(json.dumps(dict.fromkeys(names)), encoding='utf-8')
        self.assertEqual(self.publish(1, 'worker-BBBBBBBB.js'), '')
        self.assertEqual(self.served(), {'worker-BBBBBBBB.js'})


if __name__ == '__main__':
    unittest.main()
