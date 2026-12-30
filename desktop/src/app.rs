use std::{
    borrow::Cow,
    env,
    ffi::{OsStr, OsString},
    fs, io,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
    time::{Duration, Instant},
};

use tao::{
    dpi::{LogicalPosition, LogicalSize},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoop, EventLoopBuilder, EventLoopProxy},
    platform::{
        run_return::EventLoopExtRunReturn,
        windows::{IconExtWindows, WindowBuilderExtWindows, WindowExtWindows},
    },
    window::{Icon, Window, WindowBuilder},
};
use wry::{
    NewWindowResponse, PermissionKind, PermissionResponse, WebContext, WebView, WebViewBuilder,
    WebViewBuilderExtWindows, http::Response,
};

const PAGE: &[u8] = include_bytes!(env!("NESTBOLT_APP_PAGE"));
const VERSION: &str = env!("NESTBOLT_VERSION");
/// The sizes at which Windows 11 shows the program's icon, before the screen's scale.
const TITLE_BAR: u32 = 16;
const TASKBAR: u32 = 24;
/// The page's address in the window. wry answers it from `PAGE`; nothing listens on it.
const ADDRESS: &str = "nestbolt://localhost/";
/// The same address as WebView2 names it.
const ORIGIN: &str = "http://nestbolt.localhost/";
/// The oldest WebView2 that can run the page: it follows Chrome's versions, and web/vite.offline.config.ts builds for
/// Chrome 109.
const OLDEST: u32 = 109;
/// `--self-test` gives up after this long. It takes about 10 seconds on a desktop PC.
const PATIENCE: Duration = Duration::from_secs(300);

/// What reaches the user's desktop outside the window. Tests put their own function in its place.
#[derive(Debug)]
enum Desktop<'a> {
    /// A sentence in a small box, until it is closed.
    Tell(&'a str),
    /// A web address or a file, in the program Windows has for it.
    Open(&'a OsStr),
    /// A file, selected in its folder.
    Show(&'a Path),
}

fn desktop(what: Desktop) {
    match what {
        Desktop::Tell(text) => {
            rfd::MessageDialog::new()
                .set_title("Nestbolt")
                .set_description(text)
                .show();
        }
        Desktop::Open(target) => explorer(&quoted("", target)),
        Desktop::Show(file) => explorer(&quoted("/select,", file.as_os_str())),
    }
}

fn explorer(argument: &OsStr) {
    // By its full path: a file of that name beside this program must not run in its place.
    let windows = env::var_os("windir").unwrap_or_else(|| r"C:\Windows".into());
    // Its exit code says nothing, and nobody waits for a word that it did not start.
    let _ = Command::new(Path::new(&windows).join("explorer.exe"))
        .raw_arg(argument)
        .spawn();
}

/// Explorer reads its command line itself, and wants the quotes after `/select,`. No path or address holds a quote.
fn quoted(option: &str, target: &OsStr) -> OsString {
    let mut argument = OsString::from(option);
    argument.push("\"");
    argument.push(target);
    argument.push("\"");
    argument
}

/// From the window's callbacks to the event loop: WebView2 must not be called again from inside one of them.
enum Message {
    /// A download ended, in this file if it worked.
    Saved(Option<PathBuf>),
    ShowSaved,
    /// A link was clicked.
    Link(String),
    /// The self-test's last word.
    Tested(Result<String, String>),
}

pub fn main() -> ExitCode {
    if env::args_os()
        .nth(1)
        .is_some_and(|argument| argument == "--self-test")
    {
        let data = env::temp_dir().join(format!("nestbolt-self-test-{}", std::process::id()));
        let outcome = self_test(&data);
        remove(&data);
        return outcome.unwrap_or_else(|error| {
            println!("failed: {error}");
            ExitCode::FAILURE
        });
    }
    let Some(local) = env::var_os("LOCALAPPDATA") else {
        desktop(Desktop::Tell(
            "Nestbolt could not start: Windows names no LOCALAPPDATA folder for its data.",
        ));
        return ExitCode::FAILURE;
    };
    let data = Path::new(&local).join("Nestbolt");
    let Err(reason) = run(&data) else {
        return ExitCode::SUCCESS;
    };
    match without_webview(&data, &desktop) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            desktop(Desktop::Tell(&format!(
                "Nestbolt could not start. Its window: {reason}. Its page for your browser, in {}: {error}.",
                data.display()
            )));
            ExitCode::FAILURE
        }
    }
}

