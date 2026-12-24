//! `nestbolt app`: the browser app from inside the program, served to this computer
//! alone. These tests give the program a small stand-in for the app, since a build
//! without Node has none; only debug builds take one from a folder.
#![cfg(debug_assertions)]
use std::{
    collections::HashMap,
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::{Duration, Instant},
};

const WEBSITE: &str = "https://skulitom.github.io/Nestbolt/";
const PAGE: &str = "<!doctype html>\n<html lang=\"en\"><title>Stand-in</title>\n";
const SCRIPT: &str = "export const answer = 42;\n";
const WASM: &[u8] = b"\0asm\x01\0\0\0";
const BOX: &str = "<svg xmlns='http://www.w3.org/2000/svg'/>";

/// A folder like `web/dist`, with pages of the website beside the app.
fn built_app() -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "nestbolt-app-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    for (name, content) in [
        ("index.html", PAGE.as_bytes()),
        ("assets/main-1a2b3c4d.js", SCRIPT.as_bytes()),
        ("assets/main-5e6f7a8b.css", b"body { margin: 0 }"),
        ("assets/engine-9c0d1e2f.wasm", WASM),
        ("examples/examples.json", b"[{ \"file\": \"box.svg\" }]"),
        ("examples/box.svg", BOX.as_bytes()),
        ("examples/box.lbrn2", b"<LightBurnProject/>"),
        ("THIRD_PARTY_NOTICES.txt", b"Notices"),
        ("bench.html", b"For measuring"),
        ("sitemap.xml", b"For search engines"),
        ("results/index.html", b"Benchmark results"),
        ("compare/other-tools/index.html", b"A comparison"),
    ] {
        let path = dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
    dir
}

fn command(app: &Path, args: &str) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_nestbolt"));
    command
        .args(args.split_whitespace())
        .env("NESTBOLT_APP", app)
        .stdin(Stdio::null());
    command
}

