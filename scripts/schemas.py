"""Generate/check the JSON Schemas from the actual Rust model."""
import argparse
import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    # check.py's release tests, just before, compile these packages together. Checking with the same set and
    # profile reuses their work; core on its own has other dependency features and compiles the engine again.
    # Regenerating uses dev builds, which are incremental after an edit.
    profile = ["--release"] if args.check else []
    messages = subprocess.check_output(["cargo", "build", "--quiet", *profile, "--locked", "-p", "nestbolt-cli",
        "-p", "nestbolt-core", "-p", "nestbolt-validator", "--example", "schemas", "--example", "public_schemas",
        "--message-format=json-render-diagnostics"], cwd=ROOT, text=True, encoding="utf-8")
    built = {message["target"]["name"]: message["executable"] for message in map(json.loads, messages.splitlines())
        if message.get("executable")}
    schemas = {}
    for example in ["schemas", "public_schemas"]:
        schemas.update(json.loads(subprocess.check_output([built[example]], text=True, encoding="utf-8")))
    for filename, schema in schemas.items():
        text = json.dumps(schema, indent=2, ensure_ascii=False) + "\n"
        path = ROOT / "schemas" / filename
        if args.check:
            if not path.exists() or path.read_text(encoding="utf-8") != text:
                raise SystemExit(f"Schema is stale: {filename}; run python scripts/schemas.py")
        else:
            path.write_text(text, encoding="utf-8", newline="\n")
    print("Schemas match the Rust model." if args.check else "Generated schemas.")


if __name__ == "__main__":
    main()
