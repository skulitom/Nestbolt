//! The web server of `nestbolt app`. It answers this computer alone, with the files inside
//! this program: it reads no folder, takes nothing in, and keeps no record.
use std::{
    borrow::Cow,
    io::{self, BufRead, BufReader, ErrorKind, Read, Write},
    net::{Shutdown, TcpListener, TcpStream},
    thread,
    time::{Duration, Instant},
};

use crate::hello::WEBSITE;

/// The app that this program carries.
pub struct App {
    pub files: &'static [File],
    /// Pages that are only on the website, such as `results/`.
    pub elsewhere: &'static [&'static str],
}

/// See `pack::File`.
pub struct File {
    pub path: &'static str,
    pub kind: &'static str,
    pub gzip: &'static [u8],
}

/// What this server is called in its answers, before its version.
pub const NAME: &str = "nestbolt/";

/// How long a request may take, and every part of an answer. Browsers also open
/// connections that they never use.
const PATIENCE: Duration = Duration::from_secs(30);

/// Cookies come with a request, from every program that has a page on this computer.
const LONGEST: u64 = 1 << 16;

/// Answer until the program ends.
pub fn serve(listener: &TcpListener, app: &'static App) -> ! {
    loop {
        // Each has a thread of its own, so that a slow one blocks nobody.
        let started = listener.accept().and_then(|(stream, _)| {
            thread::Builder::new().spawn(move || {
                // Whoever asked can be gone.
                let _ = answer(&stream, app);
            })
        });
        if started.is_err() {
            // Too many at the same time: not again before some of them have ended.
            thread::sleep(Duration::from_millis(50));
        }
    }
}

/// Read from the other end of a connection, but not after `until`.
struct Patient<'a> {
    stream: &'a TcpStream,
    until: Instant,
}

impl Read for Patient<'_> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let left = self.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(ErrorKind::TimedOut.into());
        }
        self.stream.set_read_timeout(Some(left))?;
        self.stream.read(bytes)
    }
}

/// The lines of a request or an answer before its empty one. `None` if they are too long.
pub fn head(stream: &TcpStream, patience: Duration) -> io::Result<Option<Vec<String>>> {
    let until = Instant::now() + patience;
    let mut input = BufReader::new(Patient { stream, until }.take(LONGEST));
    let mut lines = vec![];
    loop {
        let mut line = vec![];
        input.read_until(b'\n', &mut line)?;
        if line.pop() != Some(b'\n') {
            return match input.get_ref().limit() {
                0 => Ok(None),
                _ => Err(ErrorKind::UnexpectedEof.into()),
            };
        }
        // Not every byte in it has to be text.
        let line = String::from_utf8_lossy(&line);
        match line.strip_suffix('\r').unwrap_or(&line) {
            "" => return Ok(Some(lines)),
            line => lines.push(line.to_owned()),
        }
    }
}

fn answer(mut stream: &TcpStream, app: &App) -> io::Result<()> {
    let request = head(stream, PATIENCE)?;
    let answer = match &request {
        Some(request) => Answer::to(request, app),
        None => Answer::refuse("431 Request Header Fields Too Large"),
    };
    // No other page may use what is here, or show it inside itself.
    let mut bytes = format!(
        "HTTP/1.1 {}\r\nServer: {NAME}{}\r\nContent-Type: {}\r\nContent-Length: {}\r\n{}\
         X-Content-Type-Options: nosniff\r\nCross-Origin-Resource-Policy: same-origin\r\n\
         Content-Security-Policy: frame-ancestors 'self'\r\nConnection: close\r\n\r\n",
        answer.status,
        env!("CARGO_PKG_VERSION"),
        answer.kind,
        answer.content.len(),
        answer.more,
    )
    .into_bytes();
    let first = request.iter().flatten().next();
    if !first.is_some_and(|line| line.starts_with("HEAD ")) {
        bytes.extend(&*answer.content);
    }
    stream.set_write_timeout(Some(PATIENCE))?;
    stream.write_all(&bytes)?;
    stream.shutdown(Shutdown::Write)?;
    // Until the other end has it all and closes: words that nobody read, such as a file
    // sent here, would cut the answer off.
    let until = Instant::now() + PATIENCE;
    io::copy(&mut Patient { stream, until }, &mut io::sink())?;
    Ok(())
}

