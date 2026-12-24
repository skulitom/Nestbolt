//! Opens an address in the browser of whoever uses this computer.
use std::{
    process::{Command, Stdio},
    thread,
    time::Duration,
};

/// Whether something took the address.
pub fn open(address: &str) -> bool {
    let mut opener = opener();
    opener
        .arg(address)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let Ok(mut opener) = opener.spawn() else {
        return false;
    };
    // Some stay as long as the browser they started.
    for _ in 0..50 {
        match opener.try_wait() {
            Ok(None) => thread::sleep(Duration::from_millis(100)),
            ended => return ended.is_ok_and(|status| status.is_some_and(|s| s.success())),
        }
    }
    true
}

/// By its full path: a program of the same name in a downloads folder must not run instead.
#[cfg(windows)]
fn opener() -> Command {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let windows = std::path::PathBuf::from(windows);
    let mut opener = Command::new(windows.join(r"System32\rundll32.exe"));
    opener.arg("url.dll,FileProtocolHandler");
    opener
}

#[cfg(target_os = "macos")]
fn opener() -> Command {
    Command::new("/usr/bin/open")
}

/// In a group of its own: Ctrl+C here must not close a browser that it started.
#[cfg(all(unix, not(target_os = "macos")))]
fn opener() -> Command {
    use std::os::unix::process::CommandExt;
    let mut opener = Command::new("xdg-open");
    opener.process_group(0);
    opener
}
