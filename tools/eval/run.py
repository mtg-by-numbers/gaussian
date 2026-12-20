#!/usr/bin/env python3
"""Play the current stage (tools/eval/stage.toml) and write its panel run document.

  python3 tools/eval/run.py --bin DIR --commit SHA --out RUN.json [--deadline SECONDS] [--stage STAGE.toml]

DIR holds the release `pair` and `leaf_screen` binaries. The three processes (the screen, the arm against
three hbot seats, the arm against three champion seats) run side by side at nice 19; a process still
running at the deadline is stopped and its part of the document is left empty, so the job ends with a
message and never at the runner's kill. Rows and logs stay under target/eval/ on the runner.

The deck lists are stage.toml's `lists` directory and, with `decks`, the four stems of it to play (passed as
`--decks`). The document is written either way; the exit is 1 when the panel is empty (no pair result and no
screened position), so a stage that cannot play fails its job instead of uploading nothing. A stage whose arm
and champion are one arm under two names (`same_arm`) is refused with exit 2 before anything plays.
"""
import os, subprocess, sys, time, tomllib

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import panel  # noqa: E402


# The arm-name words a tree arm accepts as its defaults (crates/gx-run/src/pair/search_arm.rs, D26:
# "`-settle` and `-hbot` stay accepted as the defaults"): `search-tree-100-settle` is `search-tree-100`.
DEFAULT_WORDS = ("settle", "hbot")


def canonical(arm):
    """`arm` less the words after its first that name a default, so two spellings of one arm compare equal."""
    head, *rest = arm.split("-")
    return "-".join([head] + [w for w in rest if w not in DEFAULT_WORDS])


def same_arm(a, b):
    """Whether arm names `a` and `b` are the same arm: a pair of them measures nothing."""
    return canonical(a) == canonical(b)


def arg(argv, name, default=None):
    return argv[argv.index(name) + 1] if name in argv else default


def main(argv):
    st = tomllib.load(open(arg(argv, "--stage", os.path.join(HERE, "stage.toml")), "rb"))
    if same_arm(st["arm"], st["champion"]):
        print(f"eval: refused: the stage's arm {st['arm']!r} and champion {st['champion']!r} are one arm")
        return 2
    bindir, commit, out = arg(argv, "--bin"), arg(argv, "--commit"), arg(argv, "--out")
    deadline = time.monotonic() + float(arg(argv, "--deadline", "420"))
    work = os.path.join("target", "eval")
    os.makedirs(work, exist_ok=True)
    common = ["--commit", commit, "--cap", str(st["cap"]), "--lists", st["lists"],
              "--standins", "true" if st.get("standins") else "false"]
    if st.get("decks"):
        common += ["--decks", ",".join(st["decks"])]
    a, b = st["pair_seeds"]
    sa, sb = st["screen_seeds"]
    jobs = {
        "screen": [os.path.join(bindir, "leaf_screen"), "--seeds", f"{sa}..{sb}", "--arms", st["screen_arm"],
                   "--policy", "hbot", "--every", str(st["every"]), "--sib-every", str(st["sib_every"]),
                   "--sib-max", str(st["sib_max"]), "--playouts", str(st["playouts"]),
                   "--playout-cap", str(st.get("playout_cap", 6000))] + common
                  + ["--out", os.path.join(work, "screen.jsonl")],
        "hbot": [os.path.join(bindir, "pair"), "--candidate", st["arm"], "--field", "hbot", "--seeds", f"{a}..{b}"]
                + common + ["--out", os.path.join(work, "hbot.json")],
        "champion": [os.path.join(bindir, "pair"), "--candidate", st["arm"], "--field", st["champion"],
                     "--seeds", f"{a}..{b}"] + common + ["--out", os.path.join(work, "champion.json")],
    }
    procs = {}
    for name, cmd in jobs.items():
        log = open(os.path.join(work, name + ".log"), "w")
        procs[name] = subprocess.Popen(["nice", "-n", "19"] + cmd, stdout=log, stderr=subprocess.STDOUT)
    for name, p in procs.items():
        try:
            p.wait(timeout=max(1.0, deadline - time.monotonic()))
        except subprocess.TimeoutExpired:
            p.kill()
            p.wait()
            print(f"eval: {name} stopped at the deadline; its part of the panel is empty")
    done = {n: p.returncode == 0 for n, p in procs.items()}
    path = lambda n, ext: os.path.join(work, n + ext) if done[n] else None  # noqa: E731
    doc = panel.make_doc(st["stage"], st["arm"], st["champion"], commit,
                         [p for p in [path("screen", ".jsonl")] if p], path("hbot", ".json"),
                         path("champion", ".json"), os.path.join(work, "hbot.log") if done["hbot"] else None)
    import json
    json.dump(doc, open(out, "w", encoding="utf-8"), indent=1)
    print(f"eval: {st['stage']} at {commit}: " + ", ".join(f"{n} {'ok' if ok else 'missing'}" for n, ok in done.items()))
    if empty(doc):
        print(f"eval: the panel is empty; read the logs under {work}/")
        return 1
    return 0


def empty(doc):
    """No part of the panel holds a measure: no pair result and no screened position."""
    return doc["pair_hbot"] is None and doc["pair_champion"] is None and not doc["screen"]["positions"]


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
