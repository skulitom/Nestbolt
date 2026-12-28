**Nestbolt now runs on a workshop PC with no internet connection.** Download the app on another computer,
copy it across, and open it. Your drawings stay on the computer. No installation, terminal or account is needed.

| Choose your app | How to open it |
| --- | --- |
| [Windows app for 64-bit Windows 10 and 11](https://github.com/skulitom/Nestbolt/releases/download/v0.6.0/nestbolt-app-windows-x64.zip) | Extract the ZIP and double-click `nestbolt-app.exe`. The ZIP also contains the HTML file. |
| [One offline HTML file](https://github.com/skulitom/Nestbolt/releases/download/v0.6.0/nestbolt-app.html) | Open `nestbolt-app.html` in Chrome or Edge 109+, or Firefox 115+. Works on Windows, macOS and Linux. |
| [Browser app](https://skulitom.github.io/Nestbolt/) | Open the site without downloading a release. It is deployed separately from `main`. |

The Windows app is unsigned, so Windows may show a warning. You can use the HTML file instead. The window uses
Microsoft WebView2 and falls back to the browser if WebView2 is unavailable. See [where each app saves projects](https://github.com/skulitom/Nestbolt/blob/v0.6.0/docs/PRIVACY.md#what-it-keeps-between-runs).
Use **Project ZIP** before moving a project to another computer, replacing the HTML file or switching apps.

### Try a job

1. Drop your SVG or DXF drawings onto the window. A separate DXF for each design works.
2. Check the sizes, layers and quantities. Each new part starts at one copy. Use the **×** on a row to leave it out.
3. Choose a sheet size, set the spacing and press **Nest**. Check the result against your order.
4. Download the sheets as SVG or DXF. If a sheet has already been cut, tick **Already cut** before revising the job.
   Nestbolt keeps those parts in place and leaves that sheet out of the next download, even if the order
   shrinks and you cut the last sheet first. Revised quantities include copies already cut or locked.

### What else changed since v0.5.0

- **Drawings and boards.** Keep pockets, drill marks and engraving with their parts. Make a mirrored copy for a left/right pair.
  Separate cut layers into boards with their own stock and settings. The ZIP includes every nested board and the app names
  boards left out. Reopening a drawing carries over matching parts, locks and import choices. Check the notices for changes.
- **DXF.** Export in inches or use lines and circular arcs for cutting software that cannot read splines and ellipses.
  Parts inside holes come before those holes, then the outside contours. Check the cutting order in your CAM software.
- **Stock and quotes.** Use a leftover first, turn a drawn sheet and see which sheets repeat.
  Enter prices by sheet size, cutting passes and a speed for scoring or engraving. See what an order change costs.
- **Command line and agents.** On Windows, `nestbolt nest *.dxf --sheet 1000x600` opens the drawings in a folder.
  `--quantity plate=4` works for a one-part `plate.dxf`. Naming individual quantities selects just those designs.
  The summary and `left_out` name unrequested parts. The CLI and MCP can run several searches in parallel.
  The Windows command-line archive contains `START-HERE.txt`. For a window, choose the **Windows app** above.

### Check before you upgrade

- The repeatable work clock is `nestbolt-work-v7`. Results can change on orders over 12 sheets and orders with a
  sheet limit. For reproducible comparisons, keep the build, inputs, seed, work budget and thread count fixed and
  check `repeatable`. The CLI's `--repeatable` defaults to one search. Specify `threads` in MCP to hold that count
  fixed across machines. A short wall-clock search may take up to about five seconds for a first layout.
  See the [search contract](https://github.com/skulitom/Nestbolt/blob/v0.6.0/docs/SEARCH_CONTRACT.md).
- The [schemas](https://github.com/skulitom/Nestbolt/tree/v0.6.0/schemas) include new request and report fields.
  Earlier versions reject new options such as `cut_sheets`, `dxf_inches` and `dxf_arcs`. The MCP import reply
  omits detailed entries available in the saved library. Review [changes for integrations](https://github.com/skulitom/Nestbolt/blob/v0.6.0/docs/EMBEDDING.md).
- [LightBurn project nesting](https://github.com/skulitom/Nestbolt/blob/v0.6.0/docs/LBRN2.md) remains a preview.
  Check drawing units and import messages before cutting. [Import acceptance](https://github.com/skulitom/Nestbolt/blob/v0.6.0/docs/STATUS.md#v11--real-shop-files)
  remains open. Published comparisons still refer to the frozen v1 build.
- [Common-line cutting](https://github.com/skulitom/Nestbolt/blob/v0.6.0/docs/COMMON_LINES.md) can increase material use.
  Prepare shared cuts in CAM to avoid duplicate passes. [LEADIN](https://github.com/skulitom/Nestbolt/blob/v0.6.0/docs/LEAD_INS.md)
  paths are review guides. Generate the actual leads in your cutting software.

### Other downloads and verification

The platform archives contain `nestbolt` and `nestbolt-mcp` for Windows x64, Linux x64 (glibc 2.28+) and macOS
Apple silicon. For Claude Desktop on Windows use `nestbolt-windows-x64.mcpb`.
`nestbolt-v0.6.0-source.tar.gz` contains the Rust workspace, lockfile and test inputs without the benchmark history.
[Install the WebAssembly package](https://github.com/skulitom/Nestbolt/blob/v0.6.0/npm/README.md) with
`npm install https://github.com/skulitom/Nestbolt/releases/download/v0.6.0/nestbolt-wasm-0.6.0.tgz`.

Check each file against the matching `.sha256` or [SHA256SUMS](https://github.com/skulitom/Nestbolt/releases/download/v0.6.0/SHA256SUMS).
For example, after downloading the HTML and its checksum, run

```sh
sha256sum --check nestbolt-app.html.sha256
gh attestation verify nestbolt-app.html --repo skulitom/Nestbolt --signer-workflow skulitom/Nestbolt/.github/workflows/release.yml
```

On Windows compare `(Get-FileHash nestbolt-app.html -Algorithm SHA256).Hash` with `nestbolt-app.html.sha256`.
[MCP Registry publication](https://github.com/skulitom/Nestbolt/blob/v0.6.0/mcpb/PUBLISHING.md) is a separate step.