fn words(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

/// A running `nestbolt app`, which ends with its test.
struct Running {
    program: Child,
    port: u16,
}

impl Running {
    fn start(app: &Path, port: u16) -> Self {
        let mut program = command(app, &format!("app --no-browser --port {port}"))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut address = String::new();
        let out = program.stdout.as_mut().unwrap();
        BufReader::new(out).read_line(&mut address).unwrap();
        Self {
            program,
            port: port_of(&address),
        }
    }

    /// What it said to a person until now, after it is stopped.
    fn stop(mut self) -> String {
        self.program.kill().unwrap();
        let mut said = String::new();
        let mut err = self.program.stderr.take().unwrap();
        err.read_to_string(&mut said).unwrap();
        said
    }

    fn connect(&self) -> TcpStream {
        TcpStream::connect((Ipv4Addr::LOCALHOST, self.port)).unwrap()
    }

    /// The answer to a request, word for word.
    fn ask(&self, request: &str) -> Answer {
        let mut stream = self.connect();
        stream.write_all(request.as_bytes()).unwrap();
        Answer::read(stream)
    }

    fn get(&self, path: &str) -> Answer {
        self.ask(&format!(
            "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\r\n",
            self.port
        ))
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.program.kill();
        let _ = self.program.wait();
    }
}

/// The port in `http://127.0.0.1:16378/`, which is all there is on the line.
fn port_of(address: &str) -> u16 {
    let port = address.strip_prefix("http://127.0.0.1:");
    let port = port.and_then(|rest| rest.strip_suffix("/\n"));
    port.unwrap_or_else(|| panic!("{address:?} is no address"))
        .parse()
        .unwrap()
}

struct Answer {
    status: u16,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

impl Answer {
    fn read(mut stream: TcpStream) -> Self {
        let mut all = vec![];
        stream.read_to_end(&mut all).unwrap();
        let end = all.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let body = all.split_off(end + 4);
        let head = words(&all);
        let (status, headers) = head.trim_end().split_once("\r\n").unwrap();
        Self {
            status: status.split(' ').nth(1).unwrap().parse().unwrap(),
            headers: (headers.lines())
                .map(|line| line.split_once(": ").unwrap())
                .map(|(name, value)| (name.to_lowercase(), value.into()))
                .collect(),
            body,
        }
    }

    fn header(&self, name: &str) -> &str {
        self.headers.get(name).map_or("", String::as_str)
    }
}

#[test]
fn the_page_and_all_it_needs_come_from_the_program_with_their_types() {
    let folder = built_app();
    let app = Running::start(&folder, 0);
    // From here on, nothing is read from a folder.
    fs::remove_dir_all(folder).unwrap();
    let page = app.get("/");
    assert_eq!(page.status, 200);
    // The app can tell that this is not the website.
    let marked = PAGE.replace("<html", "<html data-program");
    assert_eq!(words(&page.body), marked);
    assert_eq!(app.get("/index.html").body, page.body);
    let script = "text/javascript; charset=utf-8";
    for (path, kind, content) in [
        ("/assets/main-1a2b3c4d.js", script, SCRIPT.as_bytes()),
        ("/assets/main-1a2b3c4d.js?again", script, SCRIPT.as_bytes()),
        ("/assets/engine-9c0d1e2f.wasm", "application/wasm", WASM),
        ("/examples/box.svg", "image/svg+xml", BOX.as_bytes()),
        (
            "/examples/box.lbrn2",
            "application/octet-stream",
            b"<LightBurnProject/>",
        ),
        (
            "/THIRD_PARTY_NOTICES.txt",
            "text/plain; charset=utf-8",
            b"Notices",
        ),
    ] {
        let file = app.get(path);
        assert_eq!((file.status, file.header("content-type")), (200, kind));
        assert_eq!(file.body, content, "{path}");
        assert_eq!(file.header("content-length"), content.len().to_string());
        assert_eq!(file.header("x-content-type-options"), "nosniff");
        assert_eq!(file.header("access-control-allow-origin"), "");
        assert_eq!(file.header("content-encoding"), "");
    }
    for (path, kind) in [
        ("/", "text/html; charset=utf-8"),
        ("/assets/main-5e6f7a8b.css", "text/css; charset=utf-8"),
        ("/examples/examples.json", "application/json"),
    ] {
        assert_eq!(app.get(path).header("content-type"), kind);
    }
    // A name with a hash in it is never used twice; the page has to be asked for anew.
    let kept = |path| app.get(path).header("cache-control").to_owned();
    assert!(kept("/assets/main-1a2b3c4d.js").contains("immutable"));
    assert_eq!(kept("/"), "no-cache");
}

#[test]
fn a_browser_gets_files_compressed_and_head_gives_all_but_the_file() {
    let app = Running::start(&built_app(), 0);
    let ask = |method: &str, more: &str| {
        app.ask(&format!(
            "{method} /assets/main-1a2b3c4d.js HTTP/1.1\r\nhost: 127.0.0.1\r\n{more}\r\n"
        ))
    };
    let packed = ask("GET", "accept-encoding: gzip, deflate, br\r\n");
    assert_eq!(packed.header("content-encoding"), "gzip");
    assert_eq!(packed.header("vary"), "Accept-Encoding");
    let [start @ .., _, _, _, _] = &packed.body[..] else {
        panic!("no file")
    };
    assert!(start.starts_with(b"\x1f\x8b\x08"));
    // CRC-32 of the unpacked file, as `gzip` and `zlib.crc32` give it.
    assert!(start.ends_with(&0x924b_90a3_u32.to_le_bytes()));
    assert!(packed.body.ends_with(&(SCRIPT.len() as u32).to_le_bytes()));
    for refused in [
        "",
        "Accept-Encoding: br\r\n",
        "Accept-Encoding: gzip;q=0\r\n",
    ] {
        assert_eq!(ask("GET", refused).body, SCRIPT.as_bytes());
    }
    for more in ["", "Accept-Encoding: gzip\r\n"] {
        let (get, head) = (ask("GET", more), ask("HEAD", more));
        assert_eq!((head.status, head.headers), (200, get.headers));
        assert_eq!(head.body, b"");
    }
}

#[test]
fn nothing_but_the_app_is_answered() {
    let folder = built_app();
    let app = Running::start(&folder, 0);
    let secret = folder.with_extension("txt");
    fs::write(&secret, "secret").unwrap();
    let outside = format!("/../{}", secret.file_name().unwrap().to_str().unwrap());
    for path in [
        "/nothing",
        "/assets",
        "/assets/",
        "/examples/",
        "/assets/../index.html",
        "/%2e%2e/Cargo.toml",
        "/..%2f..%2fetc%2fpasswd",
        "//etc/passwd",
        "/..\\..\\windows\\win.ini",
        "/C:/Windows/win.ini",
        "/bench.html",
        "/sitemap.xml",
        &outside,
    ] {
        let answer = app.get(path);
        assert_eq!(answer.status, 404, "{path}");
        assert!(words(&answer.body).contains("not a part"), "{path}");
    }
    fs::remove_file(secret).unwrap();
    // Other pages of the website are not in the program, but their links work.
    for page in ["results/", "compare/other-tools/"] {
        let answer = app.get(&format!("/{page}"));
        assert_eq!(answer.status, 302);
        assert_eq!(answer.header("location"), format!("{WEBSITE}{page}"));
    }
    // It takes nothing in.
    let host = format!("Host: 127.0.0.1:{}\r\n", app.port);
    for method in ["POST", "PUT", "DELETE", "OPTIONS"] {
        let answer = app.ask(&format!(
            "{method} / HTTP/1.1\r\n{host}Content-Length: 9\r\n\r\nparts.svg"
        ));
        assert_eq!((answer.status, answer.header("allow")), (405, "GET, HEAD"));
    }
    for (request, status) in [
        (format!("GET / HTTP/2\r\n{host}\r\n"), 400),
        (format!("GET index.html HTTP/1.1\r\n{host}\r\n"), 400),
        (format!("GET /a\rb HTTP/1.1\r\n{host}\r\n"), 400),
        ("\r\n\r\n".into(), 400),
        (
            format!(
                "GET / HTTP/1.1\r\nCookie: {}\r\n{host}\r\n",
                "c".repeat(70_000)
            ),
            431,
        ),
    ] {
        assert_eq!(app.ask(&request).status, status, "{:.40}", request);
    }
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_name_that_only_leads_here_is_refused() {
    let app = Running::start(&built_app(), 0);
    let ask = |hosts: &[&str]| {
        let hosts: String = hosts.iter().map(|h| format!("Host: {h}\r\n")).collect();
        app.ask(&format!("GET /examples/box.svg HTTP/1.1\r\n{hosts}\r\n"))
    };
    // Any website can point a name of its own at 127.0.0.1.
    for host in [
        "example.com",
        "example.com:80",
        "127.0.0.1.example.com",
        "127.0.0.1:80:80",
        "127.0.0.1:x",
        "192.168.1.20",
        "0.0.0.0",
        "[::1]",
        "",
    ] {
        let refused = ask(&[host]);
        assert_eq!(refused.status, 403, "{host}");
        assert!(!words(&refused.body).contains("svg"));
    }
    assert_eq!(ask(&[]).status, 400);
    assert_eq!(ask(&["127.0.0.1", "example.com"]).status, 400);
    // The port can be another one: that of a tunnel, or one a browser leaves out.
    for host in ["127.0.0.1", "127.0.0.1:9000"] {
        assert_eq!(ask(&[host]).status, 200);
    }
    // The browser keeps projects for each address, so there is only one.
    let answer = ask(&["LocalHost:9000"]);
    assert_eq!(answer.status, 302);
    let address = "http://127.0.0.1:9000/examples/box.svg";
    assert_eq!(answer.header("location"), address);
    // The rest of 127.0.0.0/8 is this computer too, so a server that listens to more
    // than its one address would answer here. A Mac gives no answer at all.
    let other = SocketAddr::from(([127, 0, 0, 2], app.port));
    assert!(TcpStream::connect_timeout(&other, Duration::from_secs(5)).is_err());
}

#[test]
fn a_client_that_is_slow_or_says_nothing_blocks_nobody() {
    let app = Running::start(&built_app(), 0);
    let silent: Vec<_> = (0..40).map(|_| app.connect()).collect();
    let mut slow = app.connect();
    let host = format!("Host: 127.0.0.1:{}\r\n", app.port);
    slow.write_all(b"GET /examples/box.svg HT").unwrap();
    // Several at the same time, too.
    thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| assert_eq!(app.get("/examples/box.svg").body, BOX.as_bytes()));
        }
    });
    slow.write_all(format!("TP/1.1\r\n{host}").as_bytes())
        .unwrap();
    assert_eq!(app.get("/").status, 200);
    slow.write_all(b"\r\n").unwrap();
    assert_eq!(Answer::read(slow).body, BOX.as_bytes());
    // One that goes away in the middle does no harm either.
    drop(silent);
    drop(app.ask(&format!("GET / HTTP/1.1\r\n{host}\r\n")));
    app.connect().write_all(b"GET").unwrap();
    assert_eq!(app.get("/").status, 200);
}

