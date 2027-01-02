#!/usr/bin/env python3
"""tools/coverage/coverage.py's `measure`, cut into the jobs of .github/workflows/pins.yml: one job builds the
instrumented drivers, one job per leg runs a part of the inputs, one job joins them. As one job it no longer
fitted the 10 minutes.

    python3 -I tools/ci/coverage_split.py build --bins DIR [--target DIR]
    python3 -I tools/ci/coverage_split.py run --leg I/K|games --bins DIR --shares DIR
    python3 -I tools/ci/coverage_split.py join --bins DIR --shares DIR --out DIR --legs K

Leg I/K runs every K-th file of each input that names `files`, from the I-th; leg `games` runs the other
inputs. Each leg writes <input>.<leg>.profdata and leg-<leg>.json. `join` is `coverage.py measure` itself with
the build and the runs replaced by what the legs wrote, so its outputs are the same; it fails unless every one
of the legs 1..K and `games` is there, so that a lost leg is never read as lower coverage.
"""
import argparse
import json
import os
import shutil
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools" / "coverage"))
import coverage  # noqa: E402


def binaries(inputs):
    return sorted({cfg["binary"] for cfg in inputs.values()})


def build(args, inputs):
    release = coverage.build_drivers(inputs, root=ROOT, target_dir=Path(args.target or coverage.BUILD_DIR))
    bins = Path(args.bins)
    bins.mkdir(parents=True, exist_ok=True)
    for name in binaries(inputs):
        shutil.copy2(release / name, bins / name)


def run_files(name, cfg, binary, files, raw):
    """`files` dealt over one process a job; each has to get its own line `<file> TAB pass`."""
    env = dict(os.environ, LLVM_PROFILE_FILE=str(raw / f"{name}-%p-%m.profraw"))
    shares = min(int(coverage.job_budget()), len(files))

    def one(share):
        return subprocess.run([str(binary), *cfg["args"], *files[share::shares]], cwd=str(ROOT), env=env,
                              capture_output=True, text=True)

    with ThreadPoolExecutor(shares) as pool:
        done = list(pool.map(one, range(shares)))
    for p in done:
        if p.returncode != 0:
            sys.stderr.write((p.stderr or "")[-2000:])
            raise RuntimeError(f"input {name!r} failed (exit {p.returncode})")
    rows = [line.split("\t") for p in done for line in p.stdout.splitlines()]
    passed = {cols[0] for cols in rows if cols[1:2] == ["pass"]}
    bad = [f for f in files if f not in passed]
    if bad:
        raise RuntimeError(f"input {name!r}: {len(bad)} files did not pass, the first is {bad[0]}")
    print(f"coverage: leg ran {name}: {len(files)} files, {shares} processes")


def run(args, inputs, profdata_tool):
    if args.leg == "games":
        mine = {n: c for n, c in inputs.items() if not c["files"]}
        part = None
    else:
        i, k = (int(x) for x in args.leg.split("/"))
        if not 1 <= i <= k:
            raise RuntimeError(f"--leg {args.leg!r}: need 1 <= I <= K")
        mine = {n: c for n, c in inputs.items() if c["files"]}
        part = (i, k)
    bins, shares = Path(args.bins).resolve(), Path(args.shares)
    shares.mkdir(parents=True, exist_ok=True)
    raw = shares.resolve() / "raw"
    shutil.rmtree(raw, ignore_errors=True)
    raw.mkdir()
    leg = args.leg.split("/")[0]
    status = {}
    for name, cfg in mine.items():
        binary = bins / cfg["binary"]
        binary.chmod(0o755)  # an artifact download drops the bit
        if part:
            files = sorted(p.relative_to(ROOT).as_posix() for p in ROOT.glob(cfg["files"]))[part[0] - 1::part[1]]
            if not files:
                raise RuntimeError(f"input {name!r}: no file for leg {args.leg}")
            run_files(name, cfg, binary, files, raw)
            status[name] = "ok"
        else:
            status[name] = coverage.run_input(name, cfg, bins, raw, root=ROOT)[0]
        if status[name] == "ok":
            found = coverage._raw_profraws(raw, name)
            if not found:
                raise RuntimeError(f"no profraw files written for input {name!r}")
            coverage.merge_profdata(profdata_tool, found, shares / f"{name}.{leg}.profdata")
    shutil.rmtree(raw)
    (shares / f"leg-{leg}.json").write_text(json.dumps(status))


def legs_present(shares, k):
    """{input: status} of every leg; an error when one of 1..K or `games` is missing."""
    status = {}
    for leg in [str(i) for i in range(1, k + 1)] + ["games"]:
        path = Path(shares) / f"leg-{leg}.json"
        if not path.is_file():
            raise RuntimeError(f"leg {leg} is missing: nothing is joined")
        for name, got in json.loads(path.read_text()).items():
            status[name] = got
    return status


def join(args, inputs):
    status = legs_present(args.shares, args.legs)
    bins, shares = Path(args.bins).resolve(), Path(args.shares).resolve()

    def built(selected, root=ROOT, target_dir=None):
        for name in binaries(selected):
            (bins / name).chmod(0o755)
        return bins

    def ran(name, cfg, release_dir, raw_dir, root=ROOT):
        if status.get(name) == "ok":
            for path in sorted(shares.glob(f"{name}.*.profdata")):
                leg = path.name.split(".")[1]
                leg = "0" if leg == "games" else leg
                shutil.copyfile(path, raw_dir / f"{name}-{leg}.profraw")
        return (status[name], release_dir / cfg["binary"])

    coverage.build_drivers, coverage.run_input = built, ran
    return coverage.main(["measure", "--out", args.out])


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    for name, needs in (("build", ["bins"]), ("run", ["leg", "bins", "shares"]), ("join", ["bins", "shares", "out"])):
        p = sub.add_parser(name)
        for flag in needs:
            p.add_argument("--" + flag, required=True)
    sub.choices["build"].add_argument("--target")
    sub.choices["join"].add_argument("--legs", type=int, required=True)
    args = ap.parse_args(argv)
    inputs = coverage.load_inputs(coverage.DEFAULT_INPUTS)
    try:
        if args.cmd == "build":
            build(args, inputs)
        elif args.cmd == "run":
            tools = coverage.find_llvm_tools()
            if tools is None:
                raise RuntimeError(coverage.SKIP_LLVM_TOOLS_MSG)
            run(args, inputs, tools[0])
        else:
            return join(args, inputs)
    except (RuntimeError, OSError) as e:
        print(f"coverage: {e}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
