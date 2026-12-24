//! A nest ends when nobody waits for it: its request is cancelled, or the client
//! leaves. These tests speak the protocol by hand, and watch the server's process
//! and not only its replies.
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{Receiver, channel},
    thread::sleep,
    time::{Duration, Instant},
};

/// Far less than the time these nests were given, and enough for a busy computer.
const SOON: Duration = Duration::from_secs(20);
const PATIENCE: Duration = Duration::from_secs(120);

struct Server {
    process: Child,
    input: Option<ChildStdin>,
    messages: Receiver<Value>,
    workspace: PathBuf,
}

impl Server {
    fn start(name: &str) -> Self {
        let stamp = std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos();
        let folder = format!("nestbolt-mcp-{name}-{}-{stamp}", std::process::id());
        let workspace = std::env::temp_dir().join(folder);
        fs::create_dir_all(&workspace).unwrap();
        let drawing = include_str!("../../../examples/parts.svg");
        fs::write(workspace.join("parts.svg"), drawing).unwrap();
        let mut process = Command::new(env!("CARGO_BIN_EXE_nestbolt-mcp"))
            .env("NESTBOLT_WORKSPACE", &workspace)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let output = BufReader::new(process.stdout.take().unwrap());
        let (tx, messages) = channel();
        std::thread::spawn(move || {
            for line in output.lines().map_while(Result::ok) {
                let _ = tx.send(serde_json::from_str(&line).unwrap());
            }
        });
        let input = process.stdin.take();
        let mut server = Self {
            process,
            input,
            messages,
            workspace,
        };
        let hello = json!({"protocolVersion": "2025-06-18", "capabilities": {},
            "clientInfo": {"name": "test", "version": "1"}});
        server.send(json!({"id": 1, "method": "initialize", "params": hello}));
        server.reply(1);
        server.send(json!({"method": "notifications/initialized"}));
        server.call(2, "import_parts", json!({"paths": ["parts.svg"]}));
        let library = server.reply(2);
        assert_eq!(
            library["library_path"], "nestbolt/parts-library-1.json",
            "{library}"
        );
        server
    }

    fn send(&mut self, mut message: Value) {
        message["jsonrpc"] = json!("2.0");
        let input = self.input.as_mut().unwrap();
        writeln!(input, "{message}").unwrap();
        input.flush().unwrap();
    }

    fn call(&mut self, id: u32, tool: &str, arguments: Value) {
        self.send(json!({"id": id, "method": "tools/call", "params":
            {"name": tool, "arguments": arguments, "_meta": {"progressToken": id}}}));
    }

    /// A nest of many parts, and the wait until its search has a layout.
    fn nest(&mut self, id: u32, out_dir: Option<&str>) {
        self.call(id, "nest", nest(300, 2, out_dir));
        while self.next()["method"] != "notifications/progress" {}
    }

    fn next(&self) -> Value {
        self.messages.recv_timeout(PATIENCE).expect("a message")
    }

    fn reply(&self, id: u32) -> Value {
        loop {
            let message = self.next();
            if message["id"] == id {
                let result = &message["result"];
                return result.get("structuredContent").unwrap_or(result).clone();
            }
        }
    }

    /// Every file and folder of the workspace that a nest has to do with.
    fn written(&self) -> Vec<String> {
        fn list(folder: &Path, found: &mut Vec<PathBuf>) {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    list(&path, found);
                }
                found.push(path);
            }
        }
        let mut found = vec![];
        list(&self.workspace, &mut found);
        let names = found.iter().map(|p| p.strip_prefix(&self.workspace));
        let names = names.map(|p| p.unwrap().display().to_string().replace('\\', "/"));
        let mut names: Vec<_> = names
            .filter(|p| !p.ends_with("parts-library-1.json") && p != "parts.svg")
            .collect();
        names.sort();
        names
    }

    /// The names of the server's threads and the processor seconds it has used.
    /// Only Linux tells.
    #[cfg(target_os = "linux")]
    fn work(&self) -> (Vec<String>, f64) {
        let folder = PathBuf::from(format!("/proc/{}", self.process.id()));
        let threads = fs::read_dir(folder.join("task")).unwrap().flatten();
        let threads = threads.flat_map(|t| fs::read_to_string(t.path().join("comm")));
        let stat = fs::read_to_string(folder.join("stat")).unwrap();
        // User and system time, in hundredths of a second, after the name's bracket.
        let fields: Vec<_> = stat.rsplit_once(')').unwrap().1.split(' ').collect();
        let ticks: f64 = fields[12].parse::<f64>().unwrap() + fields[13].parse::<f64>().unwrap();
        (threads.collect(), ticks / 100.0)
    }

    #[cfg(target_os = "linux")]
    fn searches(&self) -> usize {
        let threads = self.work().0;
        threads.iter().filter(|t| t.starts_with("search-")).count()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
        let _ = fs::remove_dir_all(&self.workspace);
    }
}

