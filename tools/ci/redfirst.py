#!/usr/bin/env python3
"""The red-first proof: does each new or changed scenario fail without the production change?

    python3 -I tools/ci/redfirst.py --base SHA [--head REV] [--json OUT] [--keep] [--strict]
    python3 -I tools/ci/redfirst.py --history N [--head REV] [--json OUT] [--strict]

For a diff BASE..HEAD that adds or modifies scenarios under `scenarios/*.scn` and changes
production code under `crates/*/src/**` (excluding `crates/gx-scenario/**`), builds a detached
scratch worktree at HEAD under `target/redfirst/tree`, restores every changed production file to
BASE (or deletes files BASE does not have), builds `gx-ledger` incrementally against the main
checkout's `target/redfirst/`, and runs `gx-ledger --files` on the new or changed scenarios.

Each scenario is classified:
  red           outcome `fail` with cause `expectation` (the scenario tests the change)
  absent        outcome `fail` with non-expectation cause (`setup`, `refused`, etc.), or
                `not-impl`, `invalid`, `panic`, `dry` (old engine cannot run it)
  vacuous       outcome `pass` (passes without the production change)
  unrevertable  `gx-ledger` failed to build once the production change was reverted

Exits 0 in report-only mode; with `--strict`, exits 1 when the verdict is `none-red`
(`ok`, `unrevertable` and SKIP cases still exit 0).
"""
import argparse
import json
import os
import re
import shutil
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, os.path.join(ROOT, "tools", "lib"))
from jobs import job_budget  # noqa: E402

SCRATCH_REL = os.path.join("target", "redfirst", "tree")
SCENARIO_GLOB = "scenarios/*.scn"
PROD_GLOB = "crates/*/src/**"
HARNESS_PREFIX = "crates/gx-scenario/"
LEDGER_BIN_REL = os.path.join("crates", "gx-scenario", "bin", "ledger.rs")

# Minimal `--files` runner injected into the scratch tree ONLY when checking out a historical
# commit that predates SS1 (`gx-ledger --files`, #1154). Never used when HEAD has `--files`.
COMPAT_LEDGER_RS = """\
gx_alloc::install!();

use gx_scenario::{dsl, ledger, run};
use std::path::Path;
use std::process::ExitCode;

fn clean(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\\t' | '\\n' | '\\r' => ' ',
            _ => c,
        })
        .collect()
}

fn verdict_line(res: &run::RunResult, cause: Option<run::Failure>) -> String {
    let outcome = if cause == Some(run::Failure::Panic) {
        "panic"
    } else {
        res.outcome.name()
    };
    let cause_word = cause.map_or("-", run::Failure::word);
    let first = match &res.outcome {
        run::Outcome::Fail(ps) | run::Outcome::Invalid(ps) | run::Outcome::NotImpl(ps) => {
            ps.first()
        }
        run::Outcome::Pass | run::Outcome::Dry => None,
    };
    let detail = first.map_or_else(|| "-".to_string(), |p| clean(&p.to_string()));
    format!("{}\\t{outcome}\\t{cause_word}\\t{detail}", clean(&res.path))
}

fn panic_text(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "panic".to_string()
    }
}

fn run_files(root: &Path, pin: &ledger::Pin, files: &[String]) -> ExitCode {
    let mut paths = Vec::with_capacity(files.len());
    for rel in files {
        let full = root.join(rel);
        if !full.is_file() {
            eprintln!("gx-ledger: {}: file not found", full.display());
            return ExitCode::from(2);
        }
        paths.push((rel.as_str(), full));
    }
    for (rel, full) in paths {
        let (res, cause) = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            run::run_file_traced(root, &full, pin, &mut run::CoreEngine::new())
        })) {
            Ok(pair) => pair,
            Err(payload) => (
                run::RunResult {
                    path: rel.replace('\\\\', "/"),
                    name: String::new(),
                    cites: Vec::new(),
                    seats: 0,
                    outcome: run::Outcome::Fail(vec![dsl::Problem {
                        line: 0,
                        msg: panic_text(payload.as_ref()),
                    }]),
                },
                Some(run::Failure::Panic),
            ),
        };
        println!("{}", verdict_line(&res, cause));
    }
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) != Some("--files") || args.len() < 2 {
        eprintln!("gx-ledger: usage: gx-ledger --files PATH...");
        return ExitCode::from(2);
    }
    let Some(root) = ledger::root() else {
        eprintln!("gx-ledger: no repo root found");
        return ExitCode::from(2);
    };
    let inputs = match ledger::inputs(&root) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("gx-ledger: {e}");
            return ExitCode::from(2);
        }
    };
    run_files(&root, &inputs.pin, &args[1..])
}
"""

