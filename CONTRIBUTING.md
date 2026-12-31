# Contributing

Read [the plan](docs/PLAN.md), [status](docs/STATUS.md) and [architecture](docs/ARCHITECTURE.md)
before changing scope. The initial development path is Windows, with Linux checks
in CI. Python scripts use only the standard library.

Run `python scripts/check.py`. Add `--smoke` when changing the geometry adapter,
benchmark runner or upstream versions. Regenerate dependency notices after any
lockfile change with `python scripts/notices.py`. Commit Cargo.lock and the exact
Sparrow benchmark lock. Never edit files in Cargo's registry or the upstream cache.

Original smoke geometry can be regenerated with `python scripts/generate_smoke.py`.
Review both the fixture changes and checksums. Imported benchmark datasets need
their own source and licence records before inclusion. Do not tune on held-out jobs.

Keep computational geometry in `core`, transport handling in `cli`/`mcp`/`wasm`,
and the independent validator separate from jagua-rs. Tests should target failure
modes and geometric invariants. Keep performance claims tied to frozen results.

Rust applications that import and export drawings can build `nestbolt-core`
with `default-features = false` on their Cargo dependency. This provides
`curves`, `import`, `export` and `lightburn` without compiling Jagua or Sparrow.
Enable the default `search` feature to use the nesting and project APIs.
Cargo combines features when multiple callers depend on the same crate in one
build. Check the drawing-only build with
`cargo test -p nestbolt-core --locked --no-default-features`.

Workflows and bundle scripts are ordinary source files. There is no extension
allowlist; any future repository guard must allow `.github/workflows/*.yml`, MCPB
scripts/manifests, schemas and notices. Never publish releases or registry entries
without Artem's instruction. Do not add telemetry or remote geometry processing.
The one exception is the hosted app's anonymous visit counts and error reports, which Artem
approved on 29 December 2026: `docs/PRIVACY.md` lists all they send, and an error's message is
never sent. Add nothing to them without his instruction, and keep them out of every other build.

## The app in Chinese

`?lang=zh` in the address shows the browser app in Simplified Chinese, for example
`nestbolt-app.html?lang=zh`. It is a preview: nothing in the app leads there, and a
note above the page says that the words are not all checked by a native speaker.

Write every sentence in English, as before. `web/src/language.ts` looks it up in
`web/src/zh.json` when it is put on the page, and shows it in English when it has
no entry. `zh-engine.json` holds the engine's messages that say why a nest failed;
its other messages, files and projects stay English. Two habits help:

- one whole sentence in the code instead of joined pieces;
- `{...NAME}` on an element whose own text or title is a name that somebody chose,
  such as a layer called "Cut". It does not cover the elements inside.

