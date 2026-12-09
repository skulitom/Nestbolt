"""Run the matched, one-core-per-job wall-clock comparison. See README.md."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from hashlib import sha256
import json
import os
from pathlib import Path
import platform
import subprocess
import sys
from time import perf_counter

import psutil

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
JOBS = ("marques", "jakobs1", "mao", "jakobs2", "dagli")


def read(path):
    return json.loads(path.read_bytes())


def write(path, data):
    path.write_text(json.dumps(data, indent=2, allow_nan=False) + "\n", encoding="utf-8")


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def validate(binary, job, layout, timeout):
    check = subprocess.run([binary, "validate", "--job", job, "--layout", layout],
                           capture_output=True, timeout=timeout)
    report = json.loads(check.stdout)
    if check.returncode and report.get("valid"):
        raise RuntimeError(check.stderr.decode(errors="replace"))
    return report


def run_arm(binary, job, seed, arm, folder, seconds):
    folder.mkdir()
    warm_path = folder / "native-layout.json"
    started = perf_counter()
    deadline = started + seconds
    # Native cancellation is cooperative. Leave both arms the same 750 ms
    # allowance to return, independently score, and serialize before the cap.
    native_seconds = seconds - 0.75 - (5 if arm == "guided" else 0)
    with (folder/"progress.jsonl").open("wb") as log:
        search = subprocess.run([binary, "sheets", "--job", job, "--seed", str(seed),
                                 "--seconds", str(native_seconds), "--output", warm_path],
                                stderr=log, stdout=subprocess.PIPE, check=True, timeout=seconds+5)
    native_finished = perf_counter() - started
    native = json.loads(search.stdout)
    warm = read(warm_path)
    report = validate(binary, job, warm_path, max(0.01, deadline - perf_counter()))
    if not report["valid"] or report["metrics"] != native["validation"]["metrics"]:
        raise RuntimeError("standalone validation disagrees with native search")
    metrics = report["metrics"]
    if metrics["placed_parts"] != metrics["requested_parts"]:
        raise RuntimeError("incomplete native layout")
    selected = warm
    selected_metrics = metrics
    stats = {}
    if arm == "guided" and metrics["sheets_used"] == 1:
        # Interpreter package imports, source geometry, every validation and
        # final selection are charged. Each arm starts in a fresh process.
        from compact import polish
        candidate_path = folder / "candidate.tmp.json"
        reports = {}

        def checked(candidate):
            remaining = deadline - perf_counter()
            if remaining < 0.06:
                return None
            write(candidate_path, candidate)
            try:
                check = validate(binary, job, candidate_path, max(0.001, deadline-perf_counter()))
            except subprocess.TimeoutExpired:
                return None
            if not check["valid"] or check["metrics"]["placed_parts"] != metrics["requested_parts"]:
                return None
            reports[id(candidate)] = check["metrics"]
            return check["metrics"]

        polish_deadline = min(deadline - 0.07, started + native_finished + 5)
        selected, stats = polish(read(job), warm, metrics["last_sheet_used_height"],
                                 checked, polish_deadline)
        if selected is not warm:
            selected_metrics = reports[id(selected)]
        candidate_path.unlink(missing_ok=True)
    result_path = folder / "layout.json"
    write(result_path, selected)
    elapsed = perf_counter() - started
    # Archival replay is outside the clock. The chosen layout was already
    # validated inside the clock, before selection.
    audit = validate(binary, job, result_path, 10)
    if not audit["valid"] or audit["metrics"] != selected_metrics:
        raise RuntimeError("replay disagrees with selected layout")
    write(folder/"validation.json", audit)
    write(folder/"native-validation.json", report)
    row = {"arm": arm, "job": job.stem, "seed": seed, "native_seconds": native_seconds,
           "wall_seconds": elapsed, "within_budget": elapsed <= seconds,
           "native_wall_seconds": native_finished, "native_material": metrics["material_area"],
           "native_height": metrics["last_sheet_used_height"], "material": selected_metrics["material_area"],
           "height": selected_metrics["last_sheet_used_height"], "offcut": selected_metrics["trailing_offcut_area"],
           "sheets": selected_metrics["sheets_used"], "parts": selected_metrics["placed_parts"],
           "cpu": psutil.Process().cpu_affinity(), "layout_sha256": digest(result_path), **stats}
    write(folder/"record.json", row)
    return row


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--binary", type=Path, default=ROOT/"target/release/nestbolt.exe")
    parser.add_argument("--cpus", type=int, nargs="+", default=[0, 2, 4, 6, 8])
    parser.add_argument("--seconds", type=float, default=60)
    parser.add_argument("--worker", nargs=4, metavar=("JOB", "SEED", "ARM", "CPU"))
    args = parser.parse_args()
    output, binary = args.output.resolve(), args.binary.resolve()
    if args.worker:
        name, seed, arm, cpu = args.worker
        psutil.Process().cpu_affinity([int(cpu)])
        job = ROOT/"benchmarks/datasets/B"/f"b-{name}-strip-sheet.json"
        run_arm(binary, job, int(seed), arm, output, args.seconds)
        return
    if len(args.cpus) != len(JOBS) or len(set(args.cpus)) != len(JOBS):
        parser.error("specify one distinct logical CPU per job")
    output.mkdir(parents=True, exist_ok=False)
    jobs = {p.stem: digest(p) for name in JOBS
            for p in [ROOT/"benchmarks/datasets/B"/f"b-{name}-strip-sheet.json"]}
    from importlib.metadata import version
    write(output/"manifest.json", {"source": subprocess.check_output(
        ["git", "-C", ROOT, "rev-parse", "HEAD"], text=True).strip(),
        "jobs": jobs, "cpus": args.cpus, "budget_seconds": args.seconds,
        "binary_sha256": digest(binary), "python": sys.version, "platform": platform.platform(),
        "packages": {p: version(p) for p in ("numpy", "scipy", "shapely", "psutil")},
        "scripts": {p.name: digest(p) for p in (HERE/"compact.py", HERE/"compare.py")}})
    env = dict(os.environ, OPENBLAS_NUM_THREADS="1", OMP_NUM_THREADS="1", MKL_NUM_THREADS="1")

    def trial(item):
        index, job = item
        arms = ["baseline", "guided"]
        if (index + seed) % 2:
            arms.reverse()
        arm = arms[period]
        target = output / f"{job}-s{seed}-{arm}"
        subprocess.run([sys.executable, __file__, target, "--binary", binary,
                        "--seconds", str(args.seconds), "--worker", job, str(seed), arm,
                        str(args.cpus[index])], env=env, check=True)
        return read(target/"record.json")

    rows = []
    with ThreadPoolExecutor(max_workers=len(JOBS)) as pool:
        for seed in (0, 1, 2):
            for period in (0, 1):
                batch = list(pool.map(trial, enumerate(JOBS)))
                rows.extend(batch)
                write(output/"records.json", rows)
                print(f"Seed {seed}, period {period+1}: {len(rows)} arms saved", flush=True)


if __name__ == "__main__":
    main()
