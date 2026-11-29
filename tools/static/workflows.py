#!/usr/bin/env python3
"""Every workflow file must load as YAML.

A workflow that does not parse fails on GitHub with no job and no log, and no
other gate step reads these files. With PyYAML present the files are parsed;
without it, a plain one-line value holding ": " is rejected, which is the
mistake that broke the report job once (a `run:` line with a colon in it).

  python3 tools/static/workflows.py
"""
import glob
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
PLAIN = re.compile(r"^\s*(?:- )?[A-Za-z_][\w-]*:\s+(?![|>'\"\[{&*!])(.*)$")


def problems(path):
    """Problems in one workflow file, as strings."""
    try:
        import yaml
    except ImportError:
        yaml = None
    if yaml is not None:
        try:
            with open(path, encoding="utf-8") as fh:
                yaml.safe_load(fh)
        except yaml.YAMLError as err:
            return [f"{path}: {str(err).splitlines()[0]}"]
        return []
    out = []
    with open(path, encoding="utf-8") as fh:
        for n, line in enumerate(fh, 1):
            m = PLAIN.match(line.rstrip("\n"))
            if m and ": " in m.group(1).split(" #")[0]:
                out.append(f"{path}:{n}: a plain value holds ': '; use a block (run: |) or quotes")
    return out


def main():
    """Checks every workflow; exit 1 on a problem."""
    found = []
    for path in sorted(glob.glob(os.path.join(ROOT, ".github", "workflows", "*.yml"))):
        found += problems(path)
    for p in found:
        print(p)
    print(f"workflows: {len(found)} problems")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
