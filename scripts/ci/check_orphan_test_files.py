#!/usr/bin/env python3
"""Fail if a Rust test file under a crate's `src/` is never declared as a module.

A file such as `src/test_foo.rs` is only compiled when some sibling module
declares `mod test_foo;` (or points at it with `#[path = "test_foo.rs"]`).
Without that, its tests silently never run and its compile errors go unnoticed.

Test files are `test.rs`, `tests.rs`, `test_*.rs` and `*_test.rs` / `*_tests.rs`.
Files in a crate's top-level `tests/` directory are compiled by Cargo
automatically and are not checked.

Files listed in `orphan_test_allowlist.txt` (next to this script) are known
orphans that predate this check; they are reported as warnings so that new
orphans fail the build while the old ones are fixed. Remove an entry once the
file is wired in or deleted.

Usage: check_orphan_test_files.py [ROOT ...]
Defaults to the two contract workspaces in this repository.
"""

import os
import re
import sys

DEFAULT_ROOTS = ["lifebank-soroban/contracts", "contracts/src"]
SKIP_DIRS = {"target", "node_modules", ".git"}
TEST_FILE_RE = re.compile(r"^(tests?|test_.+|.+_tests?)\.rs$")
ALLOWLIST_FILE = os.path.join(os.path.dirname(os.path.abspath(__file__)), "orphan_test_allowlist.txt")


def load_allowlist():
    if not os.path.isfile(ALLOWLIST_FILE):
        return set()
    with open(ALLOWLIST_FILE, encoding="utf-8") as f:
        return {
            os.path.normpath(line.split("#", 1)[0].strip())
            for line in f
            if line.split("#", 1)[0].strip()
        }


def is_under_src(path):
    parts = os.path.normpath(path).split(os.sep)
    return "src" in parts


def declared_modules(directory, parent_module_file):
    """Collect `mod name;` and `#[path = "..."]` targets visible from `directory`."""
    names, paths = set(), set()
    candidates = [
        os.path.join(directory, f) for f in os.listdir(directory) if f.endswith(".rs")
    ]
    if parent_module_file and os.path.isfile(parent_module_file):
        candidates.append(parent_module_file)
    for file in candidates:
        with open(file, encoding="utf-8") as f:
            text = f.read()
        names.update(re.findall(r"\bmod\s+([A-Za-z_][A-Za-z0-9_]*)\s*;", text))
        for target in re.findall(r'#\[\s*path\s*=\s*"([^"]+)"\s*\]', text):
            paths.add(os.path.basename(target))
    return names, paths


def main(argv):
    roots = argv[1:] or DEFAULT_ROOTS
    orphans = []
    for root in roots:
        for dirpath, dirnames, filenames in os.walk(root):
            dirnames[:] = [d for d in dirnames if d not in SKIP_DIRS]
            if not is_under_src(dirpath):
                continue
            test_files = [f for f in sorted(filenames) if TEST_FILE_RE.match(f)]
            if not test_files:
                continue
            # A module `foo` living in `foo/` may also be declared from `../foo.rs`.
            parent_module_file = dirpath.rstrip(os.sep) + ".rs"
            names, paths = declared_modules(dirpath, parent_module_file)
            for f in test_files:
                stem = f[:-3]
                if stem not in names and f not in paths:
                    orphans.append(os.path.join(dirpath, f))

    allowlist = load_allowlist()
    failures = 0
    for path in orphans:
        allowed = os.path.normpath(path) in allowlist
        level = "warning" if allowed else "error"
        failures += 0 if allowed else 1
        print(
            f"::{level} file={path}::test file is not declared as a module "
            f"(add `#[cfg(test)] mod {os.path.basename(path)[:-3]};`) or delete it"
        )

    if failures:
        print(f"{failures} orphan test file(s) found")
        return 1
    print("No new orphan test files found")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
