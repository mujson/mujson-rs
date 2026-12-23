#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Packs the programs for one platform into dist/, with the licences of all they contain.

    python .github/archive.py TARGET NAME

TARGET is the target of the build, NAME the platform in the name of the archive. Each program must run on this
computer and print its version, and the two must import and check an example. In a build for a tag, the tag must be that version. Needs only Python 3.11 and
cargo."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[1]
PROGRAMS = ("mujson-check", "mujson-import")


def libraries(target):
    """The packages that the programs contain, from this repository or not."""
    command = ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", target]
    found = json.loads(subprocess.run(command, cwd=ROOT, check=True, capture_output=True).stdout)
    packages = {package["id"]: package for package in found["packages"]}
    edges = {node["id"]: [edge["pkg"] for edge in node["deps"] if any(kind["kind"] is None for kind in edge["dep_kinds"])]
             for node in found["resolve"]["nodes"]}
    todo = [key for key, package in packages.items() if package["name"] in PROGRAMS]
    seen = set()
    while todo:
        key = todo.pop()
        if key not in seen:
            seen.add(key)
            todo += edges[key]
    return sorted((packages[key] for key in seen), key=lambda package: (package["name"], package["version"]))


def licences(target):
    """The licences of the libraries of others."""
    parts = []
    for package in libraries(target):
        if package["source"] is None:
            continue
        folder = Path(package["manifest_path"]).parent
        texts = [path for path in sorted(folder.iterdir()) if path.is_file() and path.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE"))]
        if not texts and "Apache-2.0" not in package["license"]:
            sys.exit(f'{package["name"]} {package["version"]} has no text of its licence')
        parts.append(f'{"=" * 80}\n{package["name"]} {package["version"]}: {package["license"]}\n'
                     f'{package["repository"] or ""}\nby {", ".join(package["authors"]) or "its authors"}\n')
        if not texts:
            parts.append("Used under the Apache License, Version 2.0; LICENSE-APACHE has the text.\n")
        parts += [f'{"-" * 80}\n{path.read_text(encoding="utf-8", errors="replace").strip()}\n' for path in texts]
    parts.append(f'{"=" * 80}\nThe names of the glyphs of SMuFL, and values of the font Bravura\n')
    parts += [f'{"-" * 80}\n{(ROOT / "crates/mujson-core/third-party" / name).read_text(encoding="utf-8").strip()}\n' for name in ("SMUFL-LICENSE.md", "OFL.txt")]
    return "The programs contain these libraries and data, and the standard library of Rust (THIRD-PARTY-RUST.html).\n\n" + "\n".join(parts)


def version():
    """The one version of all crates, which is also that of the tag."""
    found = {tomllib.loads(path.read_text(encoding="utf-8"))["package"]["version"] for path in (ROOT / "crates").glob("*/Cargo.toml")}
    if len(found) != 1:
        sys.exit(f"the crates have several versions: {sorted(found)}")
    result = found.pop()
    if os.environ.get("GITHUB_REF_TYPE") == "tag" and os.environ["GITHUB_REF_NAME"] != f"v{result}":
        sys.exit(f"the tag {os.environ['GITHUB_REF_NAME']} is not v{result}")
    return result


def attempt(file, program, number):
    """Runs the program, which must say the version."""
    said = subprocess.run([file, "--version"], check=True, capture_output=True, text=True).stdout.strip()
    print(said)
    if not said.startswith(f"{program} {number} "):
        sys.exit(f"this is not {program} {number}")


def example(importer, checker):
    """Imports the example with the one program and checks the result with the other."""
    with tempfile.TemporaryDirectory() as folder:
        score = Path(folder) / "scale.mujson"
        subprocess.run([importer, ROOT / "crates/mujson-import/examples/data/scale.musicxml", "-o", score], check=True)
        said = subprocess.run([checker, "check", score], check=True, capture_output=True, text=True).stdout.strip()
    if said != "canonical":
        sys.exit(f"the example is not canonical: {said}")


def main():
    target, name = sys.argv[1:]
    windows = "windows" in target
    number = version()
    dist = ROOT / "dist"
    folder = dist / f"mujson-{number}-{name}"
    shutil.rmtree(dist, ignore_errors=True)
    folder.mkdir(parents=True)
    for program in PROGRAMS:
        file = program + (".exe" if windows else "")
        shutil.copy2(ROOT / "target" / target / "release" / file, folder / file)
        attempt(folder / file, program, number)
        shutil.copy(ROOT / "crates" / program / "README.md", folder / f"{program}.md")
    example(*(folder / (program + (".exe" if windows else "")) for program in reversed(PROGRAMS)))
    for file in ("LICENSE-MIT", "LICENSE-APACHE"):
        shutil.copy(ROOT / file, folder)
    (folder / "THIRD-PARTY.txt").write_text(licences(target), encoding="utf-8")
    rust = subprocess.run(["rustc", "--print", "sysroot"], cwd=ROOT, check=True, capture_output=True, text=True).stdout.strip()
    shutil.copy(Path(rust) / "share/doc/rust/COPYRIGHT-library.html", folder / "THIRD-PARTY-RUST.html")
    archive = shutil.make_archive(str(folder), "zip" if windows else "gztar", dist, folder.name)
    shutil.rmtree(folder)
    print(archive)


if __name__ == "__main__":
    main()
