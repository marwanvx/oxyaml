"""Update the pinned wheel version and the README's example revision."""

import argparse
from pathlib import Path
import re


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("version", help="stable PyPI version, such as 0.1.0")
    args = parser.parse_args()
    if not re.fullmatch(r"(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}", args.version):
        parser.error("version must be MAJOR.MINOR.PATCH")

    root = Path(__file__).resolve().parent
    files = [
        (root / ".pre-commit-hooks.yaml", r"(^ +-[ ]+oxyaml==)[0-9.]+$"),
        (root / "README.md", r"(^ +rev: v)[0-9.]+$"),
    ]
    updates = []
    for path, pattern in files:
        updated, count = re.subn(
            pattern, rf"\g<1>{args.version}", path.read_text(encoding="utf-8"), flags=re.MULTILINE
        )
        if count != 1:
            parser.error(f"expected one version pin in {path.name}, found {count}")
        updates.append((path, updated))

    for path, updated in updates:
        path.write_text(updated, encoding="utf-8")


if __name__ == "__main__":
    main()