/// The exit code of a start that ends, and what it printed and said.
fn run(folder: &Path, args: &str) -> (Option<i32>, String, String) {
    let mut program = command(folder, args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // One that opens the app instead would never end.
    let until = Instant::now() + Duration::from_secs(300);
    while program.try_wait().unwrap().is_none() && Instant::now() < until {
        thread::sleep(Duration::from_millis(20));
    }
    let _ = program.kill();
    let out = program.wait_with_output().unwrap();
    (out.status.code(), words(&out.stdout), words(&out.stderr))
}

/// Another program at a port of this computer, with the same answer for everybody. One
/// that says nothing keeps them all waiting.
fn other_program(answer: Option<&'static str>) -> u16 {
    let other = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = other.local_addr().unwrap().port();
    thread::spawn(move || {
        let mut waiting = vec![];
        for mut stream in other.incoming().flatten() {
            let Some(answer) = answer else {
                waiting.push(stream);
                continue;
            };
            let request = BufReader::new(&stream).lines();
            request
                .map_while(Result::ok)
                .take_while(|line| !line.is_empty())
                .count();
            let _ = stream.write_all(answer.as_bytes());
        }
    });
    port
}

#[test]
fn a_second_start_leads_to_the_app_that_is_running() {
    let folder = built_app();
    let app = Running::start(&folder, 0);
    let again = format!("app --no-browser --port {}", app.port);
    let (code, address, said) = run(&folder, &again);
    assert_eq!((code, port_of(&address)), (Some(0), app.port));
    assert!(said.contains("already"), "{said}");
    assert_eq!(app.get("/").status, 200);
    // Once it is closed, the next one has the same address at once, and so its projects.
    let port = app.port;
    app.stop();
    // A client of another test can have the port for a moment.
    let mut starts = (0..5).map(|_| Running::start(&folder, port));
    assert!(starts.any(|again| again.port == port));
}

#[test]
fn another_version_that_is_running_has_to_be_closed_first() {
    let port = other_program(Some("HTTP/1.1 200 OK\r\nServer: nestbolt/0.0.1\r\n\r\n"));
    let (code, address, said) = run(&built_app(), &format!("app --no-browser --port {port}"));
    assert_eq!((code, address.as_str()), (Some(1), ""));
    let here = format!("http://127.0.0.1:{port}/");
    for word in ["Nestbolt 0.0.1", env!("CARGO_PKG_VERSION"), &here] {
        assert!(said.contains(word), "{said:?} lacks {word:?}");
    }
}

#[test]
fn a_taken_port_gives_another_address_and_says_where_the_projects_are() {
    // One that answers like a web server, and one that says nothing.
    for answer in [Some("HTTP/1.1 200 OK\r\nServer: other/1.0\r\n\r\n"), None] {
        let taken = other_program(answer);
        let app = Running::start(&built_app(), taken);
        assert_ne!(app.port, taken);
        assert_eq!(app.get("/").status, 200);
        let said = app.stop();
        let usual = format!("http://127.0.0.1:{taken}/");
        assert!(said.contains(&usual), "{said}");
        assert!(said.contains("saved"), "{said}");
    }
}

#[test]
fn a_program_without_the_app_says_so_and_where_it_is() {
    // A build with the app inside cannot be asked.
    if option_env!("NESTBOLT_APP").is_some_and(|folder| !folder.is_empty()) {
        return;
    }
    let (code, out, said) = run(Path::new(""), "app --port 0");
    assert_eq!((code, out.as_str()), (Some(1), ""));
    assert!(said.contains("without the app"), "{said}");
    assert!(said.contains(WEBSITE), "{said}");
}

#[test]
fn a_program_with_the_app_names_it_to_whoever_starts_it_alone() {
    let (code, out, said) = run(&built_app(), "");
    assert_eq!((code, out.as_str()), (Some(2), ""));
    let named = |line: &str| line.starts_with("    ") && line.ends_with(" app");
    assert!(said.lines().any(named), "{said}");
    assert!(
        said.contains(" nest drawing.dxf --sheet 600x400\n"),
        "{said}"
    );
}
