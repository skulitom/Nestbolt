"""Replay the archived layouts, emit paired scores and check the wall-clock cap."""
import argparse
import csv
from hashlib import sha256
import json
from pathlib import Path
from statistics import median
import subprocess
from tempfile import TemporaryDirectory
from zipfile import ZipFile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]


def saving(before, after):
    return 100 * (before - after) / before


def audited_rows(archive, binary):
    manifest = json.loads(archive.read("manifest.json"))
    replay_digest = sha256(binary.read_bytes()).hexdigest()
    if replay_digest != manifest["binary_sha256"]:
        print(f"Replaying with binary {replay_digest}, measured {manifest['binary_sha256']}")
    for job_name, checksum in manifest["jobs"].items():
        job = ROOT/"benchmarks/datasets/B"/f"{job_name}.json"
        assert sha256(job.read_bytes()).hexdigest() == checksum, job_name
        short = job_name.removeprefix("b-").removesuffix("-strip-sheet")
        width = json.loads(job.read_bytes())["stocks"][0]["width"]
        for seed in (0, 1, 2):
            records = []
            for arm in ("baseline", "guided"):
                prefix = f"{short}-s{seed}-{arm}/"
                row = json.loads(archive.read(prefix+"record.json"))
                assert (row["job"], row["seed"], row["arm"]) == (job_name, seed, arm)
                for name, key in [("layout.json", "material"), ("native-layout.json", "native_material")]:
                    data = archive.read(prefix+name)
                    if name == "layout.json":
                        assert sha256(data).hexdigest() == row["layout_sha256"]
                    with TemporaryDirectory() as directory:
                        path = Path(directory)/name
                        path.write_bytes(data)
                        check = subprocess.run([binary, "validate", "--job", job, "--layout", path],
                                               check=True, capture_output=True)
                    report = json.loads(check.stdout)
                    metrics = report["metrics"]
                    assert report["valid"] and metrics["requested_parts"] == metrics["placed_parts"]
                    assert metrics["material_area"] == row[key]
                assert row["within_budget"] and row["wall_seconds"] <= manifest["budget_seconds"], prefix
                records.append(row)
            base, exp = records
            assert base["cpu"] == exp["cpu"]
            slide = (width * exp["slide_height"] if "slide_height" in exp else exp["native_material"])
            yield {"job": short, "seed": seed, "baseline_area": base["material"],
                   "short_search_area": exp["native_material"], "slide_area": slide,
                   "guided_area": exp["material"], "area_saved": base["material"]-exp["material"],
                   "saved_percent": saving(base["material"], exp["material"]),
                   "slide_saved_percent": saving(exp["native_material"], slide),
                   "guided_beyond_slide_percent": saving(slide, exp["material"]),
                   "guided_trials": exp.get("guided_trials", 0),
                   "accepted_guided_moves": exp.get("validated_guided_gains", 0),
                   "baseline_sheets": base["sheets"], "guided_sheets": exp["sheets"],
                   "baseline_wall_s": base["wall_seconds"], "guided_wall_s": exp["wall_seconds"]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--archive", type=Path, default=HERE/"receipts.zip")
    parser.add_argument("--binary", type=Path, default=ROOT/"target/release/nestbolt.exe")
    parser.add_argument("--csv", type=Path)
    args = parser.parse_args()
    with ZipFile(args.archive) as z:
        rows = list(audited_rows(z, args.binary.resolve()))
    if args.csv:
        with args.csv.open("w", encoding="utf-8", newline="") as stream:
            out = csv.DictWriter(stream, fieldnames=rows[0].keys(), lineterminator="\n")
            out.writeheader()
            out.writerows(rows)
    group_savings = []
    for name in dict.fromkeys(row["job"] for row in rows):
        group = [r for r in rows if r["job"] == name]
        before = median(r["baseline_area"] for r in group)
        after = median(r["guided_area"] for r in group)
        change = saving(before, after)
        group_savings.append(change)
        print(f"{name:8} {before:15.6f} {after:15.6f} {change:+9.5f}%")
    print(f"Median of job-level savings: {median(group_savings):+.5f}%")
    wins = sum(r["saved_percent"] > 0.0001 for r in rows)
    losses = sum(r["saved_percent"] < -0.0001 for r in rows)
    print(f"Paired wins/ties/losses: {wins}/{len(rows)-wins-losses}/{losses}")
    for key in ("saved_percent", "slide_saved_percent", "guided_beyond_slide_percent"):
        values = [r[key] for r in rows]
        print(f"{key}: median {median(values):.6f}, range {min(values):.6f} to {max(values):.6f}")
    print("Changing contacts improved", sum(r["accepted_guided_moves"] > 0 for r in rows),
          "of", len(rows), "starts")


if __name__ == "__main__":
    main()
