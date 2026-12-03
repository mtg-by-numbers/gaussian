#!/usr/bin/env python3
"""Ever-covered line tracking and per-file coverage ratchet across commits.

LLVM profdata cannot merge across commits because counter hashes are bound to a
single instrumented build. Instead, each covered source line under
`crates/*/src/**` is identified by a content-based key:

    sha1(f"{rel_path}\\0{trimmed_text}\\0{occurrence}")[:12]

where `rel_path` is the repo-relative POSIX path, `trimmed_text` is
`line.strip()`, and `occurrence` is the 0-based count of prior lines with the
same trimmed text in that file.

A line moved within the same file keeps its key; a line edited, deleted, or
moved to another file loses its key and is dropped from the ever set (and
excused by the ratchet). Ever files are deterministic gzip JSON (mtime=0,
sorted keys) stored outside git (CI artifacts or `target/coverage/`).
"""

import argparse
import gzip
import hashlib
import json
import os
import sys
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
EVER_SCHEMA_VERSION = 1
RATCHET_ENV_VAR = "GX_COVERAGE_RATCHET"


def _load_cov_mod():
    here = str(Path(__file__).resolve().parent)
    if here not in sys.path:
        sys.path.insert(0, here)
    import coverage as cov

    return cov


def line_key(rel_path, trimmed_text, occurrence):
    """Return the 12-hex-char SHA-1 key for a source line."""
    payload = f"{rel_path}\0{trimmed_text}\0{occurrence}".encode("utf-8")
    return hashlib.sha1(payload).hexdigest()[:12]


def index_file_lines(file_path, rel_path):
    """Scan a source file and return (line_to_key, key_to_lines).

    line_to_key: {1-based lineno: key}
    key_to_lines: {key: [1-based lineno, ...]}
    """
    text = Path(file_path).read_text(encoding="utf-8", errors="replace")
    seen = {}
    line_to_key = {}
    key_to_lines = {}
    for lineno, raw_line in enumerate(text.splitlines(), start=1):
        trimmed = raw_line.strip()
        occ = seen.get(trimmed, 0)
        seen[trimmed] = occ + 1
        key = line_key(rel_path, trimmed, occ)
        line_to_key[lineno] = key
        key_to_lines.setdefault(key, []).append(lineno)
    return line_to_key, key_to_lines


def build_covered_keys(parsed_lcov, root=ROOT):
    """Return (covered_keys, present_keys) for all files in parsed_lcov.

    covered_keys: {rel_path: set(key)} for lines with hits > 0 that exist on disk.
    present_keys: {rel_path: {key: [lineno, ...]}} for files read from disk.
    """
    root = Path(root)
    covered_keys = {}
    present_keys = {}
    for rel_path in sorted(parsed_lcov):
        file_path = root / rel_path
        if not file_path.is_file():
            continue
        line_to_key, key_to_lines = index_file_lines(file_path, rel_path)
        present_keys[rel_path] = key_to_lines
        hit_keys = set()
        for lineno, hits in parsed_lcov[rel_path].items():
            if hits > 0 and lineno in line_to_key:
                hit_keys.add(line_to_key[lineno])
        if hit_keys:
            covered_keys[rel_path] = hit_keys
    return covered_keys, present_keys


def _ensure_present_keys(paths, present_keys, root):
    """Populate present_keys for any additional rel_paths present on disk."""
    root = Path(root)
    for rel_path in sorted(paths):
        if rel_path in present_keys:
            continue
        file_path = root / rel_path
        if file_path.is_file():
            _, key_to_lines = index_file_lines(file_path, rel_path)
            present_keys[rel_path] = key_to_lines
        else:
            present_keys[rel_path] = {}


def load_ever(path):
    """Load an ever gzip JSON file and validate its structure."""
    path = Path(path)
    with gzip.open(path, "rb") as f:
        raw = json.loads(f.read().decode("utf-8"))
    if not isinstance(raw, dict):
        raise ValueError(f"{path}: expected a JSON object")
    schema = raw.get("schema")
    if schema != EVER_SCHEMA_VERSION:
        raise ValueError(f"{path}: unsupported ever schema {schema!r} (expected {EVER_SCHEMA_VERSION})")
    commit = str(raw.get("commit") or "")
    keys_raw = raw.get("keys")
    if not isinstance(keys_raw, dict):
        raise ValueError(f"{path}: expected 'keys' to be an object")
    keys = {}
    for rel_path, key_map in sorted(keys_raw.items()):
        if not isinstance(key_map, dict):
            raise ValueError(f"{path}: keys[{rel_path!r}] must be an object")
        keys[str(rel_path)] = {str(k): str(v) for k, v in sorted(key_map.items())}
    return {"schema": EVER_SCHEMA_VERSION, "commit": commit, "keys": keys}


