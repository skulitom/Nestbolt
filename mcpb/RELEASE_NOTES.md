**Long tapered parts and L sections can share a sheet where v0.6.4 took more.** A seven-piece order with four tapers goes from five sheets to three, and thirty angles and tabs from two sheets to one.

### Take Nestbolt to the workshop

- **[Download the single HTML file](https://github.com/skulitom/Nestbolt/releases/download/v0.7.0/nestbolt-app.html)** for Windows, macOS or Linux. Copy `nestbolt-app.html` by USB and open it in Chrome or Edge 109+ or Firefox 115+. The workshop computer needs no installation, PowerShell or internet connection.
- **[Download the Windows app](https://github.com/skulitom/Nestbolt/releases/download/v0.7.0/nestbolt-app-windows-x64.zip)** for 64-bit Windows 10 or 11. Extract the ZIP and open `nestbolt-app.exe`. It uses WebView2 and is unsigned, so Windows may show a warning. The ZIP also includes the offline HTML.
- **Upgrading?** Wait for imports to finish and save a **Project ZIP** before moving or replacing your app. Keep the original ZIP. Use **Open ZIP** in v0.7.0 and check the boards, drawings and quantities. [Where saved jobs live](https://github.com/skulitom/Nestbolt/blob/v0.7.0/docs/PRIVACY.md#what-it-keeps-between-runs) depends on the browser and file location. The [hosted app](https://skulitom.github.io/Nestbolt/) is updated separately.

### What changed

- **[Tapers](https://github.com/skulitom/Nestbolt/blob/v0.7.0/docs/EMBEDDING.md#when-two-tapers-can-share-a-sheet) and [L sections](https://github.com/skulitom/Nestbolt/blob/v0.7.0/docs/EMBEDDING.md#when-long-l-sections-can-share-a-row).** The search turns every second long part by 180° or staggers the short arms, and fits smaller parts in the gaps. Nothing is mirrored. It tries this on one size of clear rectangular stock, for parts that may turn, and uses it only when a complete layout needs fewer sheets and passes the independent check.
- **Moving parts in the app.** The sheet stays under the pointer when a move or a turn does not fit. What is wrong is said beside the buttons, and **Show** or **Show all** opens the full text. A long list of sheets scrolls back up with the wheel. Tab no longer slides the app out of a wide window, and the words "sheet size" select the width, so that typing replaces it.
- **Engraving frames that would be cut out.** When no layer of a DXF has a cutting name such as `CUT`, a closed frame on another layer becomes a hole in its plate. The import now names such layers, and the app offers to keep them on the part, unless parts are drawn on that layer too. What is cut does not change until you answer.
- **Older DXF files from Asia.** Drawings that name `GB2312`, `BIG5`, `KSC5601` or `DOS932` as their code page were refused, and now open. If a drawing names no code page, a message shows a name that may be wrong.
- **A drawing that no longer opens.** If its parts were locked or already cut, **Leave it out** gives up their places after saying how many copies, and Nest goes on. What an import says of missing or changed parts stays while you answer the app's questions.
- **Too little stock.** When the sheets are certainly too few for the order, the message no longer blames a part that would fit. It says how many sheets are needed at least.
- **Windows app.** Its icon is sharp at every screen scale.

### Try the two layouts

From the [extracted source archive](https://github.com/skulitom/Nestbolt/releases/download/v0.7.0/nestbolt-v0.7.0-source.tar.gz), with the v0.7.0 CLI on your path, run

```sh
nestbolt sheets --job examples/taper-job.json --output tapers.json --seconds 3
nestbolt sheets --job examples/angle-job.json --output angles.json --seconds 3
```

Look for three sheets and one sheet. The first preview can still show more. **Repeatable** searches skip both layouts and keep work version 7, so a repeated search that finishes within its time limit gives the same layout as in v0.6.4.

Before cutting, check the stock, dimensions, kerf, holes and layers in your CAM software. Review [shared cuts](https://github.com/skulitom/Nestbolt/blob/v0.7.0/docs/COMMON_LINES.md) for duplicate passes. [LEADIN paths](https://github.com/skulitom/Nestbolt/blob/v0.7.0/docs/LEAD_INS.md) are review guides. [LightBurn project nesting](https://github.com/skulitom/Nestbolt/blob/v0.7.0/docs/LBRN2.md) remains a preview.

### Other downloads and verification

The native archives include `nestbolt` and `nestbolt-mcp` for Windows x64, Linux x64 (glibc 2.28+) and macOS Apple silicon. For Claude Desktop on Windows use `nestbolt-windows-x64.mcpb`. The [small source archive](https://github.com/skulitom/Nestbolt/releases/download/v0.7.0/nestbolt-v0.7.0-source.tar.gz) includes the Rust workspace, lockfile and test inputs. [Install the WebAssembly package](https://github.com/skulitom/Nestbolt/blob/v0.7.0/npm/README.md) with `npm install https://github.com/skulitom/Nestbolt/releases/download/v0.7.0/nestbolt-wasm-0.7.0.tgz`.

Check each download against its `.sha256` file or [SHA256SUMS](https://github.com/skulitom/Nestbolt/releases/download/v0.7.0/SHA256SUMS). To verify the HTML file and its provenance with the checksum file beside it, run

```sh
sha256sum --check nestbolt-app.html.sha256
gh attestation verify nestbolt-app.html --repo skulitom/Nestbolt --signer-workflow skulitom/Nestbolt/.github/workflows/release.yml
```

[MCP Registry publication](https://github.com/skulitom/Nestbolt/blob/v0.7.0/mcpb/PUBLISHING.md) is a separate step.
