//! Puts the browser app into the program when NESTBOLT_APP names the folder of the built
//! app: `web/dist`, as seen from the root of this repository. Without it the program has
//! no app and says so, and building it needs no Node and takes no longer.
use std::{env, fmt::Write, fs, path::PathBuf};

#[path = "src/pack.rs"]
mod pack;
use pack::File;

fn main() {
    println!("cargo::rerun-if-env-changed=NESTBOLT_APP");
    let (mut files, mut elsewhere) = (String::new(), vec![]);
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    if let Some(folder) = env::var_os("NESTBOLT_APP").filter(|folder| !folder.is_empty()) {
        let here = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
        let folder = here.join("../..").join(folder);
        println!("cargo::rerun-if-changed={}", folder.display());
        let (app, pages) = pack::read(&folder)
            .unwrap_or_else(|e| panic!("NESTBOLT_APP={}: {e}", folder.display()));
        assert!(
            app.iter().any(|file| file.path == "index.html"),
            "NESTBOLT_APP={} has no index.html: build the app first",
            folder.display()
        );
        for (number, File { path, kind, gzip }) in app.iter().enumerate() {
            fs::write(out.join(format!("{number}.gz")), gzip).unwrap();
            let gzip = format!("include_bytes!(concat!(env!(\"OUT_DIR\"), \"/{number}.gz\"))");
            writeln!(
                files,
                "server::File {{ path: {path:?}, kind: {kind:?}, gzip: {gzip} }},"
            )
            .unwrap();
        }
        elsewhere = pages;
    }
    let app = format!("server::App {{ files: &[{files}], elsewhere: &{elsewhere:?} }}");
    fs::write(out.join("app.rs"), app).unwrap();
}
