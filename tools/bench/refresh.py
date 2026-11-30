#!/usr/bin/env python3
"""Re-measure every published gaussian number at one commit and re-make every page from it (owner-approved).

  python3 tools/bench/refresh.py [--allow-dirty PATH,...] [--plan]
  python3 tools/bench/refresh.py --verify     # the end checks alone, on the files as they are

At the checkout's commit, with `crates/` (and the workspace's Cargo.toml, Cargo.lock and
rust-toolchain.toml) equal to the commit's files and a fresh release build of gx-bench, it runs, in order:

  1. the suite under the hardware counter where perf counts (`run.py --backend perf`), then under
     Callgrind with that run as the fallback (`run.py --fallback`); both runs pin one copy of the binary;
  2. the new baseline: `regress.py --refresh --from` the Callgrind run (unchanged: it keeps
     `decisions_per_turn`, the `gate` object and each row's tolerance, prints the before/after table of the
     gated rows and runs page.py); the outgoing baseline is first kept in bench-reference.json's history;
  3. gaussian's half of the search sim (`search_sim.py gx`, then `assemble --gaussian-only`) and of the
     scaling sweep (`scale.py --gaussian-only`); the reference engines' values stay as committed;
  4. the analytics row of this commit (`analytics.py snapshot`), which writes the roadmap, whose speed
     measure is a `from` rule;
  5. every page and the manifest (`page.py`, `article_charts.py`).

Then it fails unless every file it wrote names the same commit and build, and every measurement names
the SHA-256 of the binary it built (gap 7: the commit and build fields describe the checkout; the hash
ties the numbers to the binary). A tree whose `crates/` differs from the commit fails before anything
runs, unless each differing path is named in --allow-dirty; those paths are then recorded in the
baseline (`tree`) and printed on every page's provenance line.

The clean-tree check reads git's index file directly (no git process): a file whose content no longer
hashes to its index entry, or a file the index lacks, is a difference. Changes staged but not committed
are not seen. Scratch output (logs, raw runs, Callgrind files) goes under the workspace
(GX_BENCH_SCRATCH, default target/bench-scratch), never /tmp; GX_BENCH_WORKERS and GX_BENCH_TIMEOUT
bound the measurement (tools/bench/run.py). `--plan` prints the steps and runs nothing. `--verify` runs
only the end checks (one commit, build and binary across the files, then each generator's --check)
against the built binary and the files on disk: what a publish round runs after regenerating pages.
"""
import argparse
import hashlib
import json
import os
import shutil
import struct
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import run as R  # noqa: E402

ROOT = R.ROOT
SPEC = os.path.join(ROOT, "docs", "hld", "spec")
BASELINE = os.path.join(SPEC, "bench-baseline.json")
REFERENCE = os.path.join(SPEC, "bench-reference.json")
SEARCH_SIM = os.path.join(SPEC, "bench-search-sim.json")
SCALING = os.path.join(SPEC, "bench-scaling.json")
ANALYTICS = os.path.join(SPEC, "analytics.json")
MANIFEST = os.path.join(SPEC, "bench-manifest.json")
# What the binary is built from: a difference here means the numbers are not the commit's.
SOURCES = ("crates/", "Cargo.toml", "Cargo.lock", "rust-toolchain.toml")
PY = sys.executable


# ---------------------------------------------------------------- the tree against the commit

def gitdir():
    dot = os.path.join(ROOT, ".git")
    if os.path.isfile(dot):
        with open(dot) as f:
            return os.path.normpath(os.path.join(ROOT, f.read().split(":", 1)[1].strip()))
    return dot


def index_entries(path):
    """{path: (mode, sha1)} from a git index file (versions 2 and 3), or None when unreadable."""
    try:
        with open(path, "rb") as f:
            data = f.read()
    except OSError:
        return None
    if data[:4] != b"DIRC":
        return None
    ver, n = struct.unpack(">II", data[4:12])
    if ver not in (2, 3):
        return None
    pos, out = 12, {}
    for _ in range(n):
        mode = struct.unpack(">I", data[pos + 24:pos + 28])[0]
        sha = data[pos + 40:pos + 60].hex()
        flags = struct.unpack(">H", data[pos + 60:pos + 62])[0]
        start = pos + 62 + (2 if ver == 3 and flags & 0x4000 else 0)
        end = data.index(b"\0", start)
        out[data[start:end].decode("utf-8", "surrogateescape")] = (mode, sha)
        pos += (end - pos + 8) & ~7
    return out


