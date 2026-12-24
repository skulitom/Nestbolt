//! A double-click on nestbolt.exe, or a drawing dropped on it: the console window
//! would close with the program, before anyone could read what it said.

use std::{ffi::OsString, io::IsTerminal, process::ExitCode};

use clap::Parser;

use crate::{
    app, browser,
    hello::{WEBSITE, files, wait},
};

/// Whether Windows Explorer started this program in a window of its own.
pub fn started_it() -> bool {
    mousetrap::started_by_explorer()
        && std::io::stdin().is_terminal()
        && std::io::stdout().is_terminal()
}

/// Open the app, or nest what was dropped on the icon, and keep the window open. A shortcut
/// with a whole command in it runs as it does in a terminal.
pub fn main(args: &[OsString]) -> ExitCode {
    if !files(args).is_empty() {
        let code = crate::start(args);
        wait("close this window");
        return code;
    }
    if crate::Cli::try_parse_from(args).is_ok() {
        return crate::start(args);
    }
    if app::inside().is_ok_and(|app| app.is_some()) {
        return app::clicked();
    }
    explain();
    ExitCode::SUCCESS
}

/// Say what this program is, until Enter or the close button.
fn explain() {
    println!(
        "Nestbolt arranges parts on sheets for laser, CNC and other cutting.\n\n\
         This file is its command-line tool: you type commands in a terminal, so there is\n\
         nothing to click here. The Nestbolt app with buttons runs in your browser, with\n\
         nothing to install, and your files stay on this computer:\n\n    {WEBSITE}\n\n\
         To use this tool instead, open PowerShell in this folder and type, for example:\n\n    \
         .\\nestbolt.exe nest drawing.dxf --sheet 600x400\n    .\\nestbolt.exe --help"
    );
    if wait("open the app in your browser, or close this window") && !browser::open(WEBSITE) {
        println!("Could not open the browser. The address is {WEBSITE}");
        wait("close");
    }
}