/// Shows the window until it is closed. An error means that it never opened.
fn run(data: &Path) -> Result<(), String> {
    let mut events = EventLoopBuilder::with_user_event().build();
    let mut context = WebContext::new(Some(data.join("WebView2")));
    let (window, view) = open(&events, &mut context, None)?;
    show(&window);
    let mut saved = None;
    events.run_return(|event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => *flow = ControlFlow::Exit,
            // The window went to a screen of another scale, or its screen's scale was changed.
            Event::WindowEvent {
                event: WindowEvent::ScaleFactorChanged { scale_factor, .. },
                ..
            } => {
                let main = window
                    .primary_monitor()
                    .map_or(scale_factor, |m| m.scale_factor());
                window.set_window_icon(icon(TITLE_BAR, scale_factor));
                window.set_taskbar_icon(icon(TASKBAR, main));
            }
            Event::UserEvent(Message::Saved(file)) => {
                tell_page(&view, file.as_deref());
                saved = file;
            }
            Event::UserEvent(Message::ShowSaved) => {
                if let Some(file) = &saved {
                    desktop(Desktop::Show(file));
                }
            }
            Event::UserEvent(Message::Link(address)) => follow(&address, &desktop),
            _ => {}
        }
    });
    Ok(())
}

/// In the middle of a large screen; a small one, such as an old workshop PC's, is all its own.
fn show(window: &Window) {
    if let Some(monitor) = window.primary_monitor() {
        let scale = monitor.scale_factor();
        let screen: LogicalSize<f64> = monitor.size().to_logical(scale);
        let own: LogicalSize<f64> = window.outer_size().to_logical(scale);
        let taskbar = 48.0;
        let (left, top) = (
            (screen.width - own.width) / 2.0,
            (screen.height - taskbar - own.height) / 2.0,
        );
        if left < 0.0 || top < 0.0 {
            window.set_maximized(true);
        } else {
            let corner: LogicalPosition<f64> = monitor.position().to_logical(scale);
            window.set_outer_position(LogicalPosition::new(corner.x + left, corner.y + top));
        }
    }
    window.set_visible(true);
    window.set_focus();
}

/// The program's icon at a size, times a screen's scale: nestbolt.ico has its own drawing for each scale that
/// Windows lists up to 400%. Given one icon for both places, Windows would scale that one, and its edges would go soft.
fn icon(size: u32, scale: f64) -> Option<Icon> {
    let size = LogicalSize::new(size, size).to_physical(scale);
    Icon::from_resource(1, Some(size)).ok()
}

/// The window, still hidden, with the page in it. The self-test's downloads go to a folder of its own.
fn open(
    events: &EventLoop<Message>,
    context: &mut WebContext,
    test_downloads: Option<PathBuf>,
) -> Result<(Window, WebView), String> {
    let version = webview()?;
    let scale = events.primary_monitor().map_or(1.0, |m| m.scale_factor());
    let window = WindowBuilder::new()
        .with_title("Nestbolt")
        .with_window_icon(icon(TITLE_BAR, scale))
        .with_taskbar_icon(icon(TASKBAR, scale))
        .with_inner_size(LogicalSize::new(1280, 820))
        .with_min_inner_size(LogicalSize::new(420, 400))
        .with_visible(false)
        .build(events)
        .map_err(|error| error.to_string())?;
    let sender = |proxy: EventLoopProxy<Message>| {
        // Sending fails only once the event loop is gone, and the window with it.
        move |message| drop(proxy.send_event(message))
    };
    let (told, link, download) = (
        sender(events.create_proxy()),
        sender(events.create_proxy()),
        sender(events.create_proxy()),
    );
    let testing = test_downloads.is_some();
    let mut page = WebViewBuilder::new_with_web_context(context)
        .with_custom_protocol("nestbolt".into(), |_, request| {
            let (status, body) = if request.uri().path() == "/" {
                (200, PAGE)
            } else {
                (404, &b""[..])
            };
            Response::builder()
                .status(status)
                .header("content-type", "text/html; charset=utf-8")
                .body(Cow::Borrowed(body))
                .expect("a response of constants")
        })
        .with_url(ADDRESS)
        .with_devtools(false)
        // F5 would drop the layout on screen, and Ctrl+P, F3 and the like act on the page, not on the job. Zoom stays,
        // by Ctrl and the wheel.
        .with_browser_accelerator_keys(false)
        .with_default_context_menus(false)
        .with_hotkeys_zoom(true)
        // No handler for dropped files: wry would then keep them from the page, which takes them itself.
        .with_navigation_handler(|address| address.starts_with(ORIGIN) || address == ADDRESS)
        .with_new_window_req_handler(move |address, _| {
            link(Message::Link(address));
            NewWindowResponse::Deny
        })
        // Two quick clicks on download buttons make WebView2 ask whether this site may save several files, and hold back
        // every later one until that is answered. The page saves only what was clicked.
        .with_permission_handler(|kind| match kind {
            PermissionKind::AutomaticDownloads => PermissionResponse::Allow,
            _ => PermissionResponse::Default,
        })
        .with_download_started_handler(move |_, file| {
            // WebView2 proposes the user's Downloads folder, wherever that is, and a name that is free there.
            if let (Some(folder), Some(name)) = (&test_downloads, file.file_name()) {
                *file = folder.join(name);
            }
            true
        })
        .with_download_completed_handler(move |_, file, complete| {
            download(Message::Saved(file.filter(|_| complete)));
        })
        .with_ipc_handler(move |request| {
            let text = request.body();
            if text == "show saved file" {
                told(Message::ShowSaved);
            } else if let Some(word) = text.strip_prefix("self-test ").filter(|_| testing) {
                told(Message::Tested(match word.strip_prefix("failed: ") {
                    Some(why) => Err(why.to_owned()),
                    None => Ok(format!("{word}; WebView2 {version}")),
                }));
            }
        });
    if testing {
        page = page.with_initialization_script(include_str!("self_test.js"));
    }
    let view = page.build(&window).map_err(|error| error.to_string())?;
    Ok((window, view))
}

