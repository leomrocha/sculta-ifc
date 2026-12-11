#!/usr/bin/env python3
"""Stage an IFC add-on build that never edits a pinned Sculta checkout."""

import argparse
import json
from pathlib import Path
import shutil
import subprocess

BASE = "00e82449f6bc806a746f0d839e329c84250fed1c"
ADDON = Path(__file__).resolve().parents[1]


def git(directory, *args):
    return subprocess.check_output(["git", "-C", str(directory), *args], text=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", required=True, type=Path, help="existing pristine Sculta checkout")
    parser.add_argument("--out", required=True, type=Path, help="new directory outside the base checkout")
    args = parser.parse_args()
    base = args.base.resolve(strict=True)
    out = args.out.resolve()
    if out == base or out.is_relative_to(base):
        parser.error("--out must be outside the Sculta checkout")
    head = git(base, "rev-parse", "HEAD").strip()
    if head != BASE:
        parser.error(f"Sculta base is {head}; this checkpoint is bound to {BASE}")
    if git(base, "status", "--porcelain", "--untracked-files=no").strip():
        parser.error("Sculta base has tracked changes; use an unchanged checkout")
    if out.exists():
        parser.error("--out already exists")
    for package in ("sculta-core", "sculta-lang"):
        if not (base / "crates" / package / "Cargo.toml").is_file():
            parser.error(f"no crate manifest for {package} in the Sculta checkout")
    out.mkdir(parents=True)
    ignore = shutil.ignore_patterns(
        "__pycache__", ".venv", ".uv-cache", "fixtures-final*", "annotations*", "qualification-*"
    )
    for name in ("src", "schema", "tests", "tools"):
        if (ADDON / name).is_dir():
            shutil.copytree(ADDON / name, out / name, ignore=ignore)
    for path in ADDON.glob("*.md"):
        shutil.copy2(path, out / path.name)
    # Keep the existing dependency selection even when an already-locked
    # release is yanked. Cargo prunes this copy to the add-on dependency graph.
    shutil.copyfile(base / "Cargo.lock", out / "Cargo.lock")
    core = json.dumps(str(base / "crates/sculta-core"))
    lang = json.dumps(str(base / "crates/sculta-lang"))
    (out / "Cargo.toml").write_text(
        f'''[workspace]
resolver = "2"

[package]
name = "sculta-ifc"
version = "0.1.0"
edition = "2021"
rust-version = "1.82"
license = "GPL-3.0-or-later"
description = "IFC 4.3.2.0 export of a whole Sculta scene"

[dependencies]
sculta-core = {{ path = {core} }}
sculta-lang = {{ path = {lang} }}
serde = {{ version = "1.0", features = ["derive"] }}
serde_json = {{ version = "1.0", features = ["raw_value"] }}

[profile.release]
opt-level = 3
lto = "thin"
codegen-units = 1
strip = "symbols"
''',
        encoding="utf-8",
    )
    print(f"IFC source staged at {out}")
    print(f"Sculta base unchanged: {head}")


if __name__ == "__main__":
    main()
