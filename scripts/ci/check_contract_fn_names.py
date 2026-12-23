#!/usr/bin/env python3
"""Fail if a Soroban contract entry point has a name longer than 32 characters.

Soroban encodes exported function names as `Symbol`s, which are limited to 32
characters. A longer name compiles natively (so `cargo test` passes) but the
contract cannot be built or invoked on-chain.

An entry point is:
  * a `pub fn` inside an inherent `#[contractimpl] impl Contract { ... }` block, or
  * any `fn` inside a trait `#[contractimpl] impl Trait for Contract { ... }` block.

Usage: check_contract_fn_names.py [ROOT ...]
Defaults to the two contract workspaces in this repository.
"""

import os
import re
import sys

MAX_LEN = 32
DEFAULT_ROOTS = ["lifebank-soroban/contracts", "contracts/src"]
SKIP_DIRS = {"target", "fuzz", "node_modules", ".git"}

PUB_FN_RE = re.compile(r"\bpub\s+fn\s+([A-Za-z_][A-Za-z0-9_]*)")
ANY_FN_RE = re.compile(r"\bfn\s+([A-Za-z_][A-Za-z0-9_]*)")
TRAIT_IMPL_RE = re.compile(r"\bimpl\b[^{]*\bfor\b")


def strip_code(text):
    """Blank out comments, string and char literals, keeping line structure."""
    out = []
    i, n = 0, len(text)
    while i < n:
        c = text[i]
        nxt = text[i + 1] if i + 1 < n else ""
        if c == "/" and nxt == "/":
            while i < n and text[i] != "\n":
                i += 1
        elif c == "/" and nxt == "*":
            depth = 1
            i += 2
            while i < n and depth:
                if text.startswith("/*", i):
                    depth += 1
                    i += 2
                elif text.startswith("*/", i):
                    depth -= 1
                    i += 2
                else:
                    if text[i] == "\n":
                        out.append("\n")
                    i += 1
        elif c == '"':
            i += 1
            while i < n and text[i] != '"':
                if text[i] == "\\":
                    i += 1
                elif text[i] == "\n":
                    out.append("\n")
                i += 1
            i += 1
            out.append('""')
        elif c == "'" and re.match(r"'(\\.|[^\\'])'", text[i:i + 4]):
            m = re.match(r"'(\\.|[^\\'])'", text[i:i + 4])
            i += len(m.group(0))
            out.append("' '")
        else:
            out.append(c)
            i += 1
    return "".join(out)


def find_violations(path):
    with open(path, encoding="utf-8") as f:
        code = strip_code(f.read())

    violations = []
    for attr in re.finditer(r"#\[\s*contractimpl\b[^\]]*\]", code):
        brace = code.find("{", attr.end())
        if brace == -1:
            continue
        header = code[attr.end():brace]
        is_trait_impl = bool(TRAIT_IMPL_RE.search(header))

        depth, j = 0, brace
        while j < len(code):
            if code[j] == "{":
                depth += 1
            elif code[j] == "}":
                depth -= 1
                if depth == 0:
                    break
            j += 1
        body = code[brace:j]
        body_start_line = code.count("\n", 0, brace) + 1

        fn_re = ANY_FN_RE if is_trait_impl else PUB_FN_RE
        for m in fn_re.finditer(body):
            name = m.group(1)
            if len(name) > MAX_LEN:
                line = body_start_line + body.count("\n", 0, m.start())
                violations.append((path, line, name))
    return violations


def main(argv):
    roots = argv[1:] or DEFAULT_ROOTS
    violations = []
    for root in roots:
        for dirpath, dirnames, filenames in os.walk(root):
            dirnames[:] = [d for d in dirnames if d not in SKIP_DIRS]
            for name in sorted(filenames):
                if name.endswith(".rs"):
                    violations.extend(find_violations(os.path.join(dirpath, name)))

    for path, line, name in violations:
        print(
            f"::error file={path},line={line}::contract function `{name}` is "
            f"{len(name)} characters; Soroban limits exported names to {MAX_LEN}"
        )

    if violations:
        print(f"{len(violations)} contract function name(s) exceed {MAX_LEN} characters")
        return 1
    print(f"All contract function names are at most {MAX_LEN} characters")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