/// The version of WebView2 here, if it can run the page. A PC that is never online keeps the one it came with.
fn webview() -> Result<String, String> {
    let version = wry::webview_version().map_err(|error| error.to_string())?;
    if new_enough(&version) {
        Ok(version)
    } else {
        Err(format!("WebView2 {version} is older than {OLDEST}"))
    }
}

fn new_enough(version: &str) -> bool {
    version
        .split('.')
        .next()
        .and_then(|major| major.parse::<u32>().ok())
        .is_none_or(|major| major >= OLDEST)
}

/// The page says where a download went, because Windows' own box for it does not open here.
fn tell_page(view: &WebView, file: Option<&Path>) {
    let file = file.map_or("null".to_owned(), |file| {
        string_literal(&file.to_string_lossy())
    });
    let _ = view.evaluate_script(&format!(
        "dispatchEvent(new CustomEvent('nestbolt-saved', {{ detail: {file} }}))"
    ));
}

/// Rust writes a quoted string as JavaScript reads one: `\"`, `\\`, `\n` and `\u{..}` mean the same in both.
fn string_literal(text: &str) -> String {
    format!("{text:?}")
}

/// Links open in the user's browser. The page has none but web addresses.
fn follow(address: &str, desktop: &dyn Fn(Desktop)) {
    if address.starts_with("https://") && !address.contains('"') {
        desktop(Desktop::Open(OsStr::new(address)));
    }
}

/// Without WebView2 the same page opens in the user's browser, from a file that keeps its name and folder, because
/// Firefox ties saved projects to them.
fn without_webview(data: &Path, desktop: &dyn Fn(Desktop)) -> io::Result<()> {
    let page = write_page(data)?;
    desktop(Desktop::Tell(
        "Microsoft WebView2, which draws Nestbolt's window, is missing, too old or does not start on this PC, \
         so Nestbolt opens in your browser instead.",
    ));
    desktop(Desktop::Open(page.as_os_str()));
    Ok(())
}

fn write_page(data: &Path) -> io::Result<PathBuf> {
    let page = data.join("nestbolt-app.html");
    if fs::read(&page).ok().as_deref() != Some(PAGE) {
        fs::create_dir_all(data)?;
        fs::write(&page, PAGE)?;
    }
    Ok(page)
}

