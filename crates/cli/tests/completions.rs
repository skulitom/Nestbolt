use std::process::Command;

use clap::ValueEnum;
use clap_complete::Shell;

fn completions(shell: &str) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_nestbolt"))
        .args(["completions", shell])
        .output()
        .unwrap()
}

fn script(shell: &str) -> String {
    let result = completions(shell);
    assert!(
        result.status.success(),
        "{shell}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout).unwrap()
}

#[test]
fn every_supported_shell_gets_the_nest_options() {
    for shell in Shell::value_variants() {
        let name = shell.to_possible_value().unwrap().get_name().to_owned();
        assert!(script(&name).contains("common-line"), "{name}");
    }
}

#[test]
fn fish_completions_offer_subcommands_and_their_options() {
    let script = script("fish");
    assert!(script.contains("-a \"nest\""), "{script}");
    assert!(script.contains("-l anchor"), "{script}");
    let out_dir = script
        .lines()
        .find(|line| line.contains("using_subcommand nest\"") && line.contains("-l out-dir"))
        .unwrap();
    assert!(out_dir.contains("__fish_complete_directories"), "{out_dir}");
}

#[test]
fn bash_completes_paths_with_spaces_as_one_word() {
    let script = script("bash");
    let lines: Vec<&str> = script.lines().map(str::trim).collect();
    let library_cases: Vec<&str> = lines
        .windows(2)
        .filter(|pair| pair[0] == "--library)")
        .map(|pair| pair[1])
        .collect();
    assert!(!library_cases.is_empty(), "{script}");
    // The file list is split at newlines only, not at the spaces in file names.
    assert!(
        library_cases.iter().all(|line| *line == "local oldifs"),
        "{library_cases:?}"
    );
}

#[test]
fn unknown_shell_fails_cleanly() {
    let result = completions("tcsh");
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("possible values"));
}
