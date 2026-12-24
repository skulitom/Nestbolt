//! `nestbolt app`: the browser app from inside this program, opened in the browser of
//! whoever uses this computer.
use std::{
    io::{self, IsTerminal, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    process::ExitCode,
    thread,
    time::Duration,
};

use anyhow::{Context, Result, bail};
use clap::Args;

use crate::{
    browser,
    hello::{WEBSITE, program},
    quick::{print, say},
    server::{self, App},
};

/// NEST on the keys of a telephone, with a 1 before it. It stays the same for good: a
/// browser keeps saved projects for each address, and the port is a part of that.
const PORT: u16 = 16378;

const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Args)]
pub struct Options {
    /// The port of the app's address, or 0 for any that is free. Your browser keeps saved
    /// projects for each address, so another port shows other ones.
    #[arg(long, default_value_t = PORT)]
    port: u16,
    /// Only print the address, for you or a script to open.
    #[arg(long)]
    no_browser: bool,
}

/// The app inside this program; nothing when it was built without one.
pub fn inside() -> Result<Option<&'static App>> {
    #[cfg(debug_assertions)]
    if let Some(folder) = std::env::var_os("NESTBOLT_APP").filter(|folder| !folder.is_empty()) {
        return from_folder(folder.as_ref()).map(Some);
    }
    static APP: App = include!(concat!(env!("OUT_DIR"), "/app.rs"));
    Ok(Some(&APP).filter(|app| !app.files.is_empty()))
}

/// For tests and for work on the app: a debug build also takes it from a folder.
#[cfg(debug_assertions)]
fn from_folder(folder: &std::path::Path) -> Result<&'static App> {
    let (files, elsewhere) = crate::pack::read(folder)
        .with_context(|| format!("cannot read the app in {}", folder.display()))?;
    let files = files.into_iter().map(|file| server::File {
        path: file.path.leak(),
        kind: file.kind,
        gzip: file.gzip.leak(),
    });
    let elsewhere = elsewhere.into_iter().map(|page| &*page.leak());
    Ok(Box::leak(Box::new(App {
        files: files.collect::<Vec<_>>().leak(),
        elsewhere: elsewhere.collect::<Vec<_>>().leak(),
    })))
}

/// For whoever has no command line: open the app, and let the window stay when that fails.
pub fn clicked() -> ExitCode {
    let code = crate::start(&["nestbolt".into(), "app".into()]);
    if code != ExitCode::SUCCESS {
        crate::hello::wait("close this window");
    }
    code
}

pub fn run(options: &Options) -> Result<ExitCode> {
    let Some(app) = inside()? else {
        bail!(
            "This nestbolt was built without the app. The app is on the web, and in the\n\
             programs to download:\n\n    {WEBSITE}\n    \
             https://github.com/skulitom/Nestbolt/releases/latest"
        );
    };
    let listener = loop {
        match find(options.port).context("cannot open an address on this computer")? {
            Found::Free(listener) => break listener,
            Found::Nestbolt { address, version } if version == VERSION => {
                tell(&address, "Nestbolt is open already. Its address is", "")?;
                if !options.no_browser {
                    open(&address);
                }
                return Ok(ExitCode::SUCCESS);
            }
            Found::Nestbolt { address, version } => {
                let other = format!("Nestbolt {version} is still open, at {address}");
                if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
                    bail!("{other}: close it first to use this one, {VERSION}");
                }
                println!(
                    "{other}\nClose its window. Then press Enter here to open Nestbolt {VERSION}."
                );
                if io::stdin().read_line(&mut String::new())? == 0 {
                    return Ok(ExitCode::FAILURE);
                }
            }
        }
    };
    let port = listener.local_addr()?.port();
    let address = address(port);
    let before = match options.no_browser {
        true => format!("Nestbolt {VERSION} is ready. Open this address in a browser:"),
        false => format!("Nestbolt {VERSION} opens in your browser. Its address is"),
    };
    let taken = match options.port {
        0 => String::new(),
        usual if usual == port => String::new(),
        usual => format!(
            "The usual address of the app, {}, is not free now.\n\
             Your browser keeps saved projects for each address, so those from there do not\n\
             show here. To see them, close the program that has it, or restart the computer,\n\
             and open Nestbolt again.\n\n",
            self::address(usual)
        ),
    };
    let after = format!(
        "It runs on this computer alone: it needs no internet, and your drawings stay here.\n\
         Keep this window open while you use the app. Closing it, or Ctrl+C, stops the app.\n\n\
         {taken}For the command line, open a terminal in this folder and type {} --help",
        program()
    );
    tell(&address, &before, &after)?;
    if !options.no_browser {
        thread::spawn(move || open(&address));
    }
    server::serve(&listener, app)
}

/// Words with the address for a person. A script has it alone on standard output.
fn tell(address: &str, before: &str, after: &str) -> Result<()> {
    let words = format!("{before}\n\n    {address}\n\n{after}");
    if io::stdout().is_terminal() {
        return print(&(words.trim_end().to_owned() + "\n"));
    }
    print(&format!("{address}\n"))?;
    say(words.trim_end());
    Ok(())
}

fn open(address: &str) {
    if !browser::open(address) {
        say("\nNo browser opened by itself. Type the address above into yours.");
    }
}

fn address(port: u16) -> String {
    format!("http://127.0.0.1:{port}/")
}

enum Found {
    Free(TcpListener),
    Nestbolt { address: String, version: String },
}

/// The address with this port, or a Nestbolt that has it already. When another program
/// has it, the next one that is free: the same every day, too.
fn find(port: u16) -> io::Result<Found> {
    for port in port..=port.saturating_add(9) {
        if let Ok(listener) = TcpListener::bind((Ipv4Addr::LOCALHOST, port)) {
            return Ok(Found::Free(listener));
        }
        if let Ok(version) = running(port) {
            let address = address(port);
            return Ok(Found::Nestbolt { address, version });
        }
    }
    TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map(Found::Free)
}

/// The version of the Nestbolt that answers at `port`.
fn running(port: u16) -> io::Result<String> {
    let patience = Duration::from_secs(5);
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut stream = TcpStream::connect_timeout(&address, patience)?;
    // At once: whoever is there may answer the first piece and close.
    stream.write_all(format!("HEAD / HTTP/1.1\r\nHost: {address}\r\n\r\n").as_bytes())?;
    let lines = server::head(&stream, patience)?.unwrap_or_default();
    let names = lines
        .iter()
        .filter_map(|line| line.strip_prefix("Server: "));
    let version = names.filter_map(|name| name.trim().strip_prefix(server::NAME));
    version
        .map(str::to_owned)
        .next()
        .ok_or(io::ErrorKind::NotFound.into())
}