/// `nestbolt-app.exe --self-test`: nests in a hidden window, says on standard output what it did, and exits with 0 or
/// 1, or with 3 where there is no WebView2 to draw a window. Read the output through a pipe: a program with a window
/// has no console.
fn self_test(data: &Path) -> Result<ExitCode, String> {
    println!("nestbolt-app {VERSION}, page of {} bytes", PAGE.len());
    if cfg!(placeholder) {
        return Err("this build holds no app: run python scripts/build_web.py --offline, then build it again".into());
    }
    if let Err(error) = webview() {
        let page = write_page(data).map_err(|error| error.to_string())?;
        println!(
            "no usable WebView2 here ({error}). The page would open in the browser, from a file like {}",
            page.display()
        );
        return Ok(ExitCode::from(3));
    }
    let downloads = data.join("Downloads");
    fs::create_dir_all(&downloads).map_err(|error| format!("{}: {error}", downloads.display()))?;
    let mut events = EventLoopBuilder::with_user_event().build();
    let mut context = WebContext::new(Some(data.join("WebView2")));
    let (_window, view) = open(&events, &mut context, Some(downloads))?;
    let deadline = Instant::now() + PATIENCE;
    let mut result = Err(format!(
        "no answer from the page in {} s",
        PATIENCE.as_secs()
    ));
    let mut saved = Vec::new();
    events.run_return(|event, _, flow| {
        *flow = ControlFlow::WaitUntil(deadline);
        match event {
            Event::UserEvent(Message::Saved(file)) => {
                tell_page(&view, file.as_deref());
                saved.extend(file);
            }
            Event::UserEvent(Message::Tested(outcome)) => {
                result = outcome;
                *flow = ControlFlow::Exit;
            }
            _ if Instant::now() >= deadline => *flow = ControlFlow::Exit,
            _ => {}
        }
    });
    let done = result?;
    // The two that src/self_test.js clicks on, in the order in which they were done.
    if saved.len() != 2 {
        return Err(format!("not two files were saved: {saved:?}"));
    }
    for (extension, mark) in [("svg", "<g id=\"CUT\""), ("dxf", "\nCUT\n")] {
        let file = saved
            .iter()
            .find(|file| file.extension().is_some_and(|found| found == extension));
        let file = file.ok_or(format!("no {extension} file among {saved:?}"))?;
        let text =
            fs::read_to_string(file).map_err(|error| format!("{}: {error}", file.display()))?;
        if !text.contains(mark) {
            return Err(format!("{} is not a cutting file", file.display()));
        }
    }
    println!("{done}");
    Ok(ExitCode::SUCCESS)
}

/// WebView2's processes hold the test's folder for a moment after the window is gone.
fn remove(folder: &Path) {
    for _ in 0..50 {
        if fs::remove_dir_all(folder).is_ok() || !folder.exists() {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn folder(name: &str) -> PathBuf {
        let folder = env::temp_dir().join(format!("nestbolt-app-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        folder
    }

    #[test]
    fn without_webview2_the_page_is_written_and_opened_in_the_browser() {
        let data = folder("fallback");
        let page = data.join("nestbolt-app.html");
        let asked = RefCell::new(Vec::new());
        let record = |what: Desktop| asked.borrow_mut().push(format!("{what:?}"));
        without_webview(&data, &record).unwrap();
        assert_eq!(fs::read(&page).unwrap(), PAGE);
        // An older version's page is replaced under the same name.
        fs::write(&page, "old").unwrap();
        without_webview(&data, &record).unwrap();
        assert_eq!(fs::read(&page).unwrap(), PAGE);
        let asked = asked.into_inner();
        assert_eq!(asked.len(), 4);
        assert!(
            asked[0].starts_with("Tell(") && asked[0].contains("opens in your browser instead"),
            "{}",
            asked[0]
        );
        assert_eq!(asked[1], format!("{:?}", Desktop::Open(page.as_os_str())));
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn a_page_that_cannot_be_written_opens_nothing() {
        let data = folder("blocked");
        fs::write(&data, "a file where the folder should be").unwrap();
        without_webview(&data, &|what| panic!("{what:?}")).unwrap_err();
        fs::remove_file(data).unwrap();
    }

    #[test]
    fn only_web_addresses_leave_the_window() {
        let opened = RefCell::new(Vec::new());
        for address in [
            "https://github.com/skulitom/Nestbolt",
            "file:///C:/Windows/System32/calc.exe",
            "ms-settings:",
            "https://a/\" /b",
        ] {
            follow(address, &|what| {
                opened.borrow_mut().push(format!("{what:?}"))
            });
        }
        assert_eq!(
            opened.into_inner(),
            ["Open(\"https://github.com/skulitom/Nestbolt\")"]
        );
    }

    #[test]
    fn a_webview2_too_old_for_the_page_is_none() {
        assert!(new_enough("109.0.1518.140") && new_enough("159.0.4402.78"));
        assert!(!new_enough("108.0.1462.54") && !new_enough("87.0.664.8"));
    }

    #[test]
    fn explorer_gets_its_quotes_where_it_looks_for_them() {
        assert_eq!(
            quoted("/select,", OsStr::new(r"C:\My files\a, b.svg")),
            OsStr::new(r#"/select,"C:\My files\a, b.svg""#)
        );
        assert_eq!(
            quoted("", OsStr::new("https://github.com/")),
            OsStr::new(r#""https://github.com/""#)
        );
    }

    #[test]
    fn a_path_reaches_the_page_as_one_string() {
        assert_eq!(
            string_literal(r#"C:\Users\Zoë "Z"\棚板.svg"#),
            r#""C:\\Users\\Zoë \"Z\"\\棚板.svg""#
        );
        assert_eq!(string_literal("a\u{2028}b\n"), r#""a\u{2028}b\n""#);
    }
}
