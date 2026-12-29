**Zoom into any corner of a sheet and check the files on a USB drive before cutting.** Both features work offline. Thanks to [drdjeggers-cmyk](https://github.com/skulitom/Nestbolt/issues/115#issuecomment-8175805595) for the workshop example.

### Take Nestbolt to the workshop

- **[Download the single HTML file](https://github.com/skulitom/Nestbolt/releases/download/v0.6.3/nestbolt-app.html)** for Windows, macOS or Linux. Copy `nestbolt-app.html` by USB and open it in Chrome or Edge 109+ or Firefox 115+. The workshop computer needs no installation, PowerShell or internet connection.
- **[Download the Windows app](https://github.com/skulitom/Nestbolt/releases/download/v0.6.3/nestbolt-app-windows-x64.zip)** for 64-bit Windows 10 or 11. Extract the ZIP and open `nestbolt-app.exe`. It uses WebView2 and is unsigned, so Windows may show a warning. The ZIP also includes the offline HTML.
- **Upgrading?** Wait for imports to finish and save a **Project ZIP** before moving or replacing your app. Keep the original ZIP. Use **Open ZIP** in v0.6.3 and check the boards, drawings and quantities. [Where saved jobs live](https://github.com/skulitom/Nestbolt/blob/v0.6.3/docs/PRIVACY.md#what-it-keeps-between-runs) depends on the browser and file location. The [hosted app](https://skulitom.github.io/Nestbolt/) is updated separately.

### Try it on a job

1. Choose **Open DXF folder**, check the drawings and quantities, then press **Nest**. Point at a detail and turn the wheel. You can also use **+** and **−** above the sheet. **Pan** lets you drag across parts without moving them. Switch it off to edit, or use **Fit sheet** to see the whole layout.
2. **Check for missing cuts** names drawings that need a closer look. Skipped contours and unopened drawings can affect a job even when every quantity matches. Look for `CHECK-BEFORE-CUTTING.txt` in the cutting ZIP and flags on the printed list and in the CSVs.
3. Use **Download all sheets (ZIP)**. After copying it to the workshop drive, choose **[Check sheet files](https://github.com/skulitom/Nestbolt/blob/v0.6.3/docs/ORDERS.md#check-sheet-files)**. Pick that ZIP, or select the extracted `sheets` folder to check just the DXFs. Nestbolt lists missing, extra and changed files, including obsolete copies of sheets since marked **Already cut**.

**A match confirms the files agree with the open job.** Compare dimensions, holes, layers and outlines with the originals in your cutting software before using a machine. Review [shared cuts](https://github.com/skulitom/Nestbolt/blob/v0.6.3/docs/COMMON_LINES.md) in CAM to avoid duplicate passes. [LEADIN paths](https://github.com/skulitom/Nestbolt/blob/v0.6.3/docs/LEAD_INS.md) are review guides. [LightBurn project nesting](https://github.com/skulitom/Nestbolt/blob/v0.6.3/docs/LBRN2.md) remains a preview.

### Other changes

- Large ZIP downloads and comparisons show progress, support cancellation and check each board once. The app rejects more kinds of damaged projects before switching jobs.
- A single part with quarter-turn rotations on clear stock can fit directly. Timed searches can spend more time getting a first layout on a leftover while reserving time for the other sheets.
- The importer recognises a self-crossing outline even when the two lobes have equal area. The CLI and MCP server name drawings with skipped crossing outlines in `skipped_at_import` and keep size warnings for names containing `#`.
- R, M, L and Ctrl+Z work with non-Latin keyboard layouts.

### Other downloads and verification

The native archives include `nestbolt` and `nestbolt-mcp` for Windows x64, Linux x64 (glibc 2.28+) and macOS Apple silicon. For Claude Desktop on Windows use `nestbolt-windows-x64.mcpb`. The [small source archive](https://github.com/skulitom/Nestbolt/releases/download/v0.6.3/nestbolt-v0.6.3-source.tar.gz) includes the Rust workspace, lockfile and test inputs. [Install the WebAssembly package](https://github.com/skulitom/Nestbolt/blob/v0.6.3/npm/README.md) with `npm install https://github.com/skulitom/Nestbolt/releases/download/v0.6.3/nestbolt-wasm-0.6.3.tgz`.

Check each download against its `.sha256` file or [SHA256SUMS](https://github.com/skulitom/Nestbolt/releases/download/v0.6.3/SHA256SUMS). To verify the HTML file and its provenance with the checksum file beside it, run

```sh
sha256sum --check nestbolt-app.html.sha256
gh attestation verify nestbolt-app.html --repo skulitom/Nestbolt --signer-workflow skulitom/Nestbolt/.github/workflows/release.yml
```

[MCP Registry publication](https://github.com/skulitom/Nestbolt/blob/v0.6.3/mcpb/PUBLISHING.md) is a separate step.