def dump_ever_bytes(doc):
    """Serialize an ever dict to deterministic gzip bytes (sorted keys, mtime=0)."""
    payload = (json.dumps(doc, sort_keys=True, separators=(",", ":")) + "\n").encode("utf-8")
    return gzip.compress(payload, mtime=0)


def write_ever(path, doc):
    """Write an ever dict to path as deterministic gzip JSON and return byte count."""
    path = Path(path)
    data = dump_ever_bytes(doc)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data)
    return len(data)


def update_ever(parsed_lcov, commit, prev_ever=None, root=ROOT):
    """Compute the updated ever set and lost lines against the current tree.

    Returns a dict:
      doc:          {"schema": 1, "commit": commit, "keys": {path: {key: last_covered_commit}}}
      ever:         int (total keys in updated ever set)
      covered_now:  int (total covered line keys on this commit)
      lost:         int (keys in ever set, still present in tree, not covered now)
      excused:      int (keys from prev_ever dropped because their text no longer exists)
      lost_by_file: {rel_path: [sorted 1-based line numbers]}
      restarted:    bool (True when prev_ever was None)
    """
    cov = _load_cov_mod()
    restarted = prev_ever is None
    covered_keys, present_keys = build_covered_keys(parsed_lcov, root=root)

    prev_keys_all = (prev_ever or {}).get("keys") or {}
    valid_prev_paths = {}
    for raw_path, key_map in prev_keys_all.items():
        norm = cov.normalize_crate_src_path(raw_path, root=root)
        if norm is not None:
            valid_prev_paths[norm] = key_map

    _ensure_present_keys(valid_prev_paths.keys(), present_keys, root=root)

    merged_keys = {}
    lost_by_file = {}
    excused_count = 0

    all_paths = sorted(set(covered_keys.keys()) | set(valid_prev_paths.keys()))
    for rel_path in all_paths:
        present = present_keys.get(rel_path) or {}
        now_set = covered_keys.get(rel_path) or set()
        prev_map = valid_prev_paths.get(rel_path) or {}

        file_ever = {}
        lost_lines = []

        for key, last_commit in sorted(prev_map.items()):
            if key not in present:
                excused_count += 1
                continue
            if key in now_set:
                file_ever[key] = commit
            else:
                file_ever[key] = last_commit
                lost_lines.extend(present[key])

        for key in sorted(now_set):
            if key not in file_ever:
                file_ever[key] = commit

        if file_ever:
            merged_keys[rel_path] = file_ever
        if lost_lines:
            lost_by_file[rel_path] = sorted(set(lost_lines))

    covered_now = sum(len(ks) for ks in covered_keys.values())
    ever_count = sum(len(km) for km in merged_keys.values())
    lost_count = sum(
        1
        for rel_path, km in merged_keys.items()
        for k in km
        if k not in (covered_keys.get(rel_path) or set())
    )

    doc = {
        "schema": EVER_SCHEMA_VERSION,
        "commit": commit,
        "keys": merged_keys,
    }
    return {
        "doc": doc,
        "ever": ever_count,
        "covered_now": covered_now,
        "lost": lost_count,
        "excused": excused_count,
        "lost_by_file": lost_by_file,
        "restarted": restarted,
    }


def evaluate_ratchet(parsed_lcov, base_ever, root=ROOT):
    """Compare current coverage against lines covered at base_ever['commit'].

    A line covered at base whose key vanished in the current tree (edited,
    deleted, or moved to another file) is excused. A line covered at base whose
    key still exists in the current tree and is not covered now is reported as
    lost for that file.

    Returns a dict:
      files_lost:   int (number of files with >= 1 lost line)
      lines_lost:   int (total lost lines across files)
      excused:      int (base-covered lines whose key vanished)
      lost_by_file: {rel_path: [sorted 1-based line numbers]}
    """
    cov = _load_cov_mod()
    covered_keys, present_keys = build_covered_keys(parsed_lcov, root=root)

    base_commit = str(base_ever.get("commit") or "")
    base_keys_all = base_ever.get("keys") or {}

    valid_base = {}
    for raw_path, key_map in base_keys_all.items():
        norm = cov.normalize_crate_src_path(raw_path, root=root)
        if norm is None:
            continue
        if base_commit:
            at_base = [k for k, last in key_map.items() if last == base_commit]
        else:
            at_base = list(key_map.keys())
        if at_base:
            valid_base[norm] = sorted(at_base)

    _ensure_present_keys(valid_base.keys(), present_keys, root=root)

    lost_by_file = {}
    lines_lost = 0
    excused = 0

    for rel_path in sorted(valid_base):
        present = present_keys.get(rel_path) or {}
        now_set = covered_keys.get(rel_path) or set()
        file_lost = []
        for key in valid_base[rel_path]:
            if key not in present:
                excused += 1
                continue
            if key not in now_set:
                file_lost.extend(present[key])
                lines_lost += 1
        if file_lost:
            lost_by_file[rel_path] = sorted(set(file_lost))

    return {
        "files_lost": len(lost_by_file),
        "lines_lost": lines_lost,
        "excused": excused,
        "lost_by_file": lost_by_file,
    }


