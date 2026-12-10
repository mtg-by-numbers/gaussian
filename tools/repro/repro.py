"""Repro kit: one entry point behind build.sh, flake.sh, seed.sh and cost.sh.

    repro.py build [--out DIR] [--profile fast|release]
    repro.py flake CRATE TEST [N] [--load K]
    repro.py seed SEED [--seats 4] [--turns N] [--timeout S]
    repro.py cost ROW@SEATS [--top 25]

Every verb ends with one verdict line. Output goes under .spike/repro/ in the
worktree (gitignored); built binaries live in ~/.cache/gaussian/repro/<short sha>-<profile>.
`fast` (no LTO, Cargo.toml [profile.fast]) serves build, seed and flake; `cost` counts instructions, so it
builds and reads `release`, the gate's profile. The two never share a directory.
"""
import argparse
import concurrent.futures as cf
import json
import os
import re
import shutil
import subprocess
import sys
import time

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "lib"))
from jobs import job_budget  # noqa: E402

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
OUT = os.path.join(ROOT, ".spike", "repro")
CACHE = os.path.expanduser("~/.cache/gaussian/repro")
HEAD_WALL = 570  # every verb stays under ten minutes
PROFILES = ("fast", "release")


class Usage(Exception):
    pass


def sh(cmd, **kw):
    return subprocess.run(cmd, cwd=kw.pop("cwd", ROOT), text=True, **kw)


def head_sha():
    return sh(["git", "rev-parse", "--short=10", "HEAD"], capture_output=True).stdout.strip()


def default_dir(sha=None, profile="fast"):
    return os.path.join(CACHE, f"{sha or head_sha()}-{profile}")


def cargo(args, **kw):
    cb = os.path.expanduser("~/.cargo/bin")
    env = dict(os.environ, PATH=os.environ["PATH"] + os.pathsep + cb, CARGO_BUILD_JOBS=job_budget())
    return sh(["nice", "-n", "19", "cargo"] + args, env=env, **kw)


# ---- manifest ------------------------------------------------------------------------

def manifest_line(crate, test, path, sha):
    return "\t".join([crate, test, path, sha])


def read_manifest(path):
    """[(crate, test, binary path, sha)]; a malformed line is an error, not skipped."""
    rows = []
    with open(path) as f:
        for n, line in enumerate(f, 1):
            line = line.rstrip("\n")
            if not line or line.startswith("#"):
                continue
            cols = line.split("\t")
            if len(cols) != 4 or not all(cols):
                raise ValueError(f"{path}:{n}: want crate, test, path, sha separated by tabs")
            rows.append(tuple(cols))
    return rows


def find(rows, crate, test):
    hits = [r for r in rows if r[0] == crate and r[1] == test]
    if not hits and test != "tests":
        # A crate's tests/*.rs are modules of its one test binary, `tests` (tests/main.rs).
        hits = [r for r in rows if r[0] == crate and r[1] == "tests"]
    if not hits:
        known = ", ".join(sorted({f"{r[0]} {r[1]}" for r in rows if r[0] == crate})) or "no such crate"
        raise Usage(f"no manifest entry for {crate} {test} ({known})")
    return hits[0]


def ensure_manifest(profile="fast"):
    d = default_dir(profile=profile)
    mf = os.path.join(d, "manifest.tsv")
    if os.path.exists(mf):
        return mf
    print(f"no manifest for {head_sha()}; building", file=sys.stderr)
    return build(d, profile=profile)


def package_name(pid, fallback):
    """The crate of a cargo package id: `path+file:///x/crates/gx-a#0.0.0` or `name 0.0.0 (path+...)`
    or `registry+...#name@1.0`."""
    m = re.match(r"^[^#]*/([^/#]+)#(?:([^@]+)@)?", pid) or re.match(r"^(\S+) ", pid)
    if not m:
        return fallback
    return m.group(2) if m.lastindex and m.lastindex >= 2 and m.group(2) else m.group(1)