Before a release, `node scripts/check_language.cjs` lists the sentences without
Chinese and the entries that no sentence uses any more. The words that a workshop
in China settled are in [issue 150](https://github.com/skulitom/Nestbolt/issues/150).

## Pin the Rust crates in Cargo

For v0.3.0, add these lines under `[dependencies]` in your application's `Cargo.toml`.
Use the same full revision for both crates so Cargo shares one copy of the validator.

```toml
nestbolt-core = { git = "https://github.com/skulitom/Nestbolt.git", rev = "01d0b72474904591f52d18332963f7e571ca571a" }
nestbolt-validator = { git = "https://github.com/skulitom/Nestbolt.git", rev = "01d0b72474904591f52d18332963f7e571ca571a" }
```

This [snapshot](https://github.com/skulitom/Nestbolt/commit/01d0b72474904591f52d18332963f7e571ca571a)
contains the same 217 files as the [v0.3.0 source archive](#use-the-rust-crates-from-a-releases-source-archive).
It has no parent commit. With an empty Cargo cache on Windows, Cargo 1.98.1
fetched just that commit and stored a 656,109-byte Git pack for Nestbolt.
Cargo downloads other dependencies, including Sparrow for search, separately.
Commit your application's `Cargo.lock` and use `cargo build --locked` to repeat the build.

For v0.4.0's code, set both revisions to [`51bbba066b6654482b4e7fb21e4ea649c8b48c47`](https://github.com/skulitom/Nestbolt/commit/51bbba066b6654482b4e7fb21e4ea649c8b48c47).
That snapshot of [`f0a32baf`](https://github.com/skulitom/Nestbolt/commit/f0a32baf095c7545b4cddae80f13c7b856ddd27c)
has the same 218 files as the v0.4.0 source archive, with the same crates and
examples. Only the version number in `Cargo.toml` and `Cargo.lock` (0.3.0 in the
snapshot) and the wording of `README.md` and `llms.txt` differ (compared on 17 December 2026).
For v0.7.0's, set them to [`378ccb268b9f19dc9c460591d7a4bac3d1fbbbc6`](https://github.com/skulitom/Nestbolt/commit/378ccb268b9f19dc9c460591d7a4bac3d1fbbbc6),
which has the files of its source archive.
v0.5.0 to v0.6.4 have no snapshot yet: use a release's
[source archive](#use-the-rust-crates-from-a-releases-source-archive) or a
[sparse checkout](#use-the-rust-crates-from-a-small-checkout).
The release workflow adds one for each later release: find the commit named after the release in
[`codex/rust-source`](https://github.com/skulitom/Nestbolt/commits/codex/rust-source)
and set both revisions to its full hash. If a release has none there, use its source archive.
Using the release tag or a commit from `main` directly in Cargo still pulls in
the multi-gigabyte benchmark history. For other revisions, use a
[sparse checkout](#use-the-rust-crates-from-a-small-checkout).

The [release workflow](.github/workflows/release.yml) adds each release's snapshot
to `codex/rust-source`, from the source archive it has published, with the
previous snapshot as the only parent. To add an earlier release's by hand,
download its source archive, check its SHA-256 and run
`python scripts/rust_snapshot.py nestbolt-vX.Y.Z-source.tar.gz --push`. An archive
whose files are already there adds nothing. Merging `main` into that branch would
bring back the full history.

## Use the Rust crates from a release's source archive

Download [nestbolt-v0.7.0-source.tar.gz](https://github.com/skulitom/Nestbolt/releases/download/v0.7.0/nestbolt-v0.7.0-source.tar.gz)
(768,038 bytes) to the directory containing your application folder. This
archive includes the Cargo workspace, lockfile, crates, examples and test
datasets. It leaves out the benchmark evidence and Git history. Like the
other assets, it has a build provenance attestation. GitHub's own tag archives
also omit `benchmarks/` except for `benchmarks/datasets/B` from v0.3.0 onwards.

Check the SHA-256 against [SHA256SUMS](https://github.com/skulitom/Nestbolt/releases/download/v0.7.0/SHA256SUMS)
before extracting. The v0.7.0 source archive's digest is
`7aca610168dad2c56fd3b9cff8a013561e478da906f2a461e4c207d917f0cc87`.
Use `Get-FileHash nestbolt-v0.7.0-source.tar.gz` in PowerShell or
`sha256sum nestbolt-v0.7.0-source.tar.gz` on Linux. Extract into a new folder
beside your application.

```sh
mkdir nestbolt-src
tar -xzf nestbolt-v0.7.0-source.tar.gz --strip-components=1 -C nestbolt-src
```

Keep the workspace manifest in place. Add the crates you use to your
application's `Cargo.toml`.

```toml
[dependencies]
nestbolt-core = { path = "../nestbolt-src/crates/core" }
nestbolt-validator = { path = "../nestbolt-src/crates/validator" }
```

Cargo still fetches dependencies, including Sparrow for the default search
feature. For a drawing-only build, add `default-features = false` inside
the braces for `nestbolt-core` to skip compiling Jagua and Sparrow.

`nestbolt-validator` packages for crates.io (`cargo package -p
nestbolt-validator`). `nestbolt-core` can only follow once Sparrow, a Git
dependency, is on crates.io.

## Use the Rust crates from a small checkout

For an application that uses Nestbolt as a Rust library, clone the release
beside your application and check out the crates directory. Git's blob filter
and sparse checkout let the benchmark archives stay on the server.

```sh
git clone --filter=blob:none --sparse --depth 1 --branch v0.5.0 https://github.com/skulitom/Nestbolt.git nestbolt-src
git -C nestbolt-src sparse-checkout set crates
git -C nestbolt-src rev-parse HEAD
```

For this release, verify that the last command prints
`26f77e8b21b8f88aadddc8660cc88321f730c202`. Record the revision in your
build setup so teammates and CI use the same source. Use the same path
dependencies as for the [release archive](#use-the-rust-crates-from-a-releases-source-archive).
On Windows this checkout used 1,639 KiB of Git packs and 4.82 MiB of
working files before compiling (2026-12-22). Rust dependencies
and build outputs take additional space. A new development revision can be
pinned by fetching its full commit and then checking it out in the same clone.

```sh
git -C nestbolt-src fetch --depth 1 --filter=blob:none origin <full-commit>
git -C nestbolt-src checkout --detach FETCH_HEAD
```
