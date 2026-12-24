//! A double-click on nestbolt.exe, or a drawing dropped on it: the console window
//! would close with the program, before anyone could read what it said.

use std::{
    ffi::OsString,
    io::IsTerminal,
    path::PathBuf,
    process::{Command, ExitCode},
};

use clap::Parser;

use crate::hello::{APP, files};

/// Whether Windows Explorer started this program in a window of its own.
pub fn started_it() -> bool {
    mousetrap::started_by_explorer()
        && std::io::stdin().is_terminal()
        && std::io::stdout().is_terminal()
}

/// Nest what was dropped on the icon, or say what this program is, and keep its window
/// open. A shortcut with a whole command in it runs as it does in a terminal.
pub fn main(args: &[OsString]) -> ExitCode {
    if !files(args).is_empty() {
        let code = crate::start(args);
        println!("\nPress Enter to close this window.");
        let _ = std::io::stdin().read_line(&mut String::new());
        return code;
    }
    if crate::Cli::try_parse_from(args).is_ok() {
        return crate::start(args);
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
         nothing to install, and your files stay on this computer:\n\n    {APP}\n\n\
         To use this tool instead, open PowerShell in this folder and type, for example:\n\n    \
         .\\nestbolt.exe nest drawing.dxf --sheet 600x400\n    .\\nestbolt.exe --help\n\n\
         Press Enter to open the app in your browser, or close this window."
    );
    // The end of input means the window is going away, not that Enter was pressed.
    if !matches!(std::io::stdin().read_line(&mut String::new()), Ok(1..)) {
        return;
    }
    // By its full path: a program of the same name in a downloads folder must not run instead.
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let opened = Command::new(PathBuf::from(windows).join(r"System32\rundll32.exe"))
        .args(["url.dll,FileProtocolHandler", APP])
        .status();
    if !opened.is_ok_and(|status| status.success()) {
        println!("Could not open the browser. The address is {APP}\nPress Enter to close.");
        let _ = std::io::stdin().read_line(&mut String::new());
    }
}
