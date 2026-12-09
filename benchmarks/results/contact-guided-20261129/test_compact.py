"""A legal side-by-side placement requires changing a positive-pressure contact."""
from pathlib import Path
from tempfile import TemporaryDirectory
from time import perf_counter
import unittest

from compact import polish
from compare import ROOT, validate, write


class StackedParts(unittest.TestCase):
    def test_moves_the_load_bearing_parts(self):
        part = {"id": "tile", "quantity": 3, "allow_mirror": False, "priority": 1,
                "rotations": {"kind": "list", "degrees": [0]},
                "geometry": [{"outer": [[0, 0], [8, 0], [8, 10], [0, 10], [0, 0]], "holes": []}]}
        stock = {"id": "stock", "width": 100, "height": 100, "count": 1,
                 "margins": dict.fromkeys(("left", "right", "bottom", "top"), 0),
                 "outline": [], "defects": []}
        job = {"version": 1, "units": "unitless", "name": "stack", "mode": "all",
               "clearance": 0, "edge_clearance": 0, "parts": [part], "stocks": [stock]}
        layout = {"version": 1, "units": "unitless", "sheets": [{"id": "s", "stock_id": "stock"}],
                  "placements": [{"part_id": "tile", "copy_index": i, "sheet_id": "s",
                                  "transform": {"rotation_radians": 0, "mirrored": False,
                                                "translation": xy}}
                                 for i, xy in enumerate([[45, 0], [45, 10], [0, 0]])]}
        with TemporaryDirectory() as temp:
            directory = Path(temp)
            job_path, layout_path = directory/"job.json", directory/"layout.json"
            write(job_path, job)

            def checked(candidate):
                write(layout_path, candidate)
                report = validate(ROOT/"target/release/nestbolt.exe", job_path, layout_path, 5)
                self.assertTrue(report["valid"])
                return report["metrics"]

            height = checked(layout)["last_sheet_used_height"]
            best, stats = polish(job, layout, height, checked, perf_counter()+5)
            self.assertEqual(stats["slide_height"], 20)
            self.assertEqual({p["copy"] for p in stats["selected_parts"][0]}, {0, 1})
            self.assertEqual(checked(best)["last_sheet_used_height"], 10)
            self.assertGreaterEqual(stats["validated_guided_gains"], 1)
            rejected, _ = polish(job, layout, height, lambda _: None, perf_counter()+5)
            self.assertIs(rejected, layout)


if __name__ == "__main__":
    unittest.main()
