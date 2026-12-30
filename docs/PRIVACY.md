# Privacy

Last updated 31 December 2026. This page covers Nestbolt v0.3.0 through v0.7.0 and `main`. Its GitHub history records earlier versions.

Nestbolt is local software: a command-line tool (`nestbolt`), an MCP server for AI agents (`nestbolt-mcp`) and a browser app. It has no accounts and no update check, and its maintainers never receive your drawings. The command-line tool, the MCP server, the one-file app and the Windows program have no telemetry or analytics and send nothing to Nestbolt's maintainers. The hosted browser app counts visits and four steps and reports errors without their messages, anonymously and without cookies ([what it sends](#what-is-sent-over-the-network-or-shared)). This page covers the files it reads and writes, what it keeps between runs, how to delete that, and what it sends over the network or shares.

## Files it reads and processes

**`nestbolt`, the command-line tool**, reads only the files you name on its command line: drawings (SVG, DXF or a LightBurn project) and JSON files such as part libraries, requests, jobs and layouts, or a run folder, whose library, request and layout it reads. It writes new files to the file you give with `--output` or the folder you give with `--out-dir`. From v0.5.0, without `--out-dir`, `nest` makes a new folder named after the drawing, such as `parts-nested`, in the current folder, and `offcut` writes to `offcuts` inside the run folder. It never overwrites an existing file. `quote`, `validate`, `validate-sparrow` and `inspect` print their results and write no file.