def blob_sha(path, mode):
    if mode & 0o170000 == 0o120000:
        body = os.readlink(path).encode()
    else:
        with open(path, "rb") as f:
            body = f.read()
    return hashlib.sha1(b"blob %d\0" % len(body) + body).hexdigest()


def in_scope(p):
    return any(p == s or (s.endswith("/") and p.startswith(s)) for s in SOURCES)


def differences():
    """Paths under SOURCES whose working copy differs from the index (changed, missing or untracked);
    None when the index cannot be read."""
    idx = index_entries(os.path.join(gitdir(), "index"))
    if idx is None:
        return None
    out = []
    for p, (mode, sha) in sorted(idx.items()):
        if not in_scope(p) or mode & 0o170000 == 0o160000:
            continue
        full = os.path.join(ROOT, p)
        if not os.path.lexists(full):
            out.append(p)
        elif blob_sha(full, mode) != sha:
            out.append(p)
    for dp, dn, fn in os.walk(os.path.join(ROOT, "crates")):
        dn[:] = sorted(d for d in dn if d not in ("target", "__pycache__"))
        for f in fn:
            p = os.path.relpath(os.path.join(dp, f), ROOT)
            if p not in idx and not f.endswith(".pyc"):
                out.append(p)
    return sorted(set(out))


# ---------------------------------------------------------------- steps

def step(name, cmd, log_dir, env=None):
    """Runs one step, its output to log_dir/<name>.log; exits on failure."""
    t0 = time.time()
    print(f"refresh: {name}: {' '.join(os.path.relpath(c, ROOT) if c.startswith(ROOT) else c for c in cmd)}",
          flush=True)
    with open(os.path.join(log_dir, f"{name}.log"), "w") as log:
        p = subprocess.run(cmd, cwd=ROOT, stdout=log, stderr=subprocess.STDOUT, env=dict(os.environ, **(env or {})))
    print(f"refresh: {name}: rc={p.returncode} {time.time() - t0:.0f}s", flush=True)
    if p.returncode != 0:
        with open(os.path.join(log_dir, f"{name}.log")) as f:
            tail = f.read().splitlines()[-15:]
        print("\n".join(f"  | {x}" for x in tail))
        raise SystemExit(f"refresh: FAIL at {name} (log: {os.path.relpath(log_dir, ROOT)}/{name}.log)")
    return p


def load(path):
    with open(path, encoding="utf-8") as f:
        return json.load(f)


def keep_outgoing(old):
    """Puts the outgoing baseline into bench-reference.json's history, unless its commit is there."""
    ref = load(REFERENCE)
    hist = ref.setdefault("history", {}).setdefault("baselines", [])
    if any(h.get("commit") == old.get("commit") for h in hist):
        return False
    vals = {f"{r['bench']}@{r['seats']}": r["instructions"] for r in old.get("results", [])
            if r.get("instructions") is not None}
    hist.append({"pr": None, "date": (old.get("date") or "")[:10] or None,
                 "change": f"the baseline measured at {str(old.get('commit'))[:10]}", "commit": old.get("commit"),
                 "seats": 4, **{k: vals.get(f"{k}@4") for k in ("transition", "cast_resolve", "search_mark")},
                 "build": old.get("build"), "rows": vals})
    with open(REFERENCE, "w", encoding="utf-8") as f:
        f.write(json.dumps(ref, indent=1) + "\n")
    return True