def build(out=None, full=False, profile="fast"):
    if profile not in PROFILES:
        raise Usage(f"--profile is one of {', '.join(PROFILES)}")
    sha = head_sha()
    out = os.path.abspath(out or default_dir(sha, profile))
    shutil.rmtree(os.path.join(out, "bin"), ignore_errors=True)
    os.makedirs(os.path.join(out, "bin"))
    sh(["bash", "tools/cards/fetch.sh"], stdout=subprocess.DEVNULL)
    rows = []

    def keep(crate, name, src):
        dst = os.path.join(out, "bin", f"{crate}.{name}")
        shutil.copy2(src, dst)
        if not full and not name.startswith(("bin:", "example:")):
            subprocess.run(["strip", "--strip-debug", dst], check=False)  # 120 MB to 20 MB; names stay
        rows.append(manifest_line(crate, name, dst, sha))

    # The games and the bench binary, in the profile asked for (cargo puts them under target/<profile>/).
    rel = cargo(["build", "--profile", profile, "-p", "gx-bench", "--bin", "gx-bench", "--example", "play"])
    if rel.returncode:
        raise RuntimeError(f"{profile} build failed")
    keep("gx-bench", "bin:gx-bench", os.path.join(ROOT, "target", profile, "gx-bench"))
    keep("gx-bench", "bin:play", os.path.join(ROOT, "target", profile, "play"))
    # Test profile: every test binary. The release dir is for cost.sh alone and holds the two bench binaries.
    if profile == "fast":
        p = cargo(["test", "--workspace", "--no-run", "--message-format=json"],
                  stdout=subprocess.PIPE)
        if p.returncode:
            raise RuntimeError("test build failed")
        for line in p.stdout.splitlines():
            try:
                m = json.loads(line)
            except ValueError:
                continue
            if m.get("reason") != "compiler-artifact" or not m.get("executable"):
                continue
            if not m.get("profile", {}).get("test"):
                continue
            crate = package_name(m["package_id"], m["target"]["name"])
            keep(crate, m["target"]["name"], m["executable"])
    with open(os.path.join(out, "manifest.tsv"), "w") as f:
        f.write("\n".join(sorted(rows)) + "\n")
    if out.startswith(CACHE + os.sep):  # keep this sha's dirs (every profile) and the newest other one
        old = sorted((os.path.getmtime(os.path.join(CACHE, x)), x) for x in os.listdir(CACHE)
                     if not x.startswith(sha + "-"))
        for _, x in old[:-1]:
            shutil.rmtree(os.path.join(CACHE, x), ignore_errors=True)
    print(f"build: {len(rows)} binaries at {sha}, manifest {out}/manifest.tsv")
    print(out)
    return os.path.join(out, "manifest.tsv")


# ---- flake ---------------------------------------------------------------------------

def run_test(binary, cwd, log, args=()):
    env = dict(os.environ, CARGO_MANIFEST_DIR=cwd, RUST_BACKTRACE="1")
    with open(log, "w") as f:
        p = subprocess.run([binary, *args], cwd=cwd, env=env, stdout=f, stderr=subprocess.STDOUT)
    return p.returncode


