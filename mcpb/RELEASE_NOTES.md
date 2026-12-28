**Open a folder of DXFs, turn one part on the sheet and check every quantity against your order.** Nestbolt v0.6.1 works offline on the workshop PC. Your drawings and order stay on the computer.

### Get the app

- **[Download the single HTML file](https://github.com/skulitom/Nestbolt/releases/download/v0.6.1/nestbolt-app.html)** for Windows, macOS or Linux. Copy `nestbolt-app.html` to the workshop PC by USB and open it in Chrome or Edge 109+ or Firefox 115+. No installation, PowerShell or internet connection is needed there.
- **[Download the Windows app](https://github.com/skulitom/Nestbolt/releases/download/v0.6.1/nestbolt-app-windows-x64.zip)** for 64-bit Windows 10 or 11. Extract the ZIP and open `nestbolt-app.exe`. The program uses WebView2 and is unsigned, so Windows may show a warning. The same offline HTML is in the ZIP.
- **Upgrading from v0.6.0?** Wait for imports to finish, then save your job with **Project ZIP** before replacing the app. Use **Open ZIP** in v0.6.1 to continue. See [where saved jobs live](https://github.com/skulitom/Nestbolt/blob/v0.6.1/docs/PRIVACY.md#what-it-keeps-between-runs). The [hosted browser app](https://skulitom.github.io/Nestbolt/) is updated separately.

### Try one job

1. Under **Parts**, use **Open DXF folder**. All DXFs directly in that folder start selected. Subfolders are skipped so backup drawings stay out. You can also use **Choose files** and press **Ctrl+A** in a folder of drawings.
2. Enter quantities, choose an order CSV or paste two columns from a spreadsheet. Review names, quantities and differences before choosing **Apply order**. Check drawing units, layers, sheet size and spacing.
3. Click **Nest**. Select a copy on the sheet to drag it or use **Rotate left** or **Rotate right**. The controls above the sheet show its angle. With the default angles each step is 90°.
4. Check **Counts by design** and print the **Cutting list** for sorting. For a revision, mark finished sheets **Already cut** before applying the new totals. The order check counts those copies and the cutting ZIP leaves out finished sheets.

A difference between the applied order and the job blocks nesting and cutting downloads. A partial layout needs explicit approval to download. The cutting ZIP for an imported order includes a per-sheet list and an order check. See the [workshop guide](https://github.com/skulitom/Nestbolt/blob/v0.6.1/docs/ORDERS.md) for examples.

### Precautions for v0.6.1

- Click empty sheet space when you finish editing a part. Escape clears the highlight but can leave keyboard shortcuts active on the last copy. Use **Undo** if it moves or turns unexpectedly.
- If you split a DXF by layer, a `#` in the filename or a layer name can hide the board choices. For a new job, use a copy with names that omit `#` and match the filename in your order.
- If an error interrupts a layout check after an edit, stop even if the previous **valid** message is still on screen. Reopen the app and load a copy saved before the edit. Check the layout again before using the cutting list or marking a sheet cut.

See [changes on `main` since this release](https://github.com/skulitom/Nestbolt/blob/main/docs/STATUS.md#on-main-since-v061) for the fixes.

### Fixes

- Batch progress shows how many files have been processed at each stage. Project controls wait for a slow import or project load to finish so drawings cannot spill into a new job.
- Nestbolt checks ZIP entries, duplicate filenames and required project fields before replacing your open job. In v0.6.1, a damaged list of boards can still hide drawings on the next save. Keep the original ZIP and check the board names and counts after reopening a split job.
- Requesting mirrored parts now preserves the original drawn sheet. The app also avoids redundant searches for a single part with lead-ins on plain stock.

Review the exported files in your cutting software before starting a machine. [LightBurn project nesting](https://github.com/skulitom/Nestbolt/blob/v0.6.1/docs/LBRN2.md) remains a preview. Review [shared cuts](https://github.com/skulitom/Nestbolt/blob/v0.6.1/docs/COMMON_LINES.md) in CAM to avoid duplicate passes. [LEADIN paths](https://github.com/skulitom/Nestbolt/blob/v0.6.1/docs/LEAD_INS.md) are review guides.

### Other downloads and verification

The native archives include `nestbolt` and `nestbolt-mcp` for Windows x64, Linux x64 (glibc 2.28+) and macOS Apple silicon. For Claude Desktop on Windows use `nestbolt-windows-x64.mcpb`. The [small source archive](https://github.com/skulitom/Nestbolt/releases/download/v0.6.1/nestbolt-v0.6.1-source.tar.gz) includes the Rust workspace, lockfile and test inputs. [Install the WebAssembly package](https://github.com/skulitom/Nestbolt/blob/v0.6.1/npm/README.md) with `npm install https://github.com/skulitom/Nestbolt/releases/download/v0.6.1/nestbolt-wasm-0.6.1.tgz`.

Check each download against its `.sha256` file or [SHA256SUMS](https://github.com/skulitom/Nestbolt/releases/download/v0.6.1/SHA256SUMS). To verify the HTML file and its provenance with the checksum file beside it, run

```sh
sha256sum --check nestbolt-app.html.sha256
gh attestation verify nestbolt-app.html --repo skulitom/Nestbolt --signer-workflow skulitom/Nestbolt/.github/workflows/release.yml
```

[MCP Registry publication](https://github.com/skulitom/Nestbolt/blob/v0.6.1/mcpb/PUBLISHING.md) is a separate step.