def consistency(commit, build, digest):
    """Every file the refresh wrote names `commit`, `build` and `digest`; the problems, else []."""
    out = []

    def want(where, got_commit, got_build=None, got_digest=None):
        if str(got_commit or "")[:10] != commit[:10]:
            out.append(f"{where} names commit {str(got_commit)[:10]}, not {commit[:10]}")
        if got_build is not None and got_build != build:
            out.append(f"{where} names build {got_build!r}, not {build!r}")
        if got_digest is not None and got_digest != digest:
            out.append(f"{where} measured binary {str(got_digest)[:16]}, not the one built ({digest[:16]})")
        if got_digest is None and got_build is not None:
            out.append(f"{where} records no binary hash")
    b = load(BASELINE)
    want("bench-baseline.json", b.get("commit"), b.get("build"), b.get("binary_sha256"))
    fb = b.get("fallback") or {}
    if fb.get("backend") == "perf":
        if fb.get("binary_sha256") != digest:
            out.append(f"bench-baseline.json fallback measured binary {str(fb.get('binary_sha256'))[:16]}, not {digest[:16]}")
    s = load(SEARCH_SIM)
    want("bench-search-sim.json", s.get("gaussian_commit"), s.get("gaussian_build"), s.get("gaussian_binary_sha256"))
    for r in s.get("rows", []):
        if r.get("engine") == "gaussian" and (str(r.get("commit"))[:10] != commit[:10] or r.get("build") != build):
            out.append(f"bench-search-sim.json row {r.get('label')} D={r.get('depth')} {r.get('counter')} names "
                       f"{str(r.get('commit'))[:10]} / {r.get('build')!r}")
            break
    c = load(SCALING)
    want("bench-scaling.json", (c.get("commits") or {}).get("gaussian"), (c.get("builds") or {}).get("gaussian"),
         (c.get("binary_sha256") or {}).get("gaussian"))
    a = load(ANALYTICS)["rows"]
    row = next((r for r in a if str(r.get("commit"))[:10] == commit[:10]), None)
    if row is None:
        out.append(f"analytics.json has no row for {commit[:10]}")
    elif a[-1] is not row:
        # the page and the roadmap read the newest row; a dated row sorts before undated ones, so the
        # snapshot is taken without a date (backfill adds merge dates from git later)
        out.append(f"analytics.json's newest row is {str(a[-1].get('commit'))[:10]}, not {commit[:10]}")
    elif str((row.get("bench") or {}).get("baseline"))[:10] != commit[:10]:
        out.append(f"analytics.json row {commit[:10]} copies the baseline of {(row.get('bench') or {}).get('baseline')}")
    m = load(MANIFEST)
    for page in ("docs/bench/README.md", "docs/bench/methods.md", "docs/blog/09-search-copy-undo-playout.md",
                 "docs/blog/11-anatomy-of-a-reference-server.md"):
        e = m["pages"].get(page) or {}
        want(f"bench-manifest.json {page}", e.get("commit"), e.get("build"), e.get("binary_sha256"))
    return out


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--allow-dirty", default="", help="comma-separated paths under crates/ allowed to differ from "
                    "the commit (recorded on every page)")
    ap.add_argument("--plan", action="store_true", help="print the steps and run nothing")
    ap.add_argument("--verify", action="store_true", help="only the end checks, on the files as they are")
    a = ap.parse_args(argv)
    commit = R.commit()
    work = os.path.join(R.scratch(), f"refresh-{commit[:10]}")
    steps = [
        ("build", ["cargo", "build", "--release", "-q", "-p", "gx-bench"]),
        ("perf", [PY, "tools/bench/run.py", "--no-build", "--backend", "perf", "--out", f"{work}/perf.json"]),
        ("callgrind", [PY, "tools/bench/run.py", "--no-build", "--backend", "callgrind", "--fallback",
                       f"{work}/perf.json", "--out", f"{work}/callgrind.json"]),
        ("baseline", [PY, "tools/bench/regress.py", "--refresh", "--from", f"{work}/callgrind.json"]),
        ("search-sim-gx", [PY, "tools/bench/search_sim.py", "gx", "--no-build", "--out", f"{work}/ss"]),
        ("search-sim", [PY, "tools/bench/search_sim.py", "assemble", "--gx", f"{work}/ss", "--gaussian-only"]),
        ("scaling", [PY, "tools/bench/scale.py", "--no-build", "--gaussian-only"]),
        ("analytics", [PY, "-I", "tools/analytics/analytics.py", "snapshot", "--commit", commit]),
        ("roadmap", [PY, "tools/site/roadmap.py"]),
        ("pages", [PY, "tools/bench/page.py"]),
        ("articles", [PY, "tools/bench/article_charts.py"]),
    ]
    if a.plan:
        print(f"refresh: at {commit[:10]}, scratch {os.path.relpath(work, ROOT)}")
        for name, cmd in steps:
            print(f"  {name}: {' '.join(cmd)}")
        return 0
    if a.verify:
        if not os.path.exists(R.BIN):
            print("refresh: FAIL: no built gx-bench to verify against (cargo build --release -p gx-bench)")
            return 1
        return finish(commit, R.sha256(R.BIN), [])
    for tool in ("valgrind", "cargo"):
        if not shutil.which(tool):
            print(f"refresh: FAIL: {tool} is not on PATH")
            return 1
    dirty = differences()
    if dirty is None:
        print("refresh: FAIL: cannot read the git index to compare crates/ with the commit")
        return 1
    allowed = [p for p in a.allow_dirty.split(",") if p]
    extra = [p for p in dirty if p not in allowed]
    if extra:
        print("refresh: FAIL: crates/ differs from the commit; commit, revert or name each with --allow-dirty:\n  "
              + "\n  ".join(extra))
        return 1
    stale = [p for p in allowed if p not in dirty]
    if stale:
        print("refresh: FAIL: --allow-dirty names paths that do not differ: " + ", ".join(stale))
        return 1
    os.makedirs(work, exist_ok=True)
    print(f"refresh: at {commit[:10]}" + (f" with uncommitted {', '.join(dirty)}" if dirty else "")
          + f"; scratch {os.path.relpath(work, ROOT)}", flush=True)
    perf_ok = R.pick_backend("perf") == "perf" and shutil.which("perf") and subprocess.run(
        ["perf", "stat", "-x,", "-e", "instructions:u", "true"], capture_output=True, text=True).returncode == 0
    old = load(BASELINE)
    for name, cmd in steps:
        if name == "perf" and not perf_ok:
            print("refresh: perf: skipped (no hardware counter); the baseline keeps no fallback")
            continue
        if name == "callgrind" and not perf_ok:
            cmd = [c for c in cmd if c not in ("--fallback", f"{work}/perf.json")]
        if name == "baseline":
            # the measured run names its tree and must name the binary just built
            run = load(f"{work}/callgrind.json")
            if run.get("binary_sha256") != digest or (perf_ok and load(f"{work}/perf.json").get("binary_sha256") != digest):
                print("refresh: FAIL: a suite run measured a binary other than the one built")
                return 1
            if str(run.get("commit"))[:10] != commit[:10]:
                print(f"refresh: FAIL: the suite run names commit {run.get('commit')}, not {commit}")
                return 1
            run["tree"] = {"clean": not dirty, "dirty": dirty}
            with open(f"{work}/callgrind.json", "w") as f:
                json.dump(run, f, indent=1)
                f.write("\n")
            if keep_outgoing(old):
                print(f"refresh: kept the outgoing baseline ({str(old.get('commit'))[:10]}) in bench-reference.json's history")
        step(name, cmd, work)
        if name == "build":
            digest = R.sha256(R.BIN)
            print(f"refresh: built gx-bench {digest[:16]} ({R.build_profile()})", flush=True)
    with open(os.path.join(work, "baseline.log")) as f:
        table = [ln for ln in f.read().splitlines() if ln.startswith(("Before/after", "row ")) or "@" in ln[:30]]
    return finish(commit, digest, table)


def finish(commit, digest, table):
    """The end checks: one commit, build and binary across the files, then each generator's --check."""
    problems = consistency(commit, R.build_profile(), digest)
    if problems:
        print("refresh: FAIL: the files do not name one commit, build and binary:\n  " + "\n  ".join(problems))
        return 1
    print("\n".join(table))
    print(f"refresh: every file names {commit[:10]}, {R.build_profile()}, binary {digest[:16]}")
    checks = [("page.py --check", [PY, "tools/bench/page.py", "--check"]),
              ("analytics --check", [PY, "-I", "tools/analytics/analytics.py", "--check"]),
              ("roadmap --check", [PY, "tools/site/roadmap.py", "--check"])]
    bad = []
    for name, cmd in checks:
        p = subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True)
        if p.returncode:
            bad.append(name)
            print(f"refresh: {name} fails:\n{p.stdout.strip()}")
    if bad:
        print("refresh: data written and consistent, but hand-written pages need the new numbers (above)")
        return 2
    print("refresh: PASS")
    return 0


if __name__ == "__main__":
    sys.exit(main())