ERROR_CODE_RE = re.compile(r"^error\[E\d+\]:.*")
ERROR_ANY_RE = re.compile(r"^error:.*")
ARROW_RE = re.compile(r"^\s*-->\s+(.+)$")


# ---- subprocess seams (each test swaps one function) ---------------------------------------

def run_git(args, cwd):
    """Run git with `args` in `cwd`."""
    return subprocess.run(["git", *args], cwd=cwd, capture_output=True, text=True)


def run_build(tree_dir, target_dir):
    """Build `gx-ledger` in `tree_dir`, sharing `target_dir` for incremental builds."""
    env = os.environ.copy()
    env["CARGO_TARGET_DIR"] = target_dir
    env["CARGO_BUILD_JOBS"] = job_budget()
    env["CARGO_TERM_COLOR"] = "never"
    cmd = ["nice", "-n", "19", "cargo", "build", "-p", "gx-scenario", "--bin", "gx-ledger"]
    return subprocess.run(cmd, cwd=tree_dir, env=env, capture_output=True, text=True)


def run_ledger(binary, tree_dir, scenarios):
    """Run `gx-ledger --files <scenarios>` in `tree_dir`."""
    return subprocess.run([binary, "--files", *scenarios], cwd=tree_dir, capture_output=True, text=True)


# ---- diff and classification logic ---------------------------------------------------------

def changed_scenarios(base, head, root):
    """Sorted list of added or modified `scenarios/*.scn` paths between `base` and `head`."""
    p = run_git(["diff", "--diff-filter=AM", "--name-only", "--no-renames", base, head, "--", SCENARIO_GLOB], root)
    if p.returncode != 0:
        raise RuntimeError(f"git diff scenarios failed ({base}..{head}): {p.stderr.strip()}")
    return sorted({ln.strip() for ln in p.stdout.splitlines() if ln.strip()})


def changed_prod(base, head, root):
    """Sorted list of changed `crates/*/src/**` paths excluding `crates/gx-scenario/**`."""
    p = run_git(["diff", "--name-only", "--no-renames", base, head, "--", PROD_GLOB], root)
    if p.returncode != 0:
        raise RuntimeError(f"git diff production paths failed ({base}..{head}): {p.stderr.strip()}")
    return sorted({ln.strip() for ln in p.stdout.splitlines()
                   if ln.strip() and not ln.strip().startswith(HARNESS_PREFIX)})


def paths_in_base(base, paths, root):
    """Set of paths from `paths` that exist in `base`."""
    if not paths:
        return set()
    p = run_git(["ls-tree", "-r", "--name-only", base, "--", *paths], root)
    if p.returncode != 0:
        raise RuntimeError(f"git ls-tree failed at {base}: {p.stderr.strip()}")
    return {ln.strip() for ln in p.stdout.splitlines() if ln.strip()}


def parse_build_error(stderr):
    """Return `(error_line, location)` from rustc/cargo stderr: first `error[E...]` and its `--> file`."""
    lines = stderr.splitlines()
    idx = None
    for i, ln in enumerate(lines):
        if ERROR_CODE_RE.match(ln.strip()):
            idx = i
            break
    if idx is None:
        for i, ln in enumerate(lines):
            if ERROR_ANY_RE.match(ln.strip()):
                idx = i
                break
    if idx is None:
        tail = next((ln.strip() for ln in reversed(lines) if ln.strip()), "cargo build failed")
        return tail, ""
    err_line = lines[idx].strip()
    loc = ""
    for j in range(idx + 1, len(lines)):
        s = lines[j].strip()
        if ERROR_CODE_RE.match(s) or ERROR_ANY_RE.match(s):
            break
        m = ARROW_RE.match(lines[j])
        if m:
            loc = m.group(1).strip()
            break
    return err_line, loc


def classify_verdict(outcome, cause):
    """Map `(outcome, cause)` from `gx-ledger --files` to `(class, display_cause)`."""
    if outcome == "fail" and cause == "expectation":
        return "red", "expectation"
    if outcome == "pass":
        return "vacuous", "pass"
    if outcome == "fail":
        return "absent", cause if cause and cause != "-" else "fail"
    if outcome in ("not-impl", "invalid", "panic", "dry"):
        return "absent", outcome if cause in ("", "-") else cause
    return "absent", cause if cause and cause != "-" else (outcome or "unknown")


