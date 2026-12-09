"""Estimate whether changing a single selected contact pair can lower the roof."""
import argparse
import csv
import json
from pathlib import Path
from time import perf_counter
from zipfile import ZipFile

import numpy as np

from compact import Model
from compare import ROOT


def diagnose(job, layout):
    model = Model(job, layout)
    contacts = model.contacts
    faces = np.array([np.argmax(c.gaps) for c in contacts], dtype=np.int32)
    baseline = model.solve(faces, perf_counter()+30)
    rank, _ = model.alternatives(faces, baseline)
    selected = {(p["part"], p["copy"]) for p in rank}
    ids = [(p["part_id"], p["copy_index"]) for p in model.placements]
    pressures = -baseline.ineqlin.marginals[model.n:]
    pairs = {(c.i, c.j) for c, pressure in zip(contacts, pressures, strict=True)
             if pressure > 1e-8 and (ids[c.i] in selected or ids[c.j] in selected)}
    best_bound = baseline.fun
    for pair in sorted(pairs):
        # Each trial in the timed prototype changes only this physical pair's
        # separating faces. Dropping all its constraints gives it at least as
        # much freedom as any such change. These are bounds, never scored layouts.
        keep = np.array([(c.i, c.j) != pair for c in contacts])
        model.contacts = [c for c, use in zip(contacts, keep, strict=True) if use]
        relaxed = model.solve(faces[keep], perf_counter()+30)
        if relaxed is None:
            raise RuntimeError("Failed to solve a relaxation of a feasible slide")
        best_bound = min(best_bound, relaxed.fun)
    return len(pairs), baseline.fun, best_bound


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("csv", type=Path)
    args = parser.parse_args()
    with ZipFile(args.archive) as archive, args.csv.open("w", newline="", encoding="utf-8") as out:
        writer = csv.writer(out, lineterminator="\n")
        writer.writerow(["job", "seed", "eligible_pairs", "slide_lp_height",
                         "best_relaxed_height", "optimistic_saving_percent"])
        for name in sorted(archive.namelist()):
            if not name.endswith("-guided/record.json"):
                continue
            row = json.loads(archive.read(name))
            if not row.get("selected_parts"):
                continue
            job = json.loads((ROOT/"benchmarks/datasets/B"/f"{row['job']}.json").read_bytes())
            layout = json.loads(archive.read(name.replace("record.json", "native-layout.json")))
            count, height, bound = diagnose(job, layout)
            writer.writerow([row["job"], row["seed"], count, height, bound, 100*(height-bound)/height])


if __name__ == "__main__":
    main()
