"""Cargo profile names for the bench tools: `release` for published numbers, `fast` for everyday builds.

`describe("fast")` reads the workspace Cargo.toml so a report says which codegen its binary had
(see runs/README.md "Build profiles").
"""
import os
import re

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))


def _keys(text, name):
    m = re.search(rf"^\[profile\.{re.escape(name)}\]\n(.*?)(?:^\[|\Z)", text, re.S | re.M)
    return dict(re.findall(r'^([\w-]+)\s*=\s*"?([^"\n#]+?)"?\s*$', m.group(1), re.M)) if m else {}


def describe(name, root=ROOT):
    """`fast profile (no LTO, 16 codegen units)`, with `inherits` followed one level."""
    try:
        with open(os.path.join(root, "Cargo.toml")) as f:
            text = f.read()
    except OSError:
        return f"{name} profile"
    keys = _keys(text, name)
    if keys.get("inherits"):
        keys = {**_keys(text, keys["inherits"]), **keys}
    parts = []
    lto = keys.get("lto")
    if lto:
        parts.append("no LTO" if lto in ("false", "off") else (f"{lto} LTO" if lto != "true" else "LTO"))
    cu = keys.get("codegen-units")
    if cu:
        parts.append(f"{cu} codegen unit" + ("" if cu == "1" else "s"))
    return f"{name} profile" + (f" ({', '.join(parts)})" if parts else "")
