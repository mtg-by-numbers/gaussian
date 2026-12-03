#!/usr/bin/env python3
"""Join cargo-mutants survivors (mutants-survivors.tsv or missed.txt) to corpus line coverage (all.lcov).

Supported survivor inputs:
  - `.tsv` (`target/static-report/mutants-survivors.tsv` from `25-coverage.md`):
    header row (`file`, `line`, `operator`, `shard`) followed by tab-separated rows
  - any other filename (`missed.txt`):
    `<path>:<line>:<col>: <description>`

Joining against the all-inputs LCOV splits survivors into three classes:
  - unreached: file is in LCOV and line has 0 hits (needs a scenario that reaches it)
  - reached:   file is in LCOV and line has > 0 hits (reached, not asserted)
  - unknown:   file is not in LCOV (e.g. a crate the corpus never links), or the
               line has no DA entry in LCOV (e.g. a const or uninstrumented header),
               or the line could not be parsed.

Standard library only; run with `python3 -I`.
"""

import argparse
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCHEMA_VERSION = 1
OUT_JSON_NAME = "mutants-coverage.json"

# cargo-mutants 27.1.0 missed.txt format:
#   crates/gx-core/src/act.rs:468:21: replace && with || in commit_body
MISSED_LINE_RE = re.compile(r"^([^:]+):(\d+):(?:(\d+):)?\s*(.+)$")

CLASSES = (
    ("unreached", "unreached"),
    ("reached", "reached not asserted"),
    ("unknown", "unknown"),
)


def _load_cov_mod():
    here = str(Path(__file__).resolve().parent)
    if here not in sys.path:
        sys.path.insert(0, here)
    import coverage as cov

    return cov


def normalize_path(raw_path, root=ROOT):
    """Normalize a survivor path to a repo-relative POSIX path when under root or a top-level repo dir."""
    cov = _load_cov_mod()
    repo_rel = cov.normalize_repo_path(raw_path, root=root)
    if repo_rel is not None:
        return repo_rel
    norm = raw_path.strip().replace("\\", "/")
    root_str = str(root).replace("\\", "/").rstrip("/") + "/"
    if norm.startswith(root_str):
        rel = norm[len(root_str) :]
    elif norm.startswith("./"):
        rel = norm[2:]
    else:
        rel = norm
    return rel


def find_newest_lcov(root=ROOT):
    """Return the newest target/coverage/*/all.lcov under root, or None."""
    cov_root = Path(root) / "target" / "coverage"
    if not cov_root.is_dir():
        return None
    candidates = []
    for child in cov_root.iterdir():
        if not child.is_dir():
            continue
        lcov = child / "all.lcov"
        if lcov.is_file():
            try:
                mtime_ns = lcov.stat().st_mtime_ns
            except OSError:
                continue
            candidates.append((mtime_ns, str(lcov), lcov))
    if not candidates:
        return None
    candidates.sort(key=lambda item: (item[0], item[1]), reverse=True)
    return candidates[0][2]


def parse_missed(text, root=ROOT):
    """Parse cargo-mutants missed.txt into a list of survivor dicts."""
    survivors = []
    for raw in text.splitlines():
        line = raw.strip()
        if not line:
            continue
        m = MISSED_LINE_RE.match(line)
        if m:
            path = normalize_path(m.group(1), root=root)
            line_no = int(m.group(2))
            col_no = int(m.group(3)) if m.group(3) is not None else None
            desc = " ".join(m.group(4).split())
            survivors.append(
                {
                    "path": path,
                    "line": line_no,
                    "col": col_no,
                    "description": desc,
                }
            )
        else:
            survivors.append(
                {
                    "path": "",
                    "line": 0,
                    "col": None,
                    "description": " ".join(line.split()),
                }
            )
    return survivors


def parse_survivors_tsv(text, root=ROOT):
    """Parse mutants-survivors.tsv (file, line, operator[, shard]) into survivor dicts.

    Skips the header row and blank lines.
    """
    non_empty = [raw for raw in text.splitlines() if raw.strip()]
    if not non_empty:
        return []
    header = [c.strip().lower() for c in non_empty[0].split("\t")]
    if "file" in header:
        file_idx = header.index("file")
    elif "path" in header:
        file_idx = header.index("path")
    else:
        file_idx = 0
    line_idx = header.index("line") if "line" in header else 1
    desc_idx = None
    for name in ("operator", "description", "mutant"):
        if name in header:
            desc_idx = header.index(name)
            break
    if desc_idx is None:
        desc_idx = 2

    survivors = []
    for raw in non_empty[1:]:
        cols = raw.split("\t")
        raw_path = cols[file_idx].strip() if file_idx < len(cols) else ""
        raw_line = cols[line_idx].strip() if line_idx < len(cols) else ""
        raw_desc = cols[desc_idx] if desc_idx < len(cols) else ""
        if raw_path and raw_line.isdigit() and int(raw_line) > 0:
            survivors.append(
                {
                    "path": normalize_path(raw_path, root=root),
                    "line": int(raw_line),
                    "col": None,
                    "description": " ".join(raw_desc.split()),
                }
            )
        else:
            survivors.append(
                {
                    "path": "",
                    "line": 0,
                    "col": None,
                    "description": " ".join(raw.split()),
                }
            )
    return survivors