**`nestbolt-mcp`, the MCP server**, talks only to the program that started it, over standard input and output, and opens no network port. It accepts only paths inside one workspace folder: the folder it was started in, or the folder in the `NESTBOLT_WORKSPACE` environment variable. The Windows bundle for Claude Desktop (`nestbolt-windows-x64.mcpb`) sets that variable to the folder you choose when you install it, by default your home folder. The server refuses paths outside the workspace or containing `..`. It checks the folder a path is in, not the file itself, so a symbolic link placed in the workspace is followed to its target when read, and so is a link placed where its default `nestbolt\` folder goes, when it writes there; the check is not an operating-system sandbox. It writes new files only, never over an existing one. By default it puts part libraries in `nestbolt\` and each nest in its own `nestbolt\runs\` folder named after the time and the seed; a library or a nest can instead go to another new file or folder inside the workspace, and exports and offcuts always go to a new or empty folder there, named by you or your AI agent.

**The browser app** at <https://skulitom.github.io/Nestbolt/> opens the drawings, sheet outlines and project ZIPs you pick or drop on the page. It reads and nests them inside the page, in Web Workers that run Nestbolt's WebAssembly engine, and does not upload them. Your browser saves the files you download.

**Orders in v0.6.1 and later** are matched on your computer.
The preview reads the CSV, TSV or the cells you paste. After **Apply order**, saved
projects retain the board, filename, part ID, drawing fingerprint and quantity
for each match. Saved projects omit unused spreadsheet columns and the
original spreadsheet. The order reports and cutting lists can
reveal design names and quantities to anyone you share a ZIP or printout with.
Printed sheet maps also reveal the positions and shapes of parts. The
on-screen sorting ticks clear when the list closes.
From v0.6.3, saved projects keep the names of unopened files awaiting a
decision, without the failed files' contents or error messages.
When a drawing needs review, even a manual job's cutting ZIP can
name drawings, layers, blocks and positions in `CHECK-BEFORE-CUTTING.txt`.
The printed list and CSVs can also include these details. Check them before
sharing a job.

**Check sheet files** (from v0.6.3) regenerates the open job's cutting files
in a local worker. It reads the selected ZIP or checks the names of files
in the chosen folder. For a folder it reads contents only for DXFs directly
in that folder with an expected filename and size. Closing the dialog
clears the comparison. The check saves no file, folder path or result.

With **Open DXF folder** (from v0.6.1), the browser gives the page access to the files in the selected folder and its subfolders. Choose the job folder itself. Nestbolt checks the relative names locally and only reads the selected drawings and order file. It skips subfolders and saves no folder path.

**The browser app as one file**, `nestbolt-app.html` (from v0.6.0), is the same app in an HTML file that you keep on your own disk and open in your browser. It works with no network, and reads and saves files in the same way.

**`nestbolt-app.exe`, the Windows program** (from v0.6.0), shows that same file, which it holds inside, in a window of its own. The files you download go to your Downloads folder under a name that is free there, and it opens no network port. Where Microsoft WebView2, which draws the window, is missing, too old or does not start, the program writes the file to `%LOCALAPPDATA%\Nestbolt\nestbolt-app.html` and opens it in your default browser.

## What it keeps between runs

`nestbolt` and `nestbolt-mcp` keep no settings, cache, log or temporary files. What they leave on your disk is the output files and folders described above, and they never delete or rename a file.

The browser app keeps four things in your browser's storage for `skulitom.github.io`, and only on your device:

- **Projects you save**, in the IndexedDB database `nestbolt`, only when you press **Save**. A project holds its name, the parts you imported (with their file names, any SVG artwork they keep, and the original project of a LightBurn import), the sheets and settings, the nest result, locked placements and the time you saved it.
- **Your sheet presets**, in localStorage under `nestbolt.customSheetPresets.v1`: a label, width, height and margin for each, saved when you save a sheet as a preset.
- **Your shop pricing**, in localStorage under `nestbolt.shopPricing.v1`: sheet cost, offcut credit, cutting speed, pierce time, machine rate, setup cost and currency, saved when you edit a pricing field.
- **Your choice of millimetres or inches**, in localStorage under `nestbolt.units.v1`.

If you turn visit counts and error reports off on <https://skulitom.github.io/stats.html>, that page keeps your choice in localStorage under `stats`, for every project on `skulitom.github.io`.

The one-file app keeps the same four things in the browser you open it with, but not under `skulitom.github.io`, so it does not see what you saved in the hosted app. Where it finds them again depends on the browser:

- **Firefox** ties them to the file's name and folder. If you move or rename the file, or open a copy, it starts empty.
- **Chrome and Edge** keep one store for all HTML files opened from disk. A moved or newer copy finds your projects, and any other HTML file you open from disk in that browser could read them.

So download a **Project ZIP** of each project you want to keep before you move, rename or replace the file; **Open ZIP** brings it back in any browser.

The Windows program keeps the same four things, and WebView2's own files, in `%LOCALAPPDATA%\Nestbolt\WebView2`, for your Windows account. They stay when you move or replace the program, and no browser sees them.

## Retention and deletion

Nestbolt sets no expiry and never deletes anything by itself. What it stores stays until you delete it or, in the browser app, until your browser clears the site's storage, for example when a private window closes.

Delete the command-line tool's output files and folders as you would any other file. For the MCP server, delete the `nestbolt` folder in its workspace and any other output file or folder you or your agent named there. To remove the programs, run `winget uninstall skulitom.Nestbolt` if you installed them with winget, delete `nestbolt` and `nestbolt-mcp` from `~/.local/bin` if you used the install script, or delete the folder you unzipped the release into; if you installed the Claude Desktop bundle, remove the Nestbolt extension in Claude Desktop.

In the browser app, **Delete** removes the saved project whose name is in the project name box. The app has no control that removes a saved sheet preset, the pricing or the choice of units. To remove those and every saved project at once, clear the site data for `skulitom.github.io` in your browser's settings; that also clears what other pages on `skulitom.github.io` stored, including the choice to turn visit counts and error reports off. In the one-file app **Delete** does the same; the rest goes when you clear the browser's stored site data as a whole. Deleting the file does not delete what the browser stored. For the Windows program, delete it and the folder `%LOCALAPPDATA%\Nestbolt`.

## What is sent over the network or shared

`nestbolt` and `nestbolt-mcp` contain no telemetry, analytics, crash reporting or update check, and no third-party networking library. They send nothing to Nestbolt's maintainers. Nothing else leaves your device except as described on this page.

`nestbolt-mcp` returns its tool results only to the AI app that started it. They include part sizes, import warnings, layout metrics, validation reports and file paths; its instructions and error messages also name the workspace folder's full path, which can include your Windows user name. An error about a missing file also names up to 20 drawings in that folder, and `show_layout` returns a picture of the layout. That app may send all of this to its model provider under the provider's terms; Nestbolt cannot see or control what the app does with it.

The one network feature is `nestbolt lightburn-send`. It sends a `.lbrn2`, `.lbrn`, `.svg` or `.dxf` file you name, with its file name, to the REST API of LightBurn 2.2 or later, which adds it to the project open in LightBurn or, with `--mode open`, opens it in that project's place. With `--status` it only asks LightBurn for its status. By default it connects to `127.0.0.1` port 19520, your own machine, and refuses any address that is not on your machine. It connects to another computer only when you give one with `--host` and also pass `--allow-lan`, and then to any computer you name, on your network or beyond. The connection is plain HTTP, not encrypted, so the file and the LightBurn API token travel unencrypted to that computer. The token comes from the `LIGHTBURN_API_TOKEN` environment variable, and Nestbolt does not store it. The command prints LightBurn's reply and writes no file. Only the command-line tool has this feature; the MCP server, the browser app and the bundle have none.

The install scripts (`scripts/install.sh` and `scripts/install.ps1`) download the release archive and its checksums from GitHub when you run them, and send nothing else.

Opening an SVG never fetches anything: links, scripts and external images in it are dropped, and only images embedded in the file are kept.

The browser app is a static site on GitHub Pages. It loads only files from `skulitom.github.io`: its own, the bundled examples and the script that counts visits and reports errors. It loads no script or font from anyone else.

That script ([`stats.js`](https://github.com/skulitom/skulitom.github.io/blob/main/stats.js), since 29 December 2026) tells the maintainer how many people use the hosted app, and when it breaks. It sends to [PostHog](https://posthog.com/privacy), which stores what it gets in the EU:

- that the app was opened, and for how long;
- that a drawing was opened, an example was opened, a nest finished or a file was downloaded, and when. It never sends a drawing, a file name, a size, a quantity, a price or a layout;
- when the app breaks, the kind of error, where in the app's own code it happened, and the app's version. It never sends the error's message, because that can quote a file name;
- when a drawing cannot be opened, its file type, such as DXF or SVG;
- the page's address without anything after `?` or `#`, the site you came from (from another page on `skulitom.github.io`, which page), and a campaign label if the link had one;
- your browser and system, whether you use a phone, tablet or computer, and your language and time zone.

