**A panel can use the full width left inside the margins and edge allowances.** If an earlier search rejected a part that just fits, try the same job again with your original spacing.

### Take Nestbolt to the workshop

- **[Download the single HTML file](https://github.com/skulitom/Nestbolt/releases/download/v0.6.4/nestbolt-app.html)** for Windows, macOS or Linux. Copy `nestbolt-app.html` by USB and open it in Chrome or Edge 109+ or Firefox 115+. The workshop computer needs no installation, PowerShell or internet connection.
- **[Download the Windows app](https://github.com/skulitom/Nestbolt/releases/download/v0.6.4/nestbolt-app-windows-x64.zip)** for 64-bit Windows 10 or 11. Extract the ZIP and open `nestbolt-app.exe`. It uses WebView2 and is unsigned, so Windows may show a warning. The ZIP also includes the offline HTML.
- **Upgrading?** Wait for imports to finish and save a **Project ZIP** before moving or replacing your app. Keep the original ZIP. Use **Open ZIP** in v0.6.4 and check the boards, drawings and quantities. [Where saved jobs live](https://github.com/skulitom/Nestbolt/blob/v0.6.4/docs/PRIVACY.md#what-it-keeps-between-runs) depends on the browser and file location. The [hosted app](https://skulitom.github.io/Nestbolt/) is updated separately.

### What changed

- **Panels near a sheet edge.** On a single size of clear rectangular stock, the search can try the original bounding boxes when a rounding guard would exclude a part. It needs all copies requested and at least one permitted multiple of 90° for each part. The complete layout still has to pass the independent geometry check. A failed fit now shows the part dimensions and the available space after the edge allowances.
- **Selecting and moving parts.** A small mouse slip while clicking selects the part without moving it. Drag at least four screen pixels to move it. Wheel zoom and panning take focus out of number fields so the next arrow key cannot accidentally resize a sheet and clear the layout.
- **[Repeatable searches on slower computers](https://github.com/skulitom/Nestbolt/blob/v0.6.4/docs/ORDERS.md#repeating-a-search-on-a-slow-computer).** Under **Advanced → Repeatable**, raise **Wait up to** and leave **Time**, **Seed** and **Workers** unchanged. The app warns if any worker ran out of time. Save a **Project ZIP** to keep the layout and any manual edits. JavaScript callers can pass `timeLimitSeconds` to `nest` and `nestJob`.

### Check a close fit

The [example job](https://github.com/skulitom/Nestbolt/blob/v0.6.4/examples/edge-fit-job.json) has a 1479.95 × 1720 mm panel and a 100 × 120 mm foot. A 1500 mm sheet with 10 mm margins and 0.005 mm extra at each side leaves 1479.990 mm. Both pieces fit on one sheet with at least 4.01 mm between them. A panel 0.001 mm wider than that limit is rejected.

From the [extracted source archive](https://github.com/skulitom/Nestbolt/releases/download/v0.6.4/nestbolt-v0.6.4-source.tar.gz), with the v0.6.4 CLI on your path, run

```sh
nestbolt sheets --job examples/edge-fit-job.json --output layout.json --seconds 1
nestbolt validate --job examples/edge-fit-job.json --layout layout.json
```

Rust integrators can call [`sheets::optimize` directly](https://github.com/skulitom/Nestbolt/blob/v0.6.4/docs/EMBEDDING.md#when-a-part-almost-spans-the-sheet). A separate `ensure_parts_fit` check uses conservative collision outlines and can reject the job too early.

Before cutting, check the stock, dimensions, kerf, holes and layers in your CAM software. Review [shared cuts](https://github.com/skulitom/Nestbolt/blob/v0.6.4/docs/COMMON_LINES.md) for duplicate passes. [LEADIN paths](https://github.com/skulitom/Nestbolt/blob/v0.6.4/docs/LEAD_INS.md) are review guides. [LightBurn project nesting](https://github.com/skulitom/Nestbolt/blob/v0.6.4/docs/LBRN2.md) remains a preview.

### Other downloads and verification

The native archives include `nestbolt` and `nestbolt-mcp` for Windows x64, Linux x64 (glibc 2.28+) and macOS Apple silicon. For Claude Desktop on Windows use `nestbolt-windows-x64.mcpb`. The [small source archive](https://github.com/skulitom/Nestbolt/releases/download/v0.6.4/nestbolt-v0.6.4-source.tar.gz) includes the Rust workspace, lockfile and test inputs. [Install the WebAssembly package](https://github.com/skulitom/Nestbolt/blob/v0.6.4/npm/README.md) with `npm install https://github.com/skulitom/Nestbolt/releases/download/v0.6.4/nestbolt-wasm-0.6.4.tgz`.

Check each download against its `.sha256` file or [SHA256SUMS](https://github.com/skulitom/Nestbolt/releases/download/v0.6.4/SHA256SUMS). To verify the HTML file and its provenance with the checksum file beside it, run

```sh
sha256sum --check nestbolt-app.html.sha256
gh attestation verify nestbolt-app.html --repo skulitom/Nestbolt --signer-workflow skulitom/Nestbolt/.github/workflows/release.yml
```

[MCP Registry publication](https://github.com/skulitom/Nestbolt/blob/v0.6.4/mcpb/PUBLISHING.md) is a separate step.
