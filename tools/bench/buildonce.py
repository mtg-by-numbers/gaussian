#!/usr/bin/env python3
"""Build the bench binary once per source state and hand it to every shard (#4348).

    python3 tools/bench/buildonce.py ensure [--sha SHA] [--cache DIR]   print the path of gx-bench, building it if absent
    python3 tools/bench/buildonce.py key [--sha SHA]                    print the cache key

The pins workflow's `bench-build` job runs `ensure` once; each `bench` shard runs it again, finds the
binary and measures at once (`run.py --bin PATH`). A shard that cannot find the binary (it landed on another
box) builds it itself under the same lock, so the layout works with any runner placement, only slower.

The binary is the one `run.py` builds itself: `cargo build --release -p gx-bench --bin gx-bench`, in the
source tree of SHA (`git archive`), so the profile, the flags and the toolchain pin are the tree's own.
The cache key is widecheck.build_key (the tree objects of every crate and every input tools/ci/benched.py
names) plus the profile, so a commit that touches nothing the bench reads reuses the binary.

What the binary needs at run time besides itself: the card release, found through `.cards/oracle-grammar` under
the workspace root baked into the binary (CARGO_MANIFEST_DIR) or `GX_ORACLE_DIR` (which run.py does not pass to
the measured program: its environment is fixed so counts do not move). So the source tree stays beside the binary
(`<key>/src`) with the card release linked into it (tools/cards/fetch.sh run there). Nothing else is read: the deck
lists the real rows use are in the release or compiled in (`include_str!`). A shard needs no toolchain to measure.

Layout: `<cache>/bench-bin/<key>/{gx-bench, src/}`. The binary is published by a rename of a file in its
own directory, so a reader sees the whole file or none; a lock per key lets one build run at a time and a second
caller take the first one's result. `target/` is removed after the copy (it is several GB).
"""
import argparse
import fcntl
import os
import shutil
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
PROFILE = "release"
KEEP = 4  # binaries kept in the cache (each with its source tree)


def default_cache():
    return os.environ.get("GX_BENCH_BIN_CACHE") or os.path.join(os.path.expanduser("~"), ".cache", "gaussian", "bench-bin")


def head_sha():
    return os.environ.get("GITHUB_SHA") or subprocess.run(
        ["git", "-C", ROOT, "rev-parse", "HEAD"], capture_output=True, text=True, check=True).stdout.strip()


def key_of(sha, root=ROOT):
    import widecheck
    return f"{widecheck.build_key(sha, root)}-{PROFILE}"


def prune(cache, keep=KEEP):
    dirs = [os.path.join(cache, d) for d in os.listdir(cache) if os.path.isdir(os.path.join(cache, d)) and d != "locks"]
    dirs.sort(key=os.path.getmtime, reverse=True)
    for d in dirs[keep:]:
        shutil.rmtree(d, ignore_errors=True)


def ensure(sha, cache):
    """Path of the gx-bench binary built at `sha`; builds it under the key's lock when the cache lacks it."""
    key = key_of(sha)
    d = os.path.join(cache, key)
    dest = os.path.join(d, "gx-bench")
    if os.path.isfile(dest):  # the common case for a shard: no lock, no wait
        os.utime(d)
        return dest
    os.makedirs(os.path.join(cache, "locks"), exist_ok=True)
    with open(os.path.join(cache, "locks", key), "w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        if os.path.isfile(dest):
            os.utime(d)
            return dest
        src, target = os.path.join(d, "src"), os.path.join(d, "target")
        shutil.rmtree(d, ignore_errors=True)  # a killed build's leftovers
        os.makedirs(src)
        t0 = time.time()
        try:
            arch = subprocess.run(["git", "-C", ROOT, "archive", sha], capture_output=True, check=True).stdout
            subprocess.run(["tar", "-x", "-C", src], input=arch, check=True)
            # the card release, linked at src/.cards/oracle-grammar (the path the binary bakes in)
            subprocess.run(["bash", os.path.join(src, "tools", "cards", "fetch.sh")], check=True,
                           stdout=subprocess.DEVNULL, cwd=src)
            env = dict(os.environ, CARGO_TARGET_DIR=target)
            p = subprocess.run(["cargo", "build", "--release", "-q", "-p", "gx-bench", "--bin", "gx-bench"],
                               cwd=src, env=env)
            if p.returncode:
                raise SystemExit(f"buildonce: cargo build at {sha[:10]} failed (exit {p.returncode})")
            fd, tmp = tempfile.mkstemp(prefix=".gx-bench-", dir=d)
            with os.fdopen(fd, "wb") as out, open(os.path.join(target, PROFILE, "gx-bench"), "rb") as built:
                shutil.copyfileobj(built, out)
            os.chmod(tmp, 0o755)
            os.replace(tmp, dest)
        except BaseException:
            shutil.rmtree(d, ignore_errors=True)
            raise
        shutil.rmtree(target, ignore_errors=True)
        print(f"buildonce: built gx-bench at {sha[:10]} in {time.time() - t0:.0f} s ({key})", file=sys.stderr)
    prune(cache)
    return dest


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    for name in ("ensure", "key"):
        s = sub.add_parser(name)
        s.add_argument("--sha")
        s.add_argument("--cache", default=default_cache())
    a = ap.parse_args(argv)
    sha = a.sha or head_sha()
    if a.cmd == "key":
        print(key_of(sha))
        return 0
    os.makedirs(a.cache, exist_ok=True)
    print(ensure(sha, a.cache))
    return 0


if __name__ == "__main__":
    sys.exit(main())
