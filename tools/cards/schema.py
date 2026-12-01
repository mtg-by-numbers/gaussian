#!/usr/bin/env python3
"""Rebuild a frozen oracle-grammar IR schema JSON from per-version history deltas.

Upstream publishes `crates/oracle-ir/schema/history/<N>.json` deltas starting
from version 180. Each entry's `descriptor` carries:
  - `changes`: `{"set": {type_name: def, ...}, "remove": [type_name, ...]}`
  - optional formatting flags (`compact`, `newline`, `epoch_first`, `type_order`)
  - `sha256`: expected SHA-256 of the rendered schema document at version N.

Usage (isolated Python):
  python3 -I tools/cards/schema.py --url-base URL --target 235 --out schema-235.json [--start 180] [--sha256 HEX]
  python3 -I tools/cards/schema.py --dir DIR --target 235 --out schema-235.json [--base schema-229.json]
"""

import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
from pathlib import Path
import sys
import time
import urllib.error
import urllib.request


def sort_nested(obj):
    """Recursively sort dict keys so rendered type definitions are canonical."""
    if isinstance(obj, dict):
        return {k: sort_nested(obj[k]) for k in sorted(obj)}
    if isinstance(obj, list):
        return [sort_nested(x) for x in obj]
    return obj


def render(version, types, desc):
    """Render schema version `version` according to its descriptor flags."""
    order = desc.get("type_order")
    if order is not None:
        ordered = {k: types[k] for k in order}
    else:
        ordered = {k: types[k] for k in sorted(types)}
    if desc.get("epoch_first"):
        doc = {"schema_version": version, "schema": {"types": ordered}}
    else:
        doc = {"schema": {"types": ordered}, "schema_version": version}
    if desc.get("compact"):
        text = json.dumps(doc, separators=(",", ":"))
    else:
        text = json.dumps(doc, indent=2)
    if desc.get("newline", True):
        text += "\n"
    return text.encode("utf-8")


def apply_delta(types, version, entry):
    """Apply one history entry in place to `types`, verify its sha256, and return bytes."""
    desc = entry["descriptor"]
    changes = desc["changes"]
    for name in changes.get("remove", []):
        types.pop(name, None)
    for name, value in changes.get("set", {}).items():
        types[name] = sort_nested(value)
    raw = render(version, types, desc)
    want = desc.get("sha256")
    if want is not None:
        got = hashlib.sha256(raw).hexdigest()
        if got != want:
            raise ValueError(
                f"schema {version}: descriptor sha256 mismatch (got {got}, want {want})"
            )
    return raw


def rebuild(target, load, start=180, base_types=None):
    """Apply history deltas for `start..=target` and return the final schema bytes."""
    if start > target:
        raise ValueError(f"start version {start} is after target version {target}")
    types = {k: sort_nested(v) for k, v in (base_types or {}).items()}
    raw = b""
    for version in range(start, target + 1):
        raw = apply_delta(types, version, load(version))
    return raw


def fetch_json(url, retries=3):
    """Fetch and parse one JSON document over HTTP(S) with retries."""
    last = None
    for attempt in range(retries):
        try:
            with urllib.request.urlopen(url, timeout=30) as resp:
                return json.loads(resp.read().decode("utf-8"))
        except (urllib.error.URLError, TimeoutError, OSError) as err:
            last = err
            if attempt + 1 < retries:
                time.sleep(0.5 * (attempt + 1))
    raise RuntimeError(f"failed to fetch {url}: {last}") from last


def load_from_url_base(url_base, start, target):
    """Download `start..=target` history files in parallel and return a dict."""
    base = url_base.rstrip("/")
    versions = list(range(start, target + 1))

    def one(v):
        return v, fetch_json(f"{base}/{v}.json")

    with ThreadPoolExecutor(max_workers=min(8, max(1, len(versions)))) as ex:
        return dict(ex.map(one, versions))


def load_from_dir(directory, version):
    """Read one `{version}.json` history file from a local directory."""
    path = Path(directory) / f"{version}.json"
    return json.loads(path.read_text(encoding="utf-8"))


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    src = ap.add_mutually_exclusive_group(required=True)
    src.add_argument("--dir", help="local directory holding <N>.json history files")
    src.add_argument("--url-base", help="base URL holding <N>.json history files")
    ap.add_argument("--base", help="optional full schema JSON to start from")
    ap.add_argument("--start", type=int, default=180, help="first delta version when --base is absent")
    ap.add_argument("--target", type=int, required=True, help="target schema version")
    ap.add_argument("--out", required=True, help="output path for the rebuilt schema JSON")
    ap.add_argument("--sha256", help="optional expected SHA-256 of the output file")
    args = ap.parse_args(argv)

    base_types = None
    start = args.start
    if args.base:
        base_doc = json.loads(Path(args.base).read_text(encoding="utf-8"))
        base_types = base_doc["schema"]["types"]
        start = int(base_doc["schema_version"]) + 1

    if args.dir:
        raw = rebuild(args.target, lambda v: load_from_dir(args.dir, v), start=start, base_types=base_types)
    else:
        entries = load_from_url_base(args.url_base, start, args.target)
        raw = rebuild(args.target, entries.__getitem__, start=start, base_types=base_types)

    if args.sha256:
        got = hashlib.sha256(raw).hexdigest()
        if got != args.sha256:
            raise SystemExit(
                f"schema {args.target}: output sha256 mismatch (got {got}, want {args.sha256})"
            )

    out = Path(args.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_bytes(raw)
    return 0


if __name__ == "__main__":
    sys.exit(main())
