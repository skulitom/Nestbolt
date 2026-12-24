//! Ctrl+C during a search: the first press ends it and keeps its best layout, a
//! second one ends the program. SIGTERM, as a server sends it, counts as a press.
use std::{io, sync::mpsc, thread};

use nestbolt_core::{control::Stop, project::discard_drafts};

/// A shell's own exit code for a program that Ctrl+C ended.
pub const QUIT: u8 = 130;

/// From now on the first press raises `stop` instead of ending the program.
pub fn watch(stop: &Stop) -> io::Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let (stop, (tx, watching)) = (stop.clone(), mpsc::channel());
    thread::Builder::new()
        .name("ctrl-c".into())
        .spawn(move || {
            runtime.block_on(async {
                let mut presses = match Presses::watch() {
                    Ok(presses) => presses,
                    Err(error) => return tx.send(Err(error)),
                };
                tx.send(Ok(()))?;
                presses.next().await;
                stop.stop();
                crate::quick::note(&serde_json::json!({"stage": "stopping"}), || {
                    "Stopping. Press Ctrl+C again to quit without saving anything.".into()
                });
                presses.next().await;
                discard_drafts();
                std::process::exit(QUIT.into());
            })
        })?;
    // Not before the system knows: a press before the search counts too.
    watching.recv().unwrap_or(Ok(()))
}

#[cfg(unix)]
struct Presses(tokio::signal::unix::Signal, tokio::signal::unix::Signal);

#[cfg(unix)]
impl Presses {
    fn watch() -> io::Result<Self> {
        use tokio::signal::unix::{SignalKind, signal};
        Ok(Self(
            signal(SignalKind::interrupt())?,
            signal(SignalKind::terminate())?,
        ))
    }

    async fn next(&mut self) {
        tokio::select! {
            _ = self.0.recv() => {}
            _ = self.1.recv() => {}
        }
    }
}

#[cfg(windows)]
struct Presses(tokio::signal::windows::CtrlC);

#[cfg(windows)]
impl Presses {
    fn watch() -> io::Result<Self> {
        tokio::signal::windows::ctrl_c().map(Self)
    }

    async fn next(&mut self) {
        self.0.recv().await;
    }
}
