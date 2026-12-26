#!/usr/bin/env python3
"""Summarise a cargo-mutants run for tools/static/report.sh.

Reads outcomes.json (preferred) or mutants.log + missed.txt under --out-dir,
writes the survivors TSV (file, line, operator, shard), and prints:
  - on baseline failure: `mutants: BASELINE FAILED; 0 mutants tested ...`
  - otherwise: `mutants: <t> tested, <c> caught, <m> missed, <u> unviable, <o> timeout`
    followed by survivors grouped by file, or `mutants: no survivors` ONLY when
    at least one mutant was tested and none survived.

Always exits 0 (report-only). Standard library only; run with `python3 -I`.
"""

import argparse
import json
import os
import re
import sys

TSV_HEADER = "file\tline\toperator\tshard\n"
SUMMARY_NAME = "mutants-summary.txt"
NAME_PREFIX_RE = re.compile(r"^[^:]+:\d+:\d+:\s*(.+)$")
MISSED_LINE_RE = re.compile(r"^([^:]+):(\d+):(?:\d+:)?\s*(.+)$")
SUMMARY_LINE_RE = re.compile(r"^(\d+)\s+mutants?\s+tested(?:\s+in\s+[^:]+)?(?::\s*(.*))?$")
COUNT_PART_RE = re.compile(r"(\d+)\s+(caught|missed|unviable|timeout)\b")
STATUS_LINE_RE = re.compile(r"^(CAUGHT|MISSED|UNVIABLE|TIMEOUT)\s+")
TEST_FAILED_RE = re.compile(r"^test\s+(\S+)\s+\.\.\.\s+FAILED\b", re.MULTILINE)
FAILURES_HDR_RE = re.compile(r"^failures:\s*$")
FAILURE_NAME_RE = re.compile(r"^\s+([A-Za-z0-9_.:/-]+)\s*$")
PANIC_THREAD_RE = re.compile(r"thread '([^']+)' panicked")
ERROR_LINE_RE = re.compile(r"^(error(?:\[[^\]]+\])?:\s*.+)$", re.MULTILINE)


def sanitize(text):
    return " ".join(str(text).split())


def read_text(path):
    if not path or not os.path.isfile(path):
        return ""
    with open(path, encoding="utf-8", errors="replace") as fh:
        return fh.read()


def first_failing_test(paths):
    texts = [read_text(p) for p in paths if p]
    texts = [t for t in texts if t]
    for text in texts:
        m = TEST_FAILED_RE.search(text)
        if m:
            return m.group(1)
    for text in texts:
        lines = text.splitlines()
        in_failures = False
        for line in lines:
            if FAILURES_HDR_RE.match(line):
                in_failures = True
                continue
            if in_failures:
                if not line.strip():
                    in_failures = False
                    continue
                if line.lstrip().startswith("----"):
                    continue
                m = FAILURE_NAME_RE.match(line)
                if m:
                    return m.group(1)
    for text in texts:
        m = PANIC_THREAD_RE.search(text)
        if m:
            return m.group(1)
    for text in texts:
        m = ERROR_LINE_RE.search(text)
        if m:
            return sanitize(m.group(1))
    return ""


def extract_operator(mutant):
    name = str(mutant.get("name", "")).strip()
    m = NAME_PREFIX_RE.match(name)
    if m:
        return sanitize(m.group(1))
    if name:
        return sanitize(name)
    repl = mutant.get("replacement", "")
    genre = mutant.get("genre", "")
    if genre and repl:
        return sanitize(f"{genre}: {repl}")
    return sanitize(repl or genre or "unknown mutation")


def parse_missed_txt(path):
    survivors = []
    text = read_text(path)
    for raw in text.splitlines():
        line = raw.strip()
        if not line:
            continue
        m = MISSED_LINE_RE.match(line)
        if m:
            survivors.append((m.group(1), int(m.group(2)), sanitize(m.group(3))))
        else:
            survivors.append(("", 0, sanitize(line)))
    return survivors