def flake(crate, test, n=40, load=None, manifest=None):
    mf = manifest or ensure_manifest()
    _, target, binary, _ = find(read_manifest(mf), crate, test)
    # The file's module of the crate's one binary, or the whole of a binary of its own.
    args = [f"{test}::"] if target != test else []
    cwd = os.path.join(ROOT, "crates", crate)
    cwd = cwd if os.path.isdir(cwd) else ROOT
    load = load or max(1, (os.cpu_count() or 2) // 2)
    d = os.path.join(OUT, "flake", f"{crate}-{test}")
    os.makedirs(d, exist_ok=True)
    deadline = time.time() + HEAD_WALL
    failed, done, started, passed = None, 0, 0, 0
    with cf.ThreadPoolExecutor(load) as ex:
        live = {}
        while (started < n or live) and failed is None:
            while started < n and len(live) < load and time.time() < deadline:
                started += 1
                log = os.path.join(d, f"run{started:03d}.log")
                live[ex.submit(run_test, binary, cwd, log, args)] = (started, log)
            if not live:
                break
            fin, _ = cf.wait(live, return_when=cf.FIRST_COMPLETED)
            for fut in sorted(fin, key=lambda x: live[x][0]):
                r, log = live.pop(fut)
                done += 1
                if fut.result() == 0:
                    passed += 1
                elif failed is None or r < failed[0]:
                    failed = (r, log)
        for fut, (r, log) in live.items():  # let the rest finish so no child outlives the verb
            if fut.result() == 0:
                passed += 1
            elif failed is None or r < failed[0]:
                failed = (r, log)
    # drop passing logs, keep the failure
    for name in os.listdir(d):
        p = os.path.join(d, name)
        if not failed or p != failed[1]:
            os.remove(p)
    note = "" if started == n or failed else f" (wall cap hit after {started} starts)"
    if failed:
        v = f"flake: {passed}/{n} passed, first failure at run {failed[0]}, log {failed[1]}"
    else:
        v = f"flake: {passed}/{n} passed, no failure at load {load}{note}"
    print(v)
    return 1 if failed else 0


# ---- seed ----------------------------------------------------------------------------

def seed_runfile(seed, turns):
    # The play runner takes the turn cap as a decision cap (`cap`); a turn limit is its fixed TURNS (240).
    cap = turns * 400 if turns else 20000
    d = os.path.join(OUT, "seed")
    os.makedirs(d, exist_ok=True)
    path = os.path.join(d, f"seed{seed}.toml")
    with open(path, "w") as f:
        f.write(f'''[run]
name = "seed{seed}"
decks = ["001", "002", "004", "005"]
lists = "ids"
standins = true
orders = ["0123"]
seeds = [{seed}, {seed}]
cap = {cap}
out = "seed{seed}.jsonl"

[[seat]]
policy = "commander"
''')
    return path, os.path.join(d, f"seed{seed}.jsonl"), cap


def seed(seed_n, seats=4, turns=None, timeout=300, manifest=None):
    if seats != 4:
        raise Usage("the play runner seats four only (--seats 4)")
    mf = manifest or ensure_manifest()
    _, _, binary, _ = find(read_manifest(mf), "gx-bench", "bin:play")
    run, out, cap = seed_runfile(seed_n, turns)
    if os.path.exists(out):
        os.remove(out)
    t = time.time()
    try:
        p = subprocess.run([binary, run, "--workers", "1"], cwd=ROOT, text=True, timeout=timeout,
                           stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    except subprocess.TimeoutExpired as e:
        log = os.path.join(os.path.dirname(out), f"seed{seed_n}.timeout.log")
        with open(log, "wb") as f:
            f.write(e.stdout or b"")
        print(f"seed: {seed_n} no result in {timeout}s; the runner writes a row only when a game ends,"
              f" so a loop between decisions shows no turns (output {log}); lower --turns to hit the cap")
        return 1
    row = None
    if os.path.exists(out):
        with open(out) as f:
            lines = [json.loads(x) for x in f if x.strip()]
        row = lines[-1] if lines else None
    if not row:
        print(p.stdout[-2000:])
        print(f"seed: {seed_n} no row written, runner exit {p.returncode}")
        return 1
    print(json.dumps(row))
    oc = row.get("outcome")
    verdict = (f"seed: {seed_n} {oc} turns={row.get('turns')} decisions={row.get('decisions')} "
               f"winners={row.get('winners')} hash={row.get('hash')} in {time.time() - t:.0f}s")
    if oc in ("deccap", "turncap"):
        verdict += f" (loop: cap {cap} decisions; the row above is the last progress the runner records)"
    print(verdict)
    return 0 if oc == "ended" else 1


# ---- cost ----------------------------------------------------------------------------

def parse_row(s):
    m = re.fullmatch(r"([A-Za-z0-9_]+)@(\d+)", s)
    if not m:
        raise Usage(f"row must look like real_cmdr_game@4, got {s!r}")
    return m.group(1), int(m.group(2))


def inclusive(path):
    """{symbol: inclusive Ir} from callgrind_annotate --inclusive=yes."""
    p = subprocess.run(["callgrind_annotate", "--inclusive=yes", "--threshold=100", path],
                       capture_output=True, text=True)
    out = {}
    for line in p.stdout.splitlines():
        m = re.match(r"^\s*([\d,]+)\s+(?:\([^)]*\)\s+)?(\S.*?)\s*$", line)
        if m and ":" in m.group(2):
            sym = m.group(2).split(":", 1)[1]
            sym = re.sub(r"\s+\[[^\]]*\]$", "", sym)
            out[sym] = max(out.get(sym, 0), int(m.group(1).replace(",", "")))
    return out


def cost(row, top=25, manifest=None, count=None):
    name, seats = parse_row(row)
    sys.path.insert(0, os.path.join(ROOT, "tools", "bench"))
    import run as bench  # the gate's own counter: same env, same counts, same link
    rows = sorted(set(bench.COUNTS) | set(bench._SUITE) | set(bench._REPORT_ONLY_4))
    if name not in rows:
        raise Usage(f"unknown row {name}; rows: {', '.join(rows)}")
    mf = manifest or ensure_manifest("release")
    _, _, binary, _ = find(read_manifest(mf), "gx-bench", "bin:gx-bench")
    os.environ.setdefault(bench.SCRATCH_ENV, os.path.join(OUT, "cost-scratch"))
    bench.PINNED["path"] = binary
    bench.CACHE_SIM = False
    d = os.path.join(OUT, "cost")
    os.makedirs(d, exist_ok=True)
    # Rows with no entry in COUNTS (the whole-game rows) run once, as startup.py does.
    n = count or (bench.COUNTS[name][1] if name in bench.COUNTS else 1)
    keep = os.path.join(d, f"{name}@{seats}.callgrind.out")
    if os.path.exists(keep):
        os.remove(keep)  # callgrind adds to an existing out file
    r, err, _ = bench.callgrind(name, seats, n, keep=keep)
    if r is None:
        print(f"cost: {name}@{seats} failed: {err}")
        return 1
    syms = inclusive(keep)
    total = r["ir"]
    every = sorted(syms.items(), key=lambda kv: -kv[1])
    ranked = every[:top]
    print(f"{'inclusive Ir':>16} {'share':>7}  function (n={n}, Ir includes the one-time setup)")
    for s, v in ranked:
        print(f"{v:>16,} {100 * v / total:>6.1f}%  {bench.short(s)}")
    # the entry chain (main and its callers) holds ~100%; the verdict names the first function below it
    useful = next((x for x in every if x[1] < 0.99 * total), every[0])
    print(f"cost: {name}@{seats} {total:,} Ir, top function {bench.short(useful[0])} "
          f"{100 * useful[1] / total:.1f}% (out {keep})")
    return 0


# ---- cli -----------------------------------------------------------------------------

def main(argv):
    ap = argparse.ArgumentParser(prog="repro", description=__doc__.splitlines()[0])
    sub = ap.add_subparsers(dest="verb", required=True)
    b = sub.add_parser("build")
    b.add_argument("--out")
    b.add_argument("--profile", choices=PROFILES, default="fast",
                   help="cargo profile of the bench binary and play (default fast; release is what cost.sh reads)")
    b.add_argument("--full", action="store_true", help="keep test debug info (line numbers in backtraces)")
    f = sub.add_parser("flake")
    f.add_argument("crate")
    f.add_argument("test")
    f.add_argument("n", nargs="?", type=int, default=40)
    f.add_argument("--load", type=int)
    f.add_argument("--manifest")
    s = sub.add_parser("seed")
    s.add_argument("seed", type=int)
    s.add_argument("--seats", type=int, default=4)
    s.add_argument("--turns", type=int)
    s.add_argument("--timeout", type=int, default=300)
    s.add_argument("--manifest")
    c = sub.add_parser("cost")
    c.add_argument("row")
    c.add_argument("--top", type=int, default=25)
    c.add_argument("--n", type=int, help="the row's count (default: the gate's large count, 1 for whole games)")
    c.add_argument("--manifest")
    a = ap.parse_args(argv)
    try:
        if a.verb == "build":
            build(a.out, a.full, a.profile)
            return 0
        if a.verb == "flake":
            if a.n < 1 or (a.load is not None and a.load < 1):
                raise Usage("N and --load must be at least 1")
            return flake(a.crate, a.test, a.n, a.load, a.manifest)
        if a.verb == "seed":
            return seed(a.seed, a.seats, a.turns, a.timeout, a.manifest)
        return cost(a.row, a.top, a.manifest, a.n)
    except Usage as e:
        print(f"{a.verb}: usage: {e}")
        return 2
    except (RuntimeError, ValueError) as e:
        print(f"{a.verb}: failed: {e}")
        return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