struct Answer {
    status: &'static str,
    kind: &'static str,
    /// Whole header lines.
    more: String,
    content: Cow<'static, [u8]>,
}

impl Answer {
    /// To the lines of a request.
    fn to(request: &[String], app: &App) -> Self {
        let words: Vec<_> = request.first().map_or(vec![], |l| l.split(' ').collect());
        let [method, target, "HTTP/1.1" | "HTTP/1.0"] = words[..] else {
            return Self::refuse("400 Bad Request");
        };
        let header = |name: &'static str| {
            let lines = request[1..].iter().filter_map(|line| line.split_once(':'));
            lines
                .filter(move |line| line.0.eq_ignore_ascii_case(name))
                .map(|line| line.1.trim())
        };
        let mut hosts = header("host");
        let (Some(host), None) = (hosts.next(), hosts.next()) else {
            return Self::refuse("400 Bad Request");
        };
        if !target.starts_with('/') || !target.bytes().all(|b| b.is_ascii_graphic()) {
            return Self::refuse("400 Bad Request");
        }
        // A website can let a name of its own lead to this computer, and to the browser this
        // server would then be a part of that website.
        let (name, port) = host.split_once(':').unwrap_or((host, "80"));
        let port = port.parse::<u16>();
        match (name.to_ascii_lowercase().as_str(), port) {
            ("127.0.0.1", Ok(_)) => match method {
                "GET" | "HEAD" => {
                    let path = target[1..].split(['?', '#']).next().unwrap_or_default();
                    Self::file(path, app, header("accept-encoding").any(takes_gzip))
                }
                _ => Self {
                    more: "Allow: GET, HEAD\r\n".into(),
                    ..Self::refuse("405 Method Not Allowed")
                },
            },
            // The browser keeps projects for each name, so there is only one that shows any.
            ("localhost", Ok(port)) => Self::go(&format!("http://127.0.0.1:{port}{target}")),
            _ => Self::refuse("403 Forbidden"),
        }
    }

    fn file(path: &str, app: &App, gzip: bool) -> Self {
        let path = if path.is_empty() { "index.html" } else { path };
        if app.elsewhere.contains(&path) {
            return Self::go(&format!("{WEBSITE}{path}"));
        }
        // By its whole name, so there is no way out of the list and no way to see it.
        let Some(file) = app.files.iter().find(|file| file.path == path) else {
            return Self {
                content: "This is not a part of the Nestbolt app.\n"
                    .as_bytes()
                    .into(),
                ..Self::refuse("404 Not Found")
            };
        };
        // Names in this folder have a hash of the file in them.
        let keep = match path.starts_with("assets/") {
            true => "public, max-age=31536000, immutable",
            false => "no-cache",
        };
        let mut more = format!("Cache-Control: {keep}\r\nVary: Accept-Encoding\r\n");
        let content = if gzip {
            more += "Content-Encoding: gzip\r\n";
            file.gzip.into()
        } else {
            unpack(file.gzip).into()
        };
        Self {
            status: "200 OK",
            kind: file.kind,
            more,
            content,
        }
    }

    /// Lead to another address.
    fn go(address: &str) -> Self {
        Self {
            more: format!("Location: {address}\r\n"),
            ..Self::refuse("302 Found")
        }
    }

    /// With the status as its only content.
    fn refuse(status: &'static str) -> Self {
        Self {
            status,
            kind: "text/plain; charset=utf-8",
            more: String::new(),
            content: status.as_bytes().into(),
        }
    }
}

/// Whether a value of `Accept-Encoding` has gzip in it.
fn takes_gzip(value: &str) -> bool {
    value.split(',').any(|coding| {
        let (name, weight) = coding.split_once(';').unwrap_or((coding, "q=1"));
        let weight = weight.trim().strip_prefix("q=").unwrap_or("1");
        name.trim() == "gzip" && weight.parse().is_ok_and(|weight: f32| weight > 0.0)
    })
}

/// What `pack::gzip` compressed.
fn unpack(gzip: &[u8]) -> Vec<u8> {
    miniz_oxide::inflate::decompress_to_vec(&gzip[10..gzip.len() - 8]).unwrap_or_default()
}