def parse_outcomes_json(path, missed_txt_path):
    text = read_text(path)
    if not text:
        return None
    try:
        data = json.loads(text)
    except ValueError:
        return None
    if not isinstance(data, dict):
        return None

    outcomes = data.get("outcomes") or []
    baseline_failed = False
    survivors = []
    counted = {"caught": 0, "missed": 0, "unviable": 0, "timeout": 0}
    mutant_outcomes = 0

    for item in outcomes:
        if not isinstance(item, dict):
            continue
        scen = item.get("scenario")
        summary = item.get("summary")
        if scen == "Baseline":
            if summary != "Success":
                baseline_failed = True
            continue
        if isinstance(scen, dict) and "Mutant" in scen:
            mutant_outcomes += 1
            if summary == "CaughtMutant":
                counted["caught"] += 1
            elif summary == "MissedMutant":
                counted["missed"] += 1
                m = scen["Mutant"] or {}
                fpath = str(m.get("file", ""))
                span = m.get("span") or {}
                start = span.get("start") or {}
                line = int(start.get("line", 0) or 0)
                survivors.append((fpath, line, extract_operator(m)))
            elif summary == "Unviable":
                counted["unviable"] += 1
            elif summary == "Timeout":
                counted["timeout"] += 1

    caught = int(data.get("caught", counted["caught"]) or 0)
    missed = int(data.get("missed", counted["missed"]) or 0)
    unviable = int(data.get("unviable", counted["unviable"]) or 0)
    timeout = int(data.get("timeout", counted["timeout"]) or 0)
    raw_total = data.get("total_mutants")
    if raw_total is None:
        total = caught + missed + unviable + timeout
    else:
        total = int(raw_total)
    if total == 0 and mutant_outcomes > 0:
        caught = counted["caught"]
        missed = counted["missed"]
        unviable = counted["unviable"]
        timeout = counted["timeout"]
        total = mutant_outcomes

    if baseline_failed and total == 0:
        return {"baseline_failed": True}

    if not survivors and missed > 0:
        survivors = parse_missed_txt(missed_txt_path)

    return {
        "baseline_failed": False,
        "total": total,
        "caught": caught,
        "missed": missed,
        "unviable": unviable,
        "timeout": timeout,
        "survivors": survivors,
    }


def parse_mutants_log(log_path, missed_txt_path):
    text = read_text(log_path)
    if "failed in an unmutated tree" in text or "FAILED   Unmutated baseline" in text:
        return {"baseline_failed": True}

    counts = {"caught": 0, "missed": 0, "unviable": 0, "timeout": 0}
    total = None
    for raw in reversed(text.splitlines()):
        line = raw.strip()
        m = SUMMARY_LINE_RE.match(line)
        if m:
            total = int(m.group(1))
            rest = m.group(2) or ""
            for cnt, kind in COUNT_PART_RE.findall(rest):
                counts[kind] = int(cnt)
            break

    if total is None:
        for raw in text.splitlines():
            m = STATUS_LINE_RE.match(raw.strip())
            if m:
                counts[m.group(1).lower()] += 1
        total = sum(counts.values())

    survivors = parse_missed_txt(missed_txt_path)
    if counts["missed"] == 0 and survivors:
        counts["missed"] = len(survivors)
        if total < counts["missed"]:
            total = sum(counts.values())

    return {
        "baseline_failed": False,
        "total": total,
        "caught": counts["caught"],
        "missed": counts["missed"],
        "unviable": counts["unviable"],
        "timeout": counts["timeout"],
        "survivors": survivors,
    }


def write_tsv(tsv_path, survivors, shard):
    if not tsv_path:
        return
    os.makedirs(os.path.dirname(os.path.abspath(tsv_path)), exist_ok=True)
    ordered = sorted(survivors, key=lambda r: (r[0], r[1], r[2]))
    with open(tsv_path, "w", encoding="utf-8") as fh:
        fh.write(TSV_HEADER)
        for fpath, line, op in ordered:
            fh.write(f"{sanitize(fpath)}\t{line}\t{sanitize(op)}\t{sanitize(shard)}\n")


def write_summary(tsv_path, status, tried, survived, expected):
    """Sidecar of the survivors TSV (`mutants-summary.txt`): how the sweep ended
    (`ok`, `baseline-failed`, `none-tested`), mutants tried of those expected and survivors, so a
    reader never mistakes an empty TSV from a failed or empty sweep for a clean one."""
    if not tsv_path:
        return
    path = os.path.join(os.path.dirname(os.path.abspath(tsv_path)), SUMMARY_NAME)
    with open(path, "w", encoding="utf-8") as fh:
        fh.write(f"status={status}\ntried={tried}\nsurvived={survived}\nexpected={expected}\n")


def print_grouped_survivors(survivors):
    ordered = sorted(survivors, key=lambda r: (r[0], r[1], r[2]))
    print("mutants: survivors (a test should have caught each):")
    current_file = None
    for fpath, line, op in ordered:
        label = fpath or "(unknown file)"
        if label != current_file:
            print(f"  {label}:")
            current_file = label
        loc = f"L{line}: " if line else ""
        print(f"    {loc}{op}")



