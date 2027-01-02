"""Run the same inexpensive checks locally and in CI (Python 3.11+)."""
import argparse
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]


def part_of(command):
    """The part of CI that runs a command. Every command has one: a new one without --workspace falls under "rest" by
    itself. One that uses the programs which the workspace's tests have built belongs to "tests", where they are."""
    if "--workspace" in command and "clippy" not in command:
        return "tests" if "--test" in command else "units"
    # test_install.py installs the programs that the workspace's tests have just built.
    if "scripts/test_install.py" in command:
        return "tests"
    # schemas.py uses what the release tests have just compiled.
    return "release" if "--release" in command or "scripts/schemas.py" in command else "rest"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--smoke", action="store_true", help="Also build pinned Sparrow and run two 5-second jobs")
    parser.add_argument("--web", action="store_true", help="Also build the browser app and run its Chromium and Firefox tests")
    parser.add_argument("--part", choices=["units", "tests", "release", "rest"], nargs="+",
        help="Run only these parts: units (unit tests, examples, doc tests), tests (the test programs, install scripts), "
            "release (release tests, schema check) or rest (every other command)")
    args = parser.parse_args()
    commands = [
        ["cargo", "fmt", "--all", "--check"],
        ["cargo", "fmt", "--manifest-path", "benchmarks/sparrow-repro/Cargo.toml", "--check"],
        ["cargo", "clippy", "--workspace", "--all-targets", "--locked", "--", "-D", "warnings"],
        # Together these four are `cargo test --workspace`: unit tests, examples (only built), doc tests, test programs.
        # The first also runs the test inside one example. An example or a bench with `test = true` must be named there too.
        ["cargo", "test", "--workspace", "--locked", "--lib", "--bins", "--example", "fidelity"],
        ["cargo", "build", "--workspace", "--locked", "--examples"],
        ["cargo", "test", "--workspace", "--locked", "--doc"],
        ["cargo", "test", "--workspace", "--locked", "--test", "*"],
        ["cargo", "test", "--locked", "-p", "nestbolt-core", "--no-default-features"],
        # Tests that upstream debug assertions slow down or stop run in release.
        # One command builds the CLI and the core unit tests in parallel.
        ["cargo", "test", "--release", "--locked", "-p", "nestbolt-cli", "--test", "features",
            "-p", "nestbolt-core", "--lib"],
        ["cargo", "test", "--locked", "-p", "nestbolt-validator", "--example", "stock_adapter"],
        # These two show that the code compiles and links for browsers. Nothing runs the result, so it isn't optimised.
        ["cargo", "build", "-p", "nestbolt-wasm", "--target", "wasm32-unknown-unknown", "--locked",
            "--config", "profile.dev.opt-level=0"],
        ["cargo", "build", "-p", "nestbolt-validator", "--target", "wasm32-unknown-unknown", "--locked",
            "--config", "profile.dev.opt-level=0"],
        ["cargo", "package", "-p", "nestbolt-validator", "--locked", "--allow-dirty"],
        [sys.executable, "scripts/notices.py", "--check"],
        # The Windows program with the browser app in it; elsewhere it compiles to almost nothing. Its page is a
        # placeholder unless build_web.py --offline has run.
        ["cargo", "fmt", "--manifest-path", "desktop/Cargo.toml", "--check"],
        ["cargo", "clippy", "--manifest-path", "desktop/Cargo.toml", "--all-targets", "--locked", "--", "-D", "warnings"],
        ["cargo", "test", "--manifest-path", "desktop/Cargo.toml", "--locked"],
        [sys.executable, "scripts/notices.py", "--desktop", "--check"],
        ["node", "--test", "mcpb/mcpb.test.mjs"],
        [sys.executable, "scripts/test_install.py"],
        [sys.executable, "scripts/test_rust_snapshot.py"],
        [sys.executable, "scripts/test_keep_published.py"],
        [sys.executable, "scripts/smoke.py", "--verify-only"],
        [sys.executable, "scripts/test_m0.py"],
        [sys.executable, "scripts/schemas.py", "--check"],
        [sys.executable, "scripts/datasets.py", "--check"],
        [sys.executable, "scripts/test_datasets.py"],
        [sys.executable, "scripts/test_rover_order.py"],
        [sys.executable, "scripts/test_benchmark_io.py"],
        [sys.executable, "scripts/test_lbf_report.py"],
        [sys.executable, "scripts/test_svgnest_io.py"],
        [sys.executable, "scripts/test_svg_export_transform.py"],
        [sys.executable, "scripts/test_svgnest_report.py"],
        [sys.executable, "scripts/test_deepnest_io.py"],
        [sys.executable, "scripts/test_deepnest_report.py"],
        [sys.executable, "scripts/test_deepnest_snapshot.py"],
        [sys.executable, "scripts/test_sparrow_io.py"],
        [sys.executable, "scripts/test_sparrow_report.py"],
        [sys.executable, "scripts/test_comparator_batch_report.py"],
        [sys.executable, "scripts/test_batch_comparison_report.py"],
        [sys.executable, "scripts/test_baseline_gap.py"],
        [sys.executable, "scripts/test_strip_report.py"],
        [sys.executable, "scripts/test_construct_profile_batch.py"],
        [sys.executable, "scripts/test_search_development_report.py"],
        [sys.executable, "scripts/test_comparison_session.py"],
        [sys.executable, "scripts/test_comparison_session_report.py"],
        [sys.executable, "scripts/test_comparison_envelope.py"],
        [sys.executable, "scripts/matrix_plan.py", "--check"],
        [sys.executable, "scripts/test_matrix_plan.py"],
        [sys.executable, "scripts/maker_freeze.py", "--check"],
        [sys.executable, "scripts/test_maker_freeze.py"],
        [sys.executable, "scripts/test_maker_setup.py"],
        [sys.executable, "scripts/test_dataset_selection.py"],
        ["cargo", "run", "--quiet", "--locked", "-p", "nestbolt-validator", "--example", "check_jobs", "--",
            *[str(path) for group in ["S", "B", "M"] for path in sorted((ROOT / "benchmarks/datasets" / group).glob("*.json"))]],
    ]
    if args.smoke:
        commands.append([sys.executable, "scripts/smoke.py"])
    if args.web:
        commands.append([sys.executable, "scripts/build_web.py", "--test"])
    if args.part:
        commands = [command for command in commands if part_of(command) in args.part]
    for command in commands:
        print("Running:", " ".join(command), flush=True)
        subprocess.run(command, cwd=ROOT, check=True)


if __name__ == "__main__":
    main()
