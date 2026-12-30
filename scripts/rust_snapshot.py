"""Record a release's source archive as one small commit that Cargo can pin (Python 3.11+).

The commit goes on top of the remote's codex/rust-source branch and holds exactly
the archive's files, so a Git dependency on it leaves out the benchmark history.
The release workflow runs this with --push. Without --push the commit is made in
this clone only. An archive that already has a commit there gets no second one.
"""
import argparse
import hashlib
from pathlib import Path
import re
import subprocess
import sys
import tarfile

BRANCH = 'codex/rust-source'
PREFIX = re.compile(r'nestbolt-(v\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?)-source')


def git(*args, **kwargs):
    done = subprocess.run(['git', *args], check=True, stdout=subprocess.PIPE, **kwargs)
    return done.stdout.decode().strip()


def read(path):
    """The release's version, its source commit and its files as (mode, name, bytes)."""
    with tarfile.open(path) as archive:
        # `git archive` records the commit it was given in the archive's header.
        source = archive.pax_headers.get('comment', '')
        members = [member for member in archive if not member.isdir()]
        roots = {member.name.split('/', 1)[0] for member in members}
        version = PREFIX.fullmatch(roots.pop()) if len(roots) == 1 else None
        if not version or not re.fullmatch('[0-9a-f]{40}', source):
            sys.exit(f'{path} is not a source archive of a release')
        files = []
        for member in members:
            if not member.isfile():
                sys.exit(f'{member.name} is not an ordinary file')
            mode = '100755' if member.mode & 0o100 else '100644'
            files.append((mode, member.name.split('/', 1)[1], archive.extractfile(member).read()))
    return version[1], source, files


def commit(message, parent, files):
    """Write the files as one commit. Git's own index, attributes and working tree stay out of it."""
    def data(body):
        return b'data %d\n%s\n' % (len(body), body)

    ref = 'refs/nestbolt/rust-source'
    stream = [f'commit {ref}\n'.encode()]
    for role in ('author', 'committer'):
        stream.append(f'{role} {git("var", f"GIT_{role.upper()}_IDENT")}\n'.encode())
    stream.append(data(message.encode()))
    if parent:
        stream.append(f'from {parent}\ndeleteall\n'.encode())
    for mode, name, body in files:
        stream += [f'M {mode} inline {name}\n'.encode(), data(body)]
    git('fast-import', '--quiet', '--force', input=b''.join(stream))
    made = git('rev-parse', ref)
    git('update-ref', '-d', ref)
    return made


def snapshot(path, remote='origin', push=False, start=False):
    """The commit that holds the archive's files, made now unless the branch already has it."""
    version, source, files = read(path)
    parent = None
    if git('ls-remote', '--heads', remote, f'refs/heads/{BRANCH}'):
        git('fetch', '--quiet', '--no-tags', remote, f'refs/heads/{BRANCH}')
        parent = git('rev-parse', 'FETCH_HEAD')
    elif push and not start:
        # A new first commit would hide that the branch, and the snapshots applications pin, went missing.
        sys.exit(f'{remote} has no {BRANCH} branch: restore it, or start a new one with --start')
    digest = hashlib.sha256(Path(path).read_bytes()).hexdigest()
    made = commit(f'Rust workspace from Nestbolt {version}\n\nSource: {source}\n'
                  f'Matches all files in {Path(path).name} (SHA-256 {digest}).\n', parent, files)
    tree = git('rev-parse', f'{made}^{{tree}}')
    for line in git('log', '--format=%H %T', parent).splitlines() if parent else []:
        existing, its_tree = line.split()
        if its_tree == tree:
            print(f'{BRANCH} already has {version} as {existing}', file=sys.stderr)
            return existing
    if push:
        # Never forced: when the branch has moved since the fetch, this fails and a new run continues from there.
        git('push', '--quiet', remote, f'{made}:refs/heads/{BRANCH}')
    print(f'{"Pushed" if push else "Made, not pushed:"} {version} as {made}', file=sys.stderr)
    return made


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('archive', type=Path, help='nestbolt-vX.Y.Z-source.tar.gz')
    parser.add_argument('--remote', default='origin', help='Remote with the branch (default: origin)')
    parser.add_argument('--push', action='store_true', help='Add the commit to the branch on the remote')
    parser.add_argument('--start', action='store_true', help='With --push, start the branch when the remote has none')
    args = parser.parse_args()
    revision = snapshot(args.archive, args.remote, args.push, args.start)
    for crate in ('nestbolt-core', 'nestbolt-validator'):
        print(f'{crate} = {{ git = "https://github.com/skulitom/Nestbolt.git", rev = "{revision}" }}')


if __name__ == '__main__':
    main()
