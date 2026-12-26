//! Nestbolt in a window of its own, for Windows: the browser app's one HTML file, shown by WebView2, the part of Edge
//! that Windows lets programs use. The file is inside the program, so it needs no network and opens no port.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod app;

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    app::main()
}

#[cfg(not(windows))]
fn main() {
    eprintln!("nestbolt-app is for Windows. Elsewhere, open nestbolt-app.html in a browser.");
}
