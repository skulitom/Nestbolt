"""Check the public LaserNest order without a LaserNest build or network access."""

import json
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


class RoverOrder(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        root = Path(temp.name)
        self.program = root / "examples/rover-order/prepare.py"
        self.program.parent.mkdir(parents=True)
        shutil.copyfile(ROOT / "examples/rover-order/prepare.py", self.program)
        self.out = root / "Nine plates"
        shop = Path("benchmarks/datasets/shop")
        manifest = shop / "sources.lock.json"
        (root / shop).mkdir(parents=True)
        shutil.copyfile(ROOT / manifest, root / manifest)
        sources = json.loads((root / manifest).read_bytes())["sources"]
        rover = next(
            s for s in sources if s["repository"] == "nasa-jpl/open-source-rover"
        )
        self.files = {}
        for record in rover["files"]:
            path = shop / record["path"]
            (root / path).parent.mkdir(exist_ok=True, parents=True)
            shutil.copyfile(ROOT / path, root / path)
            self.files[Path(record["upstream_path"]).stem] = root / path

    def prepare(self):
        return subprocess.run(
            [sys.executable, self.program, self.out], capture_output=True, text=True
        )

    def test_only_cut_layer_tags_change(self):
        before = {k: p.read_bytes() for k, p in self.files.items()}
        result = self.prepare()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(len(list(self.out.iterdir())), 7)
        for i, name in enumerate(sorted(before), start=1):
            copies = 2 if name in ("gap_slat", "side_plate") else 1
            path = self.out / f"R{i:02d}_{name}_3mm_Acrylic_{copies}stk.dxf"
            self.assertEqual(self.files[name].read_bytes(), before[name])
            old = before[name].splitlines(keepends=True)
            new = path.read_bytes().splitlines(keepends=True)
            self.assertEqual(len(old), len(new))
            changed = [j for j in range(len(old)) if old[j] != new[j]]
            self.assertTrue(changed)
            for j in changed:
                self.assertEqual(old[j - 1].strip(), b"8")
                self.assertRegex(old[j].strip(), rb"^Sketch[0-9]*$")
                self.assertEqual(new[j], old[j].replace(old[j].strip(), b"0"))

    def test_changed_input_leaves_no_partial_order(self):
        self.files["top_rear"].write_bytes(b"changed drawing")
        result = self.prepare()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("checksum mismatch", result.stderr)
        self.assertFalse(self.out.exists())

    def test_existing_order_is_untouched(self):
        self.out.mkdir()
        saved = self.out / "R01_back_plate_standoff_3mm_Acrylic_1stk.dxf"
        saved.write_bytes(b"existing part")
        self.assertNotEqual(self.prepare().returncode, 0)
        self.assertEqual(list(self.out.iterdir()), [saved])
        self.assertEqual(saved.read_bytes(), b"existing part")


if __name__ == "__main__":
    unittest.main()
