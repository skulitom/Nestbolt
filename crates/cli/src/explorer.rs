//! A double-click on nestbolt.exe, or a drawing dropped on it: the console window
//! would close with the program, before anyone could read what it said.

use std::{io::IsTerminal, path::PathBuf, process::Command};

const APP: &str = "https://skulitom.github.io/Nestbolt/";

/// Whether Windows Explorer started this program in a window of its own.
pub fn started_it() -> bool {
    mousetrap::started_by_explorer()
        && std::io::stdin().is_terminal()
        && std::io::stdout().is_terminal()
}

/// Say what this program is, and keep its window open until Enter or the close button.
pub fn explain() {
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