fn nest(seconds: u32, threads: u32, out_dir: Option<&str>) -> Value {
    json!({"library_path": "nestbolt/parts-library-1.json", "time_budget_s": seconds,
        "threads": threads, "out_dir": out_dir,
        "request": {"parts": [{"id": "parts-1", "quantity": 60}, {"id": "parts-2", "quantity": 90}],
            "sheets": [{"width_mm": 300, "height_mm": 200}], "spacing_mm": 1}})
}

/// Wait for something that should come soon, and say how long it took.
fn soon(what: &str, mut is_so: impl FnMut() -> bool) {
    let start = Instant::now();
    while !is_so() {
        assert!(start.elapsed() < SOON, "still waiting: {what}");
        sleep(Duration::from_millis(20));
    }
    println!("{what}: after {:.2} s", start.elapsed().as_secs_f64());
}

#[test]
fn a_cancelled_nest_stops_and_leaves_nothing_behind() {
    let mut server = Server::start("cancel");
    for (id, out_dir) in [(3, None), (5, Some("mine/run"))] {
        server.nest(id, out_dir);
        #[cfg(target_os = "linux")]
        assert_eq!(server.searches(), 2, "{:?}", server.work().0);

        // The connection is free meanwhile.
        let estimate = nest(1, 1, None);
        let estimate =
            json!({"library_path": estimate["library_path"], "request": estimate["request"]});
        server.call(id + 1, "estimate_sheets", estimate);
        assert!(server.reply(id + 1)["sheets_lower_bound"].is_number());
        #[cfg(target_os = "linux")]
        assert_eq!(server.searches(), 2, "the nest is still running");

        server.send(json!({"method": "notifications/cancelled",
            "params": {"requestId": id, "reason": "changed my mind"}}));
        #[cfg(target_os = "linux")]
        {
            soon("the search threads end", || server.searches() == 0);
            let before = server.work().1;
            sleep(Duration::from_secs(1));
            let used = server.work().1 - before;
            assert!(used < 0.2, "{used} s of processor time after the cancel");
        }
        #[cfg(not(target_os = "linux"))]
        sleep(Duration::from_secs(5));
        let left: &[&str] = &["nestbolt", "nestbolt/runs"];
        assert_eq!(server.written(), left);
    }

    // It goes on working for whoever is still there.
    server.call(7, "nest", nest(1, 1, Some("mine/run")));
    let reply = server.reply(7);
    assert_eq!(reply["validation"]["valid"], true, "{reply}");
    assert!(server.workspace.join("mine/run/report.json").is_file());
    let hidden = server.written().into_iter().find(|f| f.contains("/."));
    assert_eq!(hidden, None);
}

#[test]
fn a_client_that_leaves_takes_its_nests_with_it() {
    let mut server = Server::start("leave");
    server.nest(3, None);
    server.nest(4, Some("second"));
    #[cfg(target_os = "linux")]
    assert_eq!(server.searches(), 4, "{:?}", server.work().0);
    server.input = None;
    soon("the server ends", || {
        server.process.try_wait().unwrap().is_some()
    });
    assert!(server.process.wait().unwrap().success());
    assert_eq!(server.written(), ["nestbolt", "nestbolt/runs"]);
}
