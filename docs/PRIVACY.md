# Privacy

Last updated 24 December 2026; changes to this page are in its history on GitHub. It applies to Nestbolt v0.3.0, v0.4.0 and v0.5.0 and to `main`.

Nestbolt is local software: a command-line tool (`nestbolt`), an MCP server for AI agents (`nestbolt-mcp`) and a browser app. It has no accounts, telemetry, analytics or update check, and it sends nothing to its maintainers. This page covers the files it reads and writes, what it keeps between runs, how to delete that, and what it sends over the network or shares.

## Files it reads and processes

**`nestbolt`, the command-line tool**, reads only the files you name on its command line: drawings (SVG, DXF or a LightBurn project), parts lists (newer than v0.5.0) and JSON files such as part libraries, requests, jobs and layouts, or a run folder, whose library, request and layout it reads. It writes new files to the file you give with `--output` or the folder you give with `--out-dir`. From v0.5.0, without `--out-dir`, `nest` makes a new folder named after the drawing, such as `parts-nested`, in the current folder, and `offcut` writes to `offcuts` inside the run folder. It never overwrites an existing file. `quote`, `validate`, `validate-sparrow` and `inspect` print their results and write no file. `nestbolt app` (newer than v0.5.0) opens the browser app from inside the program, and reads and writes no files itself.

