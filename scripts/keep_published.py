"""Keep the files of the last week's releases of the browser app beside the new ones, for pages that are still open.

Every build gives its scripts and engine new names, and publishing replaces the whole site. A page opened before that
still asks for the old names when it starts a worker, and the engine would not load.

    python scripts/keep_published.py web/dist https://skulitom.github.io/Nestbolt/

`assets/published.json` on the site lists its files: null for the newest release, and for an earlier one the time at
which another release replaced it. A file that cannot be fetched is left out, and the release goes ahead. After SECONDS
in all no further file is asked for.
"""
import argparse
from datetime import datetime, timedelta, timezone
from http.client import HTTPException, IncompleteRead
import json
from pathlib import Path
import re
import time
import urllib.request

LIST = 'published.json'
DAYS = 7
SECONDS = 150
# The names that Vite gives: a word, a dash and eight characters made from the content.
NAME = re.compile(r'[\w-]+-[\w-]{8}\.(?:js|css|wasm)', re.ASCII)


def fetch(url, until, tries=3):
    """The whole file, or an error. `until` is the time.monotonic() at which to give up."""
    while True:
        tries -= 1
        try:
            if time.monotonic() > until:
                raise TimeoutError('no time left')
            with urllib.request.urlopen(url, timeout=10) as answer:
                if answer.length is None and not answer.chunked:
                    raise HTTPException('an answer without its length can have been cut short')
                parts = []
                # Piece by piece, so that a slow answer ends in time too. read1 doesn't tell that an answer was cut short.
                while part := answer.read1(1 << 20):
                    parts.append(part)
                    if time.monotonic() > until:
                        raise TimeoutError('no time left')
                if answer.length:
                    raise IncompleteRead(b''.join(parts), answer.length)
                return b''.join(parts)
        except (OSError, HTTPException) as error:
            if not tries or getattr(error, 'code', None) == 404 or time.monotonic() > until:
                raise
        time.sleep(1)


def earlier(text, now):
    """{name: when it was replaced} of the files to keep, from the site's own list."""
    files = {}
    for name, replaced in json.loads(text).items():
        when = datetime.fromisoformat(replaced) if replaced else now
        if NAME.fullmatch(name) and now - when < timedelta(days=DAYS):
            files[name] = when.isoformat(timespec='seconds')
    return files


def keep(dist, site, now):
    assets = Path(dist)/'assets'
    files = {path.name: None for path in sorted(assets.iterdir()) if NAME.fullmatch(path.name)}
    if not files:
        raise SystemExit(f'{assets} holds no built file')
    base = f'{site.rstrip("/")}/assets/'
    until = time.monotonic() + SECONDS
    try:
        before = earlier(fetch(base + LIST, until), now)
    except (OSError, HTTPException, ValueError, TypeError, AttributeError) as error:
        print(f'::warning::no list of earlier files: {error}')
        before = {}
    for name, replaced in before.items():
        if name in files:
            continue
        try:
            content = fetch(base + name, until)
        except (OSError, HTTPException, ValueError) as error:
            print(f'::warning::{name} is not kept: {error}')
            continue
        (assets/name).write_bytes(content)
        files[name] = replaced
    (assets/LIST).write_text(json.dumps(files, indent=1) + '\n', encoding='utf-8', newline='\n')
    return files


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('dist', help='the built app')
    parser.add_argument('site', help='the address where it is published')
    args = parser.parse_args()
    files = keep(args.dist, args.site, datetime.now(timezone.utc))
    kept = [name for name, replaced in files.items() if replaced]
    size = sum((Path(args.dist)/'assets'/name).stat().st_size for name in kept)
    print(f'{len(files) - len(kept)} files of this release, {len(kept)} kept of earlier ones ({size / 1e6:.1f} MB)')


if __name__ == '__main__':
    main()