def _sort_key(entry):
    return (
        entry["path"],
        entry["line"],
        entry["col"] if entry["col"] is not None else 0,
        entry["description"],
    )


def classify_survivors(survivors, parsed_lcov):
    """Classify parsed survivors against parse_lcov() output."""
    buckets = {"unreached": [], "reached": [], "unknown": []}
    for entry in survivors:
        path = entry["path"]
        line = entry["line"]
        line_map = parsed_lcov.get(path) if (path and line > 0) else None
        if line_map is None or line not in line_map:
            buckets["unknown"].append(entry)
        elif line_map[line] == 0:
            buckets["unreached"].append(entry)
        else:
            buckets["reached"].append(entry)

    for key in buckets:
        buckets[key].sort(key=_sort_key)

    counts = {
        "unreached": len(buckets["unreached"]),
        "reached": len(buckets["reached"]),
        "unknown": len(buckets["unknown"]),
        "total": len(survivors),
    }
    return {
        "schema": SCHEMA_VERSION,
        "counts": counts,
        "unreached": buckets["unreached"],
        "reached": buckets["reached"],
        "unknown": buckets["unknown"],
    }


def _rel_or_str(path, root):
    try:
        return Path(path).resolve().relative_to(Path(root).resolve()).as_posix()
    except ValueError:
        return str(path)


def dump_json(doc):
    """Serialize mutants-coverage.json deterministically."""
    return json.dumps(doc, sort_keys=True, separators=(",", ":")) + "\n"


def format_report(result):
    """Render summary line and survivors grouped by class then file."""
    c = result["counts"]
    lines = [
        f"mutants-coverage: {c['unreached']} unreached, "
        f"{c['reached']} reached not asserted, {c['unknown']} unknown"
    ]
    for key, label in CLASSES:
        entries = result[key]
        if not entries:
            continue
        lines.append(f"mutants-coverage: {label} ({len(entries)}):")
        current_file = None
        for entry in entries:
            fpath = entry["path"] or "(unknown file)"
            if fpath != current_file:
                lines.append(f"  {fpath}:")
                current_file = fpath
            loc = f"L{entry['line']}: " if entry["line"] else ""
            lines.append(f"    {loc}{entry['description']}")
    return "\n".join(lines) + "\n"


def join_and_write(missed_path, lcov_path=None, root=ROOT):
    """Join missed_path against lcov_path (or newest target/coverage/*/all.lcov).

    Writes mutants-coverage.json beside the lcov and returns (result, out_json_path).
    """
    cov = _load_cov_mod()
    missed_path = Path(missed_path)
    if not missed_path.is_file():
        raise FileNotFoundError(f"missing missed file: {missed_path}")

    if lcov_path is not None:
        resolved_lcov = Path(lcov_path)
        if not resolved_lcov.is_file():
            raise FileNotFoundError(f"missing lcov file: {resolved_lcov}")
    else:
        resolved_lcov = find_newest_lcov(root=root)
        if resolved_lcov is None:
            raise FileNotFoundError(
                f"no all.lcov found under {Path(root) / 'target' / 'coverage'}"
            )

    lcov_text = resolved_lcov.read_text(encoding="utf-8", errors="replace")
    lcov_stats = {}
    parsed_lcov = cov.parse_lcov(lcov_text, root=root, stats=lcov_stats)
    missed_text = missed_path.read_text(encoding="utf-8", errors="replace")
    if missed_path.suffix.lower() == ".tsv":
        survivors = parse_survivors_tsv(missed_text, root=root)
    else:
        survivors = parse_missed(missed_text, root=root)
    result = classify_survivors(survivors, parsed_lcov)
    result["lcov"] = _rel_or_str(resolved_lcov, root)
    result["missed"] = _rel_or_str(missed_path, root)
    result["skipped_lcov_paths"] = lcov_stats["skipped"]

    out_json = resolved_lcov.parent / OUT_JSON_NAME
    out_json.write_text(dump_json(result), encoding="utf-8")
    return result, out_json


def build_parser():
    p = argparse.ArgumentParser(
        prog="mutants.py",
        description="Join cargo-mutants survivors (mutants-survivors.tsv or missed.txt) to corpus line coverage.",
    )
    p.add_argument(
        "--missed",
        required=True,
        help="Path to mutants-survivors.tsv or cargo-mutants missed.txt.",
    )
    p.add_argument(
        "--lcov",
        help="Path to all-inputs LCOV (default: newest target/coverage/*/all.lcov).",
    )
    p.add_argument("--root", help="Repository root (default: workspace root).")
    return p


def main(argv=None):
    args = build_parser().parse_args(argv)
    root = Path(args.root) if args.root else ROOT
    try:
        result, out_json = join_and_write(args.missed, lcov_path=args.lcov, root=root)
    except (OSError, ValueError) as e:
        print(f"mutants-coverage: {e}", file=sys.stderr)
        return 1
    sys.stdout.write(format_report(result))
    print(f"mutants-coverage: wrote {out_json}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