def parse_ledger_output(stdout, expected_scenarios):
    """Parse `gx-ledger --files` TSV stdout into deterministic rows sorted by scenario path."""
    by_path = {}
    for raw in stdout.splitlines():
        if not raw.strip():
            continue
        parts = raw.split("\t", 3)
        if len(parts) < 4:
            continue
        path, outcome, cause, detail = (x.strip() for x in parts)
        cls, disp_cause = classify_verdict(outcome, cause)
        by_path[path] = {
            "scenario": path,
            "class": cls,
            "cause": disp_cause,
            "line": detail,
        }
    rows = []
    for sc in sorted(expected_scenarios):
        if sc in by_path:
            rows.append(by_path[sc])
        else:
            rows.append({
                "scenario": sc,
                "class": "absent",
                "cause": "missing",
                "line": "no verdict emitted by gx-ledger",
            })
    return rows


def summarize(rows):
    """Return `(counts_dict, verdict_word)` for non-empty `rows`."""
    counts = {"red": 0, "absent": 0, "vacuous": 0, "unrevertable": 0, "total": len(rows)}
    for r in rows:
        cls = r["class"]
        if cls in counts:
            counts[cls] += 1
    if counts["red"] > 0:
        verdict = "ok"
    elif counts["total"] > 0 and counts["unrevertable"] == counts["total"]:
        verdict = "unrevertable"
    else:
        verdict = "none-red"
    return counts, verdict


def format_report_line(counts, verdict):
    return (
        f"red-first: REPORT {counts['red']} red, {counts['absent']} absent, "
        f"{counts['vacuous']} vacuous, {counts['unrevertable']} unrevertable "
        f"of {counts['total']}; verdict {verdict}"
    )


def format_table(rows):
    """Format rows as an aligned plain-text table `(scenario, class, cause, line)`."""
    headers = ("scenario", "class", "cause", "line")
    w0 = max([len(headers[0])] + [len(r["scenario"]) for r in rows])
    w1 = max([len(headers[1])] + [len(r["class"]) for r in rows])
    w2 = max([len(headers[2])] + [len(r["cause"]) for r in rows])
    out = [f"{headers[0]:<{w0}}  {headers[1]:<{w1}}  {headers[2]:<{w2}}  {headers[3]}"]
    for r in rows:
        out.append(f"{r['scenario']:<{w0}}  {r['class']:<{w1}}  {r['cause']:<{w2}}  {r['line']}")
    return "\n".join(out)


# ---- scratch worktree lifecycle ------------------------------------------------------------

def remove_scratch(root, tree_dir):
    """Remove the scratch worktree cleanly, tolerating already-missing state."""
    run_git(["worktree", "remove", "--force", tree_dir], root)
    if os.path.exists(tree_dir):
        shutil.rmtree(tree_dir, ignore_errors=True)
    run_git(["worktree", "prune"], root)


def ensure_files_runner(tree_dir):
    """If `tree_dir`'s `bin/ledger.rs` predates SS1 (`--files`), write the compatible shim."""
    ledger_rs = os.path.join(tree_dir, LEDGER_BIN_REL)
    if not os.path.isfile(ledger_rs):
        return
    with open(ledger_rs, encoding="utf-8") as fh:
        text = fh.read()
    if '"--files"' not in text:
        with open(ledger_rs, "w", encoding="utf-8") as fh:
            fh.write(COMPAT_LEDGER_RS)


def revert_prod_paths(base, prod_paths, root, tree_dir):
    """Restore each production path in `tree_dir` to `base`, or delete it if `base` lacks it."""
    in_base = paths_in_base(base, prod_paths, root)
    to_checkout = sorted(p for p in prod_paths if p in in_base)
    to_delete = sorted(p for p in prod_paths if p not in in_base)
    if to_checkout:
        p = run_git(["checkout", base, "--", *to_checkout], tree_dir)
        if p.returncode != 0:
            raise RuntimeError(f"git checkout {base} failed: {p.stderr.strip()}")
    for rel in to_delete:
        full = os.path.join(tree_dir, rel)
        if os.path.lexists(full):
            os.remove(full)


# ---- core check ----------------------------------------------------------------------------

