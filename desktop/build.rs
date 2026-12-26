//! Finds the page to embed and gives the program its icon and version details.
use std::{env, fs, path::Path};

fn main() {
    // The version of the engine's workspace, as in the page itself.
    println!("cargo::rerun-if-changed=../Cargo.toml");
    let workspace = fs::read_to_string("../Cargo.toml").expect("the repository's Cargo.toml");
    let version = workspace
        .lines()
        .find_map(|line| line.strip_prefix("version = \"")?.strip_suffix('"'))
        .expect("a version in the repository's Cargo.toml");
    println!("cargo::rustc-env=NESTBOLT_VERSION={version}");

    // `python scripts/build_web.py --offline` writes the page. Checks that have no browser build get a placeholder,
    // which `--self-test` and the release refuse.
    let page = Path::new("../target/offline-app/nestbolt-app.html");
    println!("cargo::rerun-if-changed={}", page.display());
    let page = if page.is_file() {
        page.canonicalize().expect("the page's full path")
    } else {
        println!("cargo::rustc-cfg=placeholder");
        println!(
            "cargo::warning=no {}: this build only says how to make it",
            page.display()
        );
        let page = Path::new(&env::var("OUT_DIR").expect("OUT_DIR")).join("placeholder.html");
        fs::write(
            &page,
            "<!doctype html><title>Nestbolt</title><p>This build of nestbolt-app holds no app. \
             Run <code>python scripts/build_web.py --offline</code>, then build it again.</p>",
        )
        .expect("the placeholder");
        page
    };
    println!("cargo::rustc-check-cfg=cfg(placeholder)");
    println!("cargo::rustc-env=NESTBOLT_APP_PAGE={}", page.display());

    #[cfg(windows)]
    resources(version);
}

/// What Windows shows for the file: its icon, and the Details tab of its properties.
#[cfg(windows)]
fn resources(version: &str) {
    println!("cargo::rerun-if-changed=nestbolt.ico");
    let mut numbers = version
        .split(['.', '-'])
        .map_while(|part| part.parse::<u64>().ok());
    let number = (0..4).fold(0, |all, _| all << 16 | numbers.next().unwrap_or(0));
    winresource::WindowsResource::new()
        .set_version_info(winresource::VersionInfo::FILEVERSION, number)
        .set_version_info(winresource::VersionInfo::PRODUCTVERSION, number)
        .set_icon("nestbolt.ico")
        .set("ProductName", "Nestbolt")
        .set("FileDescription", "Nestbolt")
        .set("OriginalFilename", "nestbolt-app.exe")
        .set(
            "LegalCopyright",
            "Copyright (c) 2026 Artem and Nestbolt contributors. MIT licence.",
        )
        .set("ProductVersion", version)
        .set("FileVersion", version)
        .compile()
        .expect("the program's icon and version details");
}
