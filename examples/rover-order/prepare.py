"""Prepare copies of the seven pinned JPL body plate DXFs for LaserNest v0.2.0."""

import argparse
import hashlib
import json
import re
from collections import Counter
from pathlib import Path

SHOP = Path(__file__).resolve().parents[2] / "benchmarks/datasets/shop"
REVISION = "0bea824015778922d4d7e373fbf56a112efea46d"
QUANTITIES = {
    "back_plate_standoff": 1,
    "bottom_plate": 1,
    "front_plate_standoff": 1,
    "gap_slat": 2,
    "side_plate": 2,
    "top_front": 1,
    "top_rear": 1,
}


def cut_layer(data):
    """Change only entity layer values in these known ASCII DXFs."""
    lines = data.splitlines(keepends=True)
    inside = False
    previous = None
    counts = Counter()
    layers = []
    for i in range(0, len(lines), 2):
        code, value = int(lines[i]), lines[i + 1].strip()
        if previous == (0, b"SECTION") and (code, value) == (2, b"ENTITIES"):
            inside = True
        elif inside and code == 0:
            if value == b"ENDSEC":
                inside = False
            else:
                counts[value] += 1
        elif inside and code == 8:
            if not re.fullmatch(rb"Sketch[0-9]*", value):
                raise ValueError("Unexpected layer in the rover drawings")
            layers.append(value)
            lines[i + 1] = lines[i + 1].replace(value, b"0", 1)
        previous = code, value
    if inside or len(set(layers)) != 1 or len(layers) != sum(counts.values()):
        raise ValueError("Expected one cut layer and a layer tag on every entity")
    return b"".join(lines), counts


def prepare(output):
    manifest = json.loads((SHOP / "sources.lock.json").read_bytes())
    matches = [
        s
        for s in manifest["sources"]
        if s["repository"] == "nasa-jpl/open-source-rover" and s["revision"] == REVISION
    ]
    if len(matches) != 1:
        raise ValueError(f"Expected JPL rover revision {REVISION}")
    files = matches[0]["files"]
    records = {Path(f["upstream_path"]).stem: f for f in files}
    if len(files) != len(QUANTITIES) or records.keys() != QUANTITIES.keys():
        raise ValueError("Expected the seven JPL body drawings")

    # Verify the complete input before creating the order directory.
    prepared = {}
    total = Counter()
    for index, (part, quantity) in enumerate(QUANTITIES.items(), start=1):
        record = records[part]
        original = (SHOP / record["path"]).read_bytes()
        if hashlib.sha256(original).hexdigest() != record["sha256"]:
            raise ValueError(f"Source checksum mismatch for {part}")
        converted, counts = cut_layer(original)
        name = f"R{index:02d}_{part}_3mm_Acrylic_{quantity}stk.dxf"
        prepared[name] = converted
        total.update({kind: n * quantity for kind, n in counts.items()})
    if total != {b"LINE": 170, b"ARC": 59, b"CIRCLE": 65}:
        raise ValueError("Unexpected entity counts for the nine plates")

    output.mkdir()
    for name, contents in prepared.items():
        with (output / name).open("xb") as f:
            f.write(contents)
    print("Prepared 7 DXFs for 9 pieces with 170 lines, 59 arcs and 65 circles.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "output", type=Path, help="New directory for the prepared copies"
    )
    args = parser.parse_args()
    try:
        prepare(args.output)
    except FileExistsError:
        parser.error("Choose a new directory. Existing orders are left untouched.")
    except (OSError, ValueError, KeyError) as error:
        parser.error(str(error))