def check_diff(base, head, root, keep=False, out=None):
    """Run the red-first check for `base..head` and return the JSON-serializable record."""
    stream = sys.stdout if out is None else out
    scenarios = changed_scenarios(base, head, root)
    if not scenarios:
        reason = "no new or changed scenario"
        print(f"red-first: SKIP {reason}", file=stream)
        return {
            "base": base,
            "head": head,
            "verdict": "skip",
            "skip": reason,
            "counts": {"red": 0, "absent": 0, "vacuous": 0, "unrevertable": 0, "total": 0},
            "rows": [],
        }

    prod_paths = changed_prod(base, head, root)
    if not prod_paths:
        reason = "no production change (scenario-only; its proof is the mutant)"
        print(f"red-first: SKIP {reason}", file=stream)
        return {
            "base": base,
            "head": head,
            "verdict": "skip",
            "skip": reason,
            "counts": {"red": 0, "absent": 0, "vacuous": 0, "unrevertable": 0, "total": 0},
            "rows": [],
        }

    tree_dir = os.path.join(root, SCRATCH_REL)
    target_dir = os.path.join(root, "target", "redfirst")
    remove_scratch(root, tree_dir)
    os.makedirs(os.path.dirname(tree_dir), exist_ok=True)

    succeeded = False
    try:
        add = run_git(["worktree", "add", "--detach", tree_dir, head], root)
        if add.returncode != 0:
            raise RuntimeError(f"git worktree add failed for {head}: {add.stderr.strip()}")

        revert_prod_paths(base, prod_paths, root, tree_dir)
        ensure_files_runner(tree_dir)

        build = run_build(tree_dir, target_dir)
        build_error = None
        if build.returncode != 0:
            err_line, loc = parse_build_error(build.stderr)
            detail = f"{loc}: {err_line}" if loc else err_line
            build_error = detail
            print(f"unrevertable: {detail}", file=stream)
            rows = [
                {
                    "scenario": sc,
                    "class": "unrevertable",
                    "cause": "build",
                    "line": detail,
                }
                for sc in scenarios
            ]
        else:
            binary = os.path.join(target_dir, "debug", "gx-ledger")
            led = run_ledger(binary, tree_dir, scenarios)
            if led.returncode != 0:
                raise RuntimeError(f"gx-ledger --files failed (rc={led.returncode}): {led.stderr.strip()}")
            rows = parse_ledger_output(led.stdout, scenarios)

        counts, verdict = summarize(rows)
        print(format_table(rows), file=stream)
        print(format_report_line(counts, verdict), file=stream)
        succeeded = True

        rec = {
            "base": base,
            "head": head,
            "verdict": verdict,
            "counts": counts,
            "rows": rows,
        }
        if build_error is not None:
            rec["build_error"] = build_error
        return rec
    finally:
        if not (keep and succeeded):
            remove_scratch(root, tree_dir)


def history_commits(count, head, root):
    """Return up to `count` `(base, head)` pairs walking first-parent commits from `head`."""
    if count <= 0:
        return []
    p = run_git(["rev-list", "--first-parent", "--parents", "-n", str(count), head], root)
    if p.returncode != 0:
        raise RuntimeError(f"git rev-list failed for {head}: {p.stderr.strip()}")
    pairs = []
    for ln in p.stdout.splitlines():
        parts = ln.split()
        if len(parts) >= 2:
            pairs.append((parts[1], parts[0]))
    return pairs


def write_json(path, record, append=False):
    parent = os.path.dirname(os.path.abspath(path))
    if parent:
        os.makedirs(parent, exist_ok=True)
    mode = "a" if append else "w"
    with open(path, mode, encoding="utf-8") as fh:
        if append:
            fh.write(json.dumps(record, sort_keys=True) + "\n")
        else:
            fh.write(json.dumps(record, indent=2, sort_keys=True) + "\n")


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--base", help="base commit SHA or ref to revert production files to")
    ap.add_argument("--head", default="HEAD", help="head commit SHA or ref (default: HEAD)")
    ap.add_argument("--history", type=int, help="check the last N first-parent commits, appending JSONL to --json")
    ap.add_argument("--json", dest="json_out", help="write JSON result (or append JSONL with --history)")
    ap.add_argument("--keep", action="store_true", help="keep target/redfirst/tree after a successful run")
    ap.add_argument("--strict", action="store_true", help="exit 1 when the verdict is none-red")
    ap.add_argument("--root", default=ROOT, help=argparse.SUPPRESS)
    a = ap.parse_args(argv)

    if a.history is not None and a.base is not None:
        ap.error("--base and --history cannot be used together")
    if a.history is None and a.base is None:
        ap.error("one of --base or --history is required")
    if a.history is not None and a.history < 0:
        ap.error("--history must be non-negative")

    root = os.path.abspath(a.root)
    if a.history is not None:
        pairs = history_commits(a.history, a.head, root)
        failed = False
        for i, (base_sha, head_sha) in enumerate(pairs):
            keep_this = a.keep and (i == len(pairs) - 1)
            rec = check_diff(base_sha, head_sha, root, keep=keep_this)
            if a.json_out:
                write_json(a.json_out, rec, append=True)
            if a.strict and rec["verdict"] == "none-red":
                failed = True
        return 1 if failed else 0

    rec = check_diff(a.base, a.head, root, keep=a.keep)
    if a.json_out:
        write_json(a.json_out, rec, append=False)
    return 1 if (a.strict and rec["verdict"] == "none-red") else 0


if __name__ == "__main__":
    sys.exit(main())
