# Publishing Nestbolt

**Release and registry publication follow Artem's authorization.** v0.1.0 was
released and listed in the MCP Registry on 2026-10-14. On 2026-10-16 Artem
authorized the next GitHub release when ready; see
[reviewed decision 7](../docs/PLAN_V1_1.md#10-reviewed-decisions).
[v0.2.0-alpha.1](https://github.com/skulitom/Nestbolt/releases/tag/v0.2.0-alpha.1)
was published as a prerelease with [verified downloads and provenance](../benchmarks/results/preview-depth-published-20261016.md).
v0.2.0, released on 2026-11-28 on Artem's authorization of that day, was
listed in the MCP Registry the same day, after the
downloaded bundle's checksum, provenance and `mcpb/verify.mjs` run passed.
v0.3.0, released on 2026-12-11 on Artem's authorization of 2026-12-10, was
listed in the MCP Registry the same day on his word, after the downloaded
bundle's checksum, provenance and `mcpb/verify.mjs` run passed. v0.4.0,
released on 2026-12-17 under Artem's weekly agent releases of 2026-12-15, was listed in the MCP Registry the same day ([registry publication](https://github.com/skulitom/Nestbolt/actions/runs/49945030390)), after the downloaded
bundle's checksum, provenance and `mcpb/verify.mjs` run passed. v0.5.0,
released on 2026-12-22 on Artem's word, was listed in the MCP Registry the same day,
on his separate word, after the same checks ([registry publication](https://github.com/skulitom/Nestbolt/actions/runs/51146855602)). Artem authorized the v0.6.0 GitHub release on 2026-12-28, including the offline app.
Artem authorized the v0.6.1 GitHub release on 2026-12-28.
Artem authorized the v0.6.2 GitHub release on 2026-12-28.
Artem authorized the v0.6.3 GitHub release on 2026-12-29.
Artem authorized the v0.6.4 GitHub release on 2026-12-29.
v0.7.0 was released on 2026-12-31 under his weekly agent releases of 2026-12-15.
Registry publication is always a separate step.

Pushing a version tag runs **Release**: locked Rust 1.98.1 builds of `nestbolt`
and `nestbolt-mcp` for Windows x64 (C runtime linked statically, so no Visual C++
Redistributable is needed), Linux x64 (linked in a manylinux_2_28 container and
checked to need glibc 2.28 at most) and macOS arm64; version checks of both
executables; native archives; the Windows MCPB build, a real import-nest-validate
smoke test of the bundled server, the Node tests and MCPB 2.1.2 validation; the
WebAssembly package in `npm/` packed with `npm pack` as it stands (its own name
and version, `"private": true` kept, never `npm publish`ed), installed from the
packed file in an empty folder on Node 24 to run its README's Node example; the
browser app as one HTML file, `nestbolt-app.html`, with that package's engine in
it, opened from disk in Chromium and Firefox with no network; that same file in a
Windows program (`desktop/`), packed as `nestbolt-app-windows-x64.zip`, whose
`--self-test` nests in a hidden window from the unpacked ZIP; and
`mcp-publisher validate` of the generated registry entry. After every check
passes, it attests the archives, bundle, package and app and creates the GitHub
release with checksums: `SHA256SUMS`, and from v0.6.0 a
`<asset>.sha256` beside each archive and the app, as the bundle already had. Reruns skip identical release assets and fail on different bytes; they
never replace assets. Tags with a prerelease suffix produce a GitHub prerelease
and never become Latest. Only the highest stable tag becomes Latest. A rerun
refuses to change an existing release's preview status.

Once the release is out, the run's last job, **Cargo snapshot**, adds the source archive's files as one
commit to the branch `codex/rust-source`, for applications that pin the Rust crates (see
[CONTRIBUTING.md](../CONTRIBUTING.md#pin-the-rust-crates-in-cargo)). If only that job is red, the release itself is
complete: use **Re-run failed jobs**. A second run for the same release adds nothing. If it fails again, its last
lines say why; add the snapshot by hand, as CONTRIBUTING.md describes.

Pull requests that touch the distribution workflows, `mcpb/` or `server.json`,
and manual Release runs with an empty tag, run the same builds and checks as a
dry run, without attestation or release:

```sh
gh workflow run release.yml -R skulitom/Nestbolt
```

Registry publication is always a separate manual dispatch after
testing. It uses GitHub OIDC and skips versions already listed.

**Published registry versions are immutable. Publishing metadata-only permanently
prevents that version from ever getting its bundle.** The `metadata_only`
dispatch checkbox is an explicit fallback only when the release has no bundle.

## Release

Bump `[workspace.package] version` in `Cargo.toml` and `version` in
`npm/package.json` (the checks require them equal), commit, then tag that commit
and push the tag:

```sh
git tag vX.Y.Z
git push origin vX.Y.Z
```

The tag must be `v` plus that version: `X.Y.Z` for a stable release, or a SemVer
prerelease such as `0.2.0-alpha.1` for a preview. Build metadata (`+...`) is not
accepted. A manual Release run also requires an existing tag; dispatch it from that tag
(`--ref vX.Y.Z`), since the workflow and the scripts it calls change together. Never reuse a tag
for changed bytes. The manifest
template has no version: the builder inserts Cargo's. `server.json` stays
metadata-only; the entry writer stamps the release version, bundle URL and
SHA-256 into a generated copy and never edits the source metadata.

Preview builds still validate their generated metadata, but the separate
**Publish to MCP Registry** workflow accepts stable tags only. A GitHub preview
does not publish a new registry version.

The builder reads the server's live tool catalog and logs added or dropped names;
`mcpb/manifest.json` keeps curated one-line descriptions as display overrides.
A new tool uses the first sentence of its server description, at most 160
characters on a word boundary. A test checks the manifest names the server's tools.

## Test the download, then publish

On Windows, in a checkout whose Cargo.toml matches the release, with Node 24
(substitute the tag):

```sh
gh release download vX.Y.Z -R skulitom/Nestbolt -p nestbolt-windows-x64.mcpb -p nestbolt-windows-x64.mcpb.sha256 -D target/release-test
gh attestation verify target/release-test/nestbolt-windows-x64.mcpb --repo skulitom/Nestbolt --signer-workflow skulitom/Nestbolt/.github/workflows/release.yml
node mcpb/verify.mjs target/release-test/nestbolt-windows-x64.mcpb
```

The verifier extracts the bundle to fresh folders under `target/`, launches the
manifest command with a temporary workspace, imports a small SVG, nests it for
two seconds and validates the layout. It fails on writes outside the workspace,
changes to the extracted bundle or to repository sources, then removes its
folders. This is a regression check, not an OS sandbox. Non-Windows runs fail
unless given `--allow-skip`; a skip is not verification.

Then install the WebAssembly package by the release's address in a new, empty
folder and run the Node example from [npm/README.md](../npm/README.md) there
(saved as `example.mjs`); it prints `valid=true, placed=2`:

```sh
npm init --yes
npm install https://github.com/skulitom/Nestbolt/releases/download/vX.Y.Z/nestbolt-wasm-X.Y.Z.tgz
node example.mjs
```

Optionally install the bundle in Claude Desktop (**Settings > Extensions >
Install from file**), choose an existing workspace and nest a drawing. Then:

```sh
gh workflow run publish-registry.yml -R skulitom/Nestbolt -f tag=vX.Y.Z
```

Publication requires the release, verifies the bundle's attestation, validates
the entry with checksum-pinned mcp-publisher 1.8.1 and reads back the published
`fileSha256`.

## Local checks

```sh
cargo build --release --locked -p nestbolt-cli -p nestbolt-mcp
python scripts/build_web.py --skip-bundle
python scripts/npm_package.py --pack target/npm-pack
node --test mcpb/mcpb.test.mjs
node mcpb/build.mjs --binary target/release/nestbolt-mcp.exe
node mcpb/verify.mjs target/dist/mcpb/nestbolt-windows-x64.mcpb
node mcpb/build.mjs --registry-entry --tag vX.Y.Z --bundle target/dist/mcpb/nestbolt-windows-x64.mcpb
```

ZIP entry order, timestamps and text line endings are fixed; the same binary and
Node/zlib version give byte-identical bundles. Existing different outputs need a
fresh `--out`. Outputs default to `target/dist/`, which Git ignores. Both the
bundle and the archives carry `LICENSE` and `THIRD_PARTY_NOTICES`; archives also
carry `README.md` and `llms.txt`, and the Windows ZIP also `START-HERE.txt`.

The packaging scripts are adapted from skulitom's MIT-licensed Inkbolt
distribution scripts. Glama and awesome-mcp-servers submissions are manual.
