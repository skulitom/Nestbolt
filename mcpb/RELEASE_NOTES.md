**Find a small part on a crowded sheet, zoom in to move or turn it, then print a map for sorting.** Nestbolt v0.6.2 also gets large orders to a usable layout sooner and checks saved layouts again when you reopen them.

### Take Nestbolt to the workshop

- **[Download the single HTML file](https://github.com/skulitom/Nestbolt/releases/download/v0.6.2/nestbolt-app.html)** for Windows, macOS or Linux. Copy `nestbolt-app.html` by USB and open it in Chrome or Edge 109+ or Firefox 115+. The workshop computer needs no installation, PowerShell or internet connection. Drawings and orders stay on the computer.
- **[Download the Windows app](https://github.com/skulitom/Nestbolt/releases/download/v0.6.2/nestbolt-app-windows-x64.zip)** for 64-bit Windows 10 or 11. Extract the ZIP and open `nestbolt-app.exe`. It uses WebView2 and is unsigned, so Windows may show a warning. The ZIP also includes the offline HTML.
- **Upgrading?** Wait for imports to finish and use **Project ZIP** before replacing your app. Keep the original ZIP. Use **Open ZIP** in v0.6.2 and check the board names, quantities and layout. [Where saved jobs live](https://github.com/skulitom/Nestbolt/blob/v0.6.2/docs/PRIVACY.md#what-it-keeps-between-runs) depends on the browser and file location. The [hosted app](https://skulitom.github.io/Nestbolt/) is updated separately.

### Try a job

1. **Open DXF folder** preselects the DXFs in the chosen folder and skips subfolders. If there’s one CSV or TSV and no pending order, tick **Review quantities from** above the drawings. Open the drawings, check the names and totals, then choose **Apply order**.
2. Check sheet size, units, spacing and quantities. Choose **Nest**. For a large order, try **Advanced → Quick initial layout**. When a complete layout appears, choose **Stop and use this layout** or keep searching to save material. Starting workers and checking the result can add time to the search budget.
3. Use **Find part** to search for a filename or a specific copy such as `Bracket.dxf #2`. Choose **Zoom to part**, drag the copy or use **Rotate left** or **Rotate right**. **Escape** cancels a drag and clears the selection. **Fit sheet** restores the full view. Zoom leaves cutting dimensions unchanged.
4. Confirm **Order matches**, check the result and open **Cutting list → Show sheet positions**. Select a map for a closer look or print the list. The maps add no marks to the cutting files. For a revision, mark finished sheets **Already cut** before applying the new totals.

**Check for missing cutouts.** An outline that crosses itself in two equal lobes can be skipped at import, even inside a part. The app repeats a warning beside the layout. In the CLI or MCP server, check the import warnings as well as the result. If you see `degenerate contour skipped`, compare the cutting files with your originals and correct any missing cuts before using a machine. A valid layout and matching quantities cannot detect a missing hole.

### What else changed

- The offline app decodes the engine once and shares the checked bytes with its workers. Large jobs can show a layout while the detailed search is still getting ready. For eligible timed searches on plain stock, the browser can finish on a complete, independently checked layout when a search step runs long.
- Reopening a saved job rechecks geometry and quantities on every nested board. A damaged board list that could hide drawings leaves the open job intact. An interrupted edit check keeps the change for **Retry check** or **Undo**. Cutting downloads and marking new sheets cut wait for a successful check.
- DXF filenames and layers containing `#` stay distinct. Project and cutting ZIPs use valid, reproducible dates.

See the [order and editing guide](https://github.com/skulitom/Nestbolt/blob/v0.6.2/docs/ORDERS.md). Review exports in your cutting software before starting a machine. [LightBurn project nesting](https://github.com/skulitom/Nestbolt/blob/v0.6.2/docs/LBRN2.md) remains a preview. Review [shared cuts](https://github.com/skulitom/Nestbolt/blob/v0.6.2/docs/COMMON_LINES.md) in CAM to avoid duplicate passes. [LEADIN paths](https://github.com/skulitom/Nestbolt/blob/v0.6.2/docs/LEAD_INS.md) are review guides.

### Other downloads and verification

The native archives include `nestbolt` and `nestbolt-mcp` for Windows x64, Linux x64 (glibc 2.28+) and macOS Apple silicon. For Claude Desktop on Windows use `nestbolt-windows-x64.mcpb`. The [small source archive](https://github.com/skulitom/Nestbolt/releases/download/v0.6.2/nestbolt-v0.6.2-source.tar.gz) includes the Rust workspace, lockfile and test inputs. [Install the WebAssembly package](https://github.com/skulitom/Nestbolt/blob/v0.6.2/npm/README.md) with `npm install https://github.com/skulitom/Nestbolt/releases/download/v0.6.2/nestbolt-wasm-0.6.2.tgz`.

Check each download against its `.sha256` file or [SHA256SUMS](https://github.com/skulitom/Nestbolt/releases/download/v0.6.2/SHA256SUMS). To verify the HTML file and its provenance with the checksum file beside it, run

```sh
sha256sum --check nestbolt-app.html.sha256
gh attestation verify nestbolt-app.html --repo skulitom/Nestbolt --signer-workflow skulitom/Nestbolt/.github/workflows/release.yml
```

[MCP Registry publication](https://github.com/skulitom/Nestbolt/blob/v0.6.2/mcpb/PUBLISHING.md) is a separate step.