def merge_summaries(paths, out_path):
    """Sum tried, survived and expected across per-shard mutants-summary.txt files."""
    tried = survived = expected = 0
    saw_baseline_failed = False
    used = 0
    for p in paths:
        text = read_text(p)
        if not text:
            continue
        used += 1
        kv = dict(line.split("=", 1) for line in text.splitlines() if "=" in line)
        st = kv.get("status", "")
        if st == "baseline-failed":
            saw_baseline_failed = True
        try:
            tried += int(kv.get("tried", "0") or 0)
            survived += int(kv.get("survived", "0") or 0)
            expected += int(kv.get("expected", "0") or 0)
        except ValueError:
            pass
    if tried > 0:
        status = "ok"
    elif saw_baseline_failed:
        status = "baseline-failed"
    else:
        status = "none-tested"
    if out_path:
        os.makedirs(os.path.dirname(os.path.abspath(out_path)), exist_ok=True)
        with open(out_path, "w", encoding="utf-8") as fh:
            fh.write(f"status={status}\ntried={tried}\nsurvived={survived}\nexpected={expected}\n")
    print(f"mutants: merged {used} shard(s): status={status} tried={tried} survived={survived} expected={expected}")
    return 0


def main(argv):
    ap = argparse.ArgumentParser(description="Summarise cargo-mutants outcomes.")
    ap.add_argument("--out-dir", default="", help="report output directory (contains mutants.out/)")
    ap.add_argument("--shard", default="", help="shard identifier K/N")
    ap.add_argument("--expected", type=int, default=0, help="expected mutants in shard")
    ap.add_argument("--timed-out", action="store_true", help="cargo-mutants stopped at inner deadline")
    ap.add_argument("--baseline-failed", action="store_true", help="unmutated baseline command failed")
    ap.add_argument("--tsv", default="", help="path to write mutants-survivors.tsv")
    ap.add_argument("--merge", nargs="*", default=None, help="merge per-shard mutants-summary.txt files")
    ap.add_argument("--merge-out", default="", help="output path for merged mutants-summary.txt")
    args = ap.parse_args(argv)

    if args.merge is not None:
        return merge_summaries(args.merge, args.merge_out)
    if not args.out_dir or not args.shard:
        ap.error("--out-dir and --shard are required unless --merge is given")

    out_dir = args.out_dir
    mutants_out = os.path.join(out_dir, "mutants.out")
    outcomes_path = os.path.join(mutants_out, "outcomes.json")
    missed_path = os.path.join(mutants_out, "missed.txt")
    mutants_log = os.path.join(out_dir, "mutants.log")
    baseline_log = os.path.join(out_dir, "baseline.log")
    cm_baseline_log = os.path.join(mutants_out, "log", "baseline.log")

    result = None
    if args.baseline_failed:
        result = {"baseline_failed": True}
    else:
        result = parse_outcomes_json(outcomes_path, missed_path)
        if result is None:
            result = parse_mutants_log(mutants_log, missed_path)

    if result.get("baseline_failed"):
        write_tsv(args.tsv, [], args.shard)
        write_summary(args.tsv, "baseline-failed", 0, 0, args.expected)
        first = first_failing_test([baseline_log, cm_baseline_log, mutants_log])
        if first:
            print(f"mutants: BASELINE FAILED; 0 mutants tested (first failing test: {first})")
        else:
            print("mutants: BASELINE FAILED; 0 mutants tested")
        return 0

    total = result["total"]
    caught = result["caught"]
    missed = result["missed"]
    unviable = result["unviable"]
    timeout = result["timeout"]
    survivors = result["survivors"]

    if args.timed_out:
        if args.expected > 0:
            print(f"mutants: deadline reached after {total}/{args.expected} mutants in shard {args.shard}")
        else:
            print(f"mutants: deadline reached after {total} mutants in shard {args.shard}")

    print(f"mutants: {total} tested, {caught} caught, {missed} missed, {unviable} unviable, {timeout} timeout")
    write_tsv(args.tsv, survivors, args.shard)
    write_summary(args.tsv, "none-tested" if total == 0 else "ok", total, max(missed, len(survivors)), args.expected)

    if total == 0:
        print("mutants: 0 mutants tested; survivor status unknown")
    elif survivors:
        print_grouped_survivors(survivors)
    elif missed > 0:
        print(f"mutants: {missed} survivor(s) reported (see {mutants_out})")
    else:
        print("mutants: no survivors")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