It uses no cookies. To count each visitor once, PostHog turns your IP address and browser details into a code that changes every day; the IP address is not kept with them. Nothing is sent if your browser asks sites not to track you, or after you turn the counts and error reports off at <https://skulitom.github.io/stats.html>.

The browser app's links to other sites, such as GitHub, are followed only if you click them. Like every GitHub Pages site, GitHub logs the IP address of each visit for security, under the [GitHub Privacy Statement](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement).

The one-file app loads and sends nothing: everything it needs is in the file, and the file's own [content security policy](../web/offline/index.html) tells the browser to refuse every network request the page makes. Its links open in a new tab, only if you click them.

In the Windows program the same policy holds, and links open in your default browser. WebView2, a part of Windows made by Microsoft, sends data to Microsoft on its own account, as [Microsoft describes](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/data-privacy): required data on performance and reliability, crash reports, and optional data if **Diagnostic data** is on in Windows' settings. It also asks Microsoft's servers for its own settings. Nestbolt adds nothing to this and cannot see it. SmartScreen, which would send Microsoft more, is off in this window, because it shows only the page inside the program. If you want none of this, open `nestbolt-app.html` in a browser you trust.

## Contact

For questions about this page, open an issue at <https://github.com/skulitom/Nestbolt/issues>.