def format_lost(lost_by_file):
    """Render lost.txt / ratchet per-file lines with compact line ranges."""
    cov = _load_cov_mod()
    out_lines = []
    for rel_path in sorted(lost_by_file):
        lines = sorted(set(lost_by_file[rel_path]))
        if not lines:
            continue
        out_lines.append(f"{rel_path} ({len(lines)} lost): {cov.format_ranges(lines)}")
    return ("\n".join(out_lines) + "\n") if out_lines else ""


def resolve_ratchet_mode(env=None):
    """Read GX_COVERAGE_RATCHET: unset or 'report' -> 'report'; 'fail' -> 'fail'."""
    src = os.environ if env is None else env
    raw = str(src.get(RATCHET_ENV_VAR, "")).strip().lower()
    if raw in ("", "report"):
        return "report"
    if raw == "fail":
        return "fail"
    raise ValueError(f"unknown {RATCHET_ENV_VAR} mode {raw!r} (expected 'report' or 'fail')")


def format_ratchet_report(result, mode):
    """Format the ratchet header line and per-file lost-range lines."""
    n_files = result["files_lost"]
    header = (
        f"coverage-ratchet: {n_files} files lost coverage "
        f"(mode: {mode}; {result['lines_lost']} lost, {result['excused']} excused)"
    )
    body = format_lost(result["lost_by_file"])
    return header + "\n" + body


def build_parser():
    p = argparse.ArgumentParser(
        prog="ever.py",
        description="Build or update an ever-covered gzip JSON file from all.lcov.",
    )
    p.add_argument("--lcov", required=True, help="Path to all.lcov.")
    p.add_argument("--commit", help="Commit SHA (default: HEAD from git).")
    p.add_argument("--ever", help="Previous ever gzip JSON file (omit to restart).")
    p.add_argument("--ever-out", required=True, help="Output path for updated ever gzip JSON.")
    p.add_argument("--lost-out", help="Optional path to write lost.txt.")
    p.add_argument("--root", help="Repository root (default: workspace root).")
    return p


def main(argv=None):
    cov = _load_cov_mod()
    args = build_parser().parse_args(argv)
    root = Path(args.root) if args.root else ROOT
    lcov_path = Path(args.lcov)
    if not lcov_path.is_file():
        print(f"ever: missing {lcov_path}", file=sys.stderr)
        return 1
    commit = args.commit
    if not commit:
        try:
            commit, _ = cov.git_commit_info(root=root)
        except RuntimeError as e:
            print(f"ever: {e}", file=sys.stderr)
            return 1
    prev_ever = None
    if args.ever and Path(args.ever).is_file():
        try:
            prev_ever = load_ever(args.ever)
        except (OSError, EOFError, zlib.error, ValueError, json.JSONDecodeError) as e:
            print(f"ever: warning: ignoring unreadable ever file {args.ever}: {e}", file=sys.stderr)
            prev_ever = None
    parsed = cov.parse_lcov(lcov_path.read_text(encoding="utf-8"), root=root)
    result = update_ever(parsed, commit=commit, prev_ever=prev_ever, root=root)
    n_bytes = write_ever(args.ever_out, result["doc"])
    if args.lost_out:
        Path(args.lost_out).write_text(format_lost(result["lost_by_file"]), encoding="utf-8")
    suffix = " (restarted)" if result["restarted"] else ""
    print(
        f"ever: ever={result['ever']} covered={result['covered_now']} "
        f"lost={result['lost']} ({len(result['lost_by_file'])} files, "
        f"{result['excused']} excused){suffix}"
    )
    print(f"ever: wrote {args.ever_out} ({n_bytes} bytes)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