**`nestbolt-mcp`, the MCP server**, talks only to the program that started it, over standard input and output, and opens no network port. It accepts only paths inside one workspace folder: the folder it was started in, or the folder in the `NESTBOLT_WORKSPACE` environment variable. The Windows bundle for Claude Desktop (`nestbolt-windows-x64.mcpb`) sets that variable to the folder you choose when you install it, by default your home folder. The server refuses paths outside the workspace or containing `..`. It checks the folder a path is in, not the file itself, so a symbolic link placed in the workspace is followed to its target when read, and so is a link placed where its default `nestbolt\` folder goes, when it writes there; the check is not an operating-system sandbox. It writes new files only, never over an existing one. By default it puts part libraries in `nestbolt\` and each nest in its own `nestbolt\runs\` folder named after the time and the seed; a library or a nest can instead go to another new file or folder inside the workspace, and exports and offcuts always go to a new or empty folder there, named by you or your AI agent.

**The browser app**, at <https://skulitom.github.io/Nestbolt/> or from `nestbolt app` on your own computer, opens the drawings, parts lists, sheet outlines and project ZIPs you pick or drop on the page, and what you paste on it. It reads and nests them inside the page, in Web Workers that run Nestbolt's WebAssembly engine, and does not upload them. Your browser saves the files you download.

## What it keeps between runs

`nestbolt` and `nestbolt-mcp` keep no settings, cache, log or temporary files. What they leave on your disk is the output files and folders described above, and they never delete or rename a file.

The browser app keeps four things in your browser's storage, and only on your device. The browser stores them for the address of the app: `skulitom.github.io` for the one on the web, `127.0.0.1:16378` for the one inside `nestbolt`. Neither shows what the other keeps; a project ZIP takes a project from one to the other.

- **Projects you save**, in the IndexedDB database `nestbolt`, only when you press **Save**. A project holds its name, the parts you imported (with their file names, any SVG artwork they keep, and the original project of a LightBurn import), the text of the parts lists you used (newer than v0.5.0), the sheets and settings, the nest result, locked placements and the time you saved it.
- **Your sheet presets**, in localStorage under `nestbolt.customSheetPresets.v1`: a label, width, height and margin for each, saved when you save a sheet as a preset.
- **Your shop pricing**, in localStorage under `nestbolt.shopPricing.v1`: sheet cost, offcut credit, cutting speed, pierce time, machine rate, setup cost and currency, saved when you edit a pricing field.
- **Your choice of millimetres or inches**, in localStorage under `nestbolt.units.v1`.

## Retention and deletion

Nestbolt sets no expiry and never deletes anything by itself. What it stores stays until you delete it or, in the browser app, until your browser clears the site's storage, for example when a private window closes.

Delete the command-line tool's output files and folders as you would any other file. For the MCP server, delete the `nestbolt` folder in its workspace and any other output file or folder you or your agent named there. To remove the programs, run `winget uninstall skulitom.Nestbolt` if you installed them with winget, delete `nestbolt` and `nestbolt-mcp` from `~/.local/bin` if you used the install script, or delete the folder you unzipped the release into; if you installed the Claude Desktop bundle, remove the Nestbolt extension in Claude Desktop.

In the browser app, **Delete** removes the saved project whose name is in the project name box. The app has no control that removes a saved sheet preset, the pricing or the choice of units. To remove those and every saved project at once, clear the site data for `skulitom.github.io`, or for `127.0.0.1` if you use `nestbolt app`, in your browser's settings; that also clears what other pages at that address stored.

## What is sent over the network or shared

`nestbolt` and `nestbolt-mcp` contain no telemetry, analytics, crash reporting or update check, and no third-party networking library. Nothing is sent to Nestbolt's maintainers, and nothing else leaves your device except as described on this page.

`nestbolt-mcp` returns its tool results only to the AI app that started it. They include part sizes, import warnings, layout metrics, validation reports and file paths; its instructions and error messages also name the workspace folder's full path, which can include your Windows user name. An error about a missing file also names up to 20 drawings in that folder, and `show_layout` returns a picture of the layout. That app may send all of this to its model provider under the provider's terms; Nestbolt cannot see or control what the app does with it.

`nestbolt` has two network features. One is `nestbolt app` (newer than v0.5.0), which a double-click on `nestbolt.exe` starts too: a small web server that gives your own browser the app. It listens on `127.0.0.1`, port 16378, where only programs on your computer can reach it, and it stops when you close its window. If another program has that port, it takes the next free one and says so. It answers with the files inside the program and nothing else: the page, its scripts, the engine, the example drawings and the licence notices. It reads nothing from your disk, accepts no files or data, keeps no record of what was asked, and sends nothing to the internet. Your drawings stay inside the page. It refuses a request that names any other address than `127.0.0.1` (one for `localhost` is led there), so a website cannot reach it through a name of its own, and it lets no other page read its answers. Links from the app to comparisons and benchmark results lead to the website, and are followed only if you click them.

The other is `nestbolt lightburn-send`. It sends a `.lbrn2`, `.lbrn`, `.svg` or `.dxf` file you name, with its file name, to the REST API of LightBurn 2.2 or later, which adds it to the project open in LightBurn or, with `--mode open`, opens it in that project's place. With `--status` it only asks LightBurn for its status. By default it connects to `127.0.0.1` port 19520, your own machine, and refuses any address that is not on your machine. It connects to another computer only when you give one with `--host` and also pass `--allow-lan`, and then to any computer you name, on your network or beyond. The connection is plain HTTP, not encrypted, so the file and the LightBurn API token travel unencrypted to that computer. The token comes from the `LIGHTBURN_API_TOKEN` environment variable, and Nestbolt does not store it. The command prints LightBurn's reply and writes no file. Only the command-line tool has this feature; the MCP server, the browser app and the bundle have none.

The install scripts (`scripts/install.sh` and `scripts/install.ps1`) download the release archive and its checksums from GitHub when you run them, and send nothing else.

Opening an SVG never fetches anything: links, scripts and external images in it are dropped, and only images embedded in the file are kept.

On the web, the browser app is a static site on GitHub Pages. It loads only its own files and bundled examples from that site: no third-party script, font, analytics or tracking. Its links to other sites, such as GitHub, are followed only if you click them. Like every GitHub Pages site, GitHub logs the IP address of each visit for security, under the [GitHub Privacy Statement](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement).

## Contact

For questions about this page, open an issue at <https://github.com/skulitom/Nestbolt/issues>.
