#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Checks the links in the Markdown files of a repository: every relative link leads to a file of the repository, and
an anchor to a heading. A link to a file on GitHub is checked too when it leads into this repository or into a
submodule. Other addresses are not opened."""
from pathlib import Path
import re
import subprocess
import sys
from urllib.parse import unquote

GITHUB = "https://github.com/mujson/"


def git(root, *words):
    return subprocess.run(["git", "-C", str(root), *words], check=True, stdout=subprocess.PIPE, text=True).stdout


def lines(text):
    """The lines outside blocks of code, with their numbers."""
    fenced = False
    for number, line in enumerate(text.split("\n"), 1):
        if line.lstrip().startswith("```"):
            fenced = not fenced
        elif not fenced:
            yield number, line


def anchors_in_order(path):
    """The anchors that GitHub gives the headings of a file, in their order. Letters of every script stay."""
    found, seen = [], {}
    for _, line in lines(path.read_text(encoding="utf-8")):
        if heading := re.match(r"#{1,6} (.*)", line):
            text = re.sub(r"\[([^\]]*)\]\([^)]*\)", r"\1", heading[1]).lower()
            anchor = "".join(c for c in text if c.isalnum() or c in " -_").strip().replace(" ", "-")
            count = seen[anchor] = seen.get(anchor, -1) + 1
            found.append(f"{anchor}-{count}" if count else anchor)
    return found


class Repository:
    def __init__(self, root):
        self.root = root
        self.files = {root / name for name in git(root, "ls-files", "-z").split("\0")[:-1]}
        self.paths = self.files | {parent for path in self.files for parent in path.parents if root in (parent, *parent.parents)}

    def wrong(self, path, anchor):
        """What is wrong with a link to a path of the repository, or None."""
        if path not in self.paths:
            return f"no {path.relative_to(self.root) if path.is_relative_to(self.root) else path} in the repository"
        if anchor and path.suffix == ".md" and unquote(anchor) not in anchors_in_order(path):
            return f"no heading #{anchor}"
        return None


def main():
    root = Path(__file__).resolve().parents[1]
    here = Repository(root)
    known = {}
    modules = root / ".gitmodules"
    known["mujson-rs" if modules.exists() else "spec"] = here
    for path in re.findall(r"path = (\S+)", modules.read_text()) if modules.exists() else ():
        if any((root / path).iterdir()):
            known[path] = Repository(root / path)
    count, errors = 0, []
    for path in sorted(here.files):
        if path.suffix != ".md":
            continue
        for number, line in lines(path.read_text(encoding="utf-8")):
            for target in re.findall(r"\]\(<?([^)\s>]*)>?\)", re.sub(r"`[^`]*`", "", line)):
                address, _, anchor = target.partition("#")
                if address.startswith(GITHUB):
                    name, _, rest = address.removeprefix(GITHUB).partition("/")
                    file = re.fullmatch(r"(?:(?:blob|tree)/main/(.*))?", rest)
                    if name not in known or not file:
                        continue
                    wrong = known[name].wrong(known[name].root / (file[1] or ("README.md" if anchor else "")), anchor)
                elif re.match(r"[a-z]+:", address):
                    continue
                else:
                    wrong = here.wrong((path.parent / address).resolve() if address else path, anchor)
                count += 1
                if wrong:
                    errors.append(f"{path.relative_to(root)}:{number}: {target}: {wrong}")
    print(f"{count} links in {root.name}")
    sys.exit("\n".join(errors) or 0)


if __name__ == "__main__":
    main()
