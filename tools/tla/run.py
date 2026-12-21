#!/usr/bin/env python3
"""Model-checks the control protocol's TLA+ spec (docs/hld/tla) with TLC.

    python3 tools/tla/run.py                 # the base, deep and ordering checks, then every seeded defect
    python3 tools/tla/run.py --mutations     # also: every guard removal of the mutation table
    python3 tools/tla/run.py --liveness      # also: the temporal properties (MC-live.cfg)
    python3 tools/tla/run.py --wide          # also: the wide bounds (MC-wide.cfg)
    python3 tools/tla/run.py --coverage      # also: the base check's count per action
    python3 tools/tla/run.py --only NAME     # only the runs whose name contains NAME
    python3 tools/tla/run.py --list          # the runs, and what each must break

It prints one table: config, states generated, distinct states, depth, wall
time, verdict and, for a seed or a mutation, what TLC reported broken and the
length of the counterexample. It exits 1 when a check (base, deep, ordering,
wide or liveness) fails, or when a seed or a mutation is NOT caught, and 2
when --only names no run.

A seed is a name in the spec's `Defects` constant: the run is MC.cfg with that
one name on. A mutation is a one-line edit of a copy of the spec (the table
below); the repository's files are never edited. Every run works in its own
folder under $GX_TLA_META (default ~/.cache/gaussian/tla-meta), so TLC's
`states/` never lands in the repository.

TLC is tla2tools.jar, looked for in $GX_TLA_TOOLS (default
~/.cache/gaussian/tla-tools) and fetched there when missing; its sha256 is
pinned below. Java 11 or newer must be on PATH. Workers: 4, or $GX_JOBS when
that is lower. Design: docs/hld/tla/README.md.
"""

import argparse
import hashlib
import os
import re
import shutil
import subprocess
import sys
import time
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SPEC = ROOT / "docs" / "hld" / "tla"
MODULES = ("Control.tla", "MC.tla")

JAR = "tla2tools.jar"
JAR_URL = "https://github.com/tlaplus/tlaplus/releases/download/v1.7.4/tla2tools.jar"
JAR_SHA256 = "936a262061c914694dfd669a543be24573c45d5aa0ff20a8b96b23d01e050e88"
# A jar already in the tools folder is used when it is one of these: the pinned
# release above, or the 1.8.0 build of 2026-12-16 the numbers in the README are from.
JAR_ACCEPTED = (
    JAR_SHA256,
    "b6cd3c359d6b9f5ee8af6699fb8e0e87606cbbff644954fbe79fd8f4b68da6f7",
)
# Trace validation (tools/tla/validate.py) reads its lines with the `Json`
# module. The tools ship it from 1.8.0 on; the CommunityModules jar that also
# has it does not load under 1.7.4 (it needs a class 1.7.4 lacks). The 1.8.0
# release asset is rebuilt in place (its tag moves), so it is never fetched:
# the build below must already be in the tools folder, under either name.
TRACE_JAR = "tla2tools-1.8.0.jar"
TRACE_JAR_SHA256 = JAR_ACCEPTED[1]

# Seeded defects: (name in `Defects`, what it re-introduces, the invariants one of
# which TLC must report). "point" is an engine point of the same name
# (gx_state::mutant); "#N" is a past issue whose protocol shape the seed has.
SEEDS = (
    ("stale-seat-leaves", "#424", ("LeaveOnce",)),
    ("leave-keeps-quiet", "shape", ("SbaBeforePrio",)),
    ("leave-keeps-loop-done", "#5908, #2990", ("TrigBeforePrio", "SbaBeforePrio")),
    ("round-needs-an-extra-pass", "point", ("PrioNotAllPassed",)),
    ("empty-stack-ends-before-last-pass", "point", ("RoundSound",)),
    ("pass-skips-seat", "point", ("PrioRight", "RoundSound", "CounterIsPassed")),
    ("cast-passes-priority", "point", ("PrioRight",)),
    ("resolve-passes-priority", "point", ("PrioRight",)),
    ("step-passes-priority", "point", ("PrioRight",)),
    ("passes-not-corrected", "shape", ("RoundSound", "PrioNotAllPassed", "CounterIsPassed")),
    ("pass-not-counted", "shape", ("CounterIsPassed",)),
    ("sba-check-needs-stack", "point", ("SbaBeforePrio",)),
    ("sba-pass-not-repeated", "point", ("SbaBeforePrio",)),
    ("triggers-wait-for-a-pass", "point", ("TrigBeforePrio",)),
    ("trigger-during-put-joins-order", "point", ("ApnapOrder",)),
    ("replace-decider-active", "point", ("ReplDecider",)),
    ("loaded-runs-lose-applied-sets", "point", ("ReplOnce",)),
    ("choice-stays-with-leaver", "point", ("AnswererLive",)),
    ("any-seat-answers", "shape", ("AnswerByAnswerer",)),
    ("concession-next-seat-leaves", "point", ("LeaverConcedes",)),
    ("concession-undoes-another-seats-action", "#433", ("BystanderMarkKept",)),
    ("leaver-keeps-objects", "point", ("LeaversCleared",)),
    ("game-goes-on", "point", ("GameEnds",)),
    ("two-left-ends-game", "point", ("OverRight",)),
    ("one-option-order", "shape", ("Options",)),
    ("one-candidate-replacement-asks", "shape", ("Options",)),
    ("empty-pick-list", "shape", ("Options",)),
)

# Mutations: (name, property, module, the line as it is, the line mutated, cfg,
# what TLC must report: invariant or property names, or "Deadlock").
MUTATIONS = (
    (
        "push-priority-any-holder",
        "P-PRIO",
        "Control.tla",
        '[] i = 9 -> <<"HolderIsActive", holder = ToActive>>',
        '[] i = 9 -> <<"HolderIsActive", TRUE>>',
        "MC.cfg",
        ("PrioRight",),
    ),
    (
        "step-ends-before-all-pass",
        "P-PRIO",
        "Control.tla",
        '[] i = 7 -> <<"AllPassed", Top.passes >= Round \\/ EndsEarly \\/ Ending>>',
        '[] i = 7 -> <<"AllPassed", TRUE>>',
        "MC.cfg",
        ("RoundSound",),
    ),
    (
        "loop-runs-after-all-passed",
        "P-PRIO",
        "Control.tla",
        'PrioRuns == Run /\\ Top.k = "Priority" /\\ Top.live = Live /\\ Top.passes < Round',
        'PrioRuns == Run /\\ Top.k = "Priority" /\\ Top.live = Live',
        "MC.cfg",
        ("PrioNotAllPassed",),
    ),
    (
        "ask-before-loop-is-done",
        "P-SBA",
        "Control.tla",
        'CASE Top.k = "Priority"     -> /\\ Top.ld                \\* CR 117.5 ran',
        'CASE Top.k = "Priority"     -> /\\ TRUE                  \\* CR 117.5 ran',
        "MC.cfg",
        ("SbaBeforePrio", "TrigBeforePrio"),
    ),
    (
        "hook-ignores-quiet-mark",
        "P-SBA",
        "Control.tla",
        '[] i = 2 -> <<"Word", w = [Word(Top) EXCEPT !.q = TRUE]>>',
        '[] i = 2 -> <<"Word", w = [Word(Top) EXCEPT !.q = TRUE, !.ld = TRUE]>>',
        "MC.cfg",
        ("SbaBeforePrio", "TrigBeforePrio"),
    ),
    (
        "special-action-keeps-loop-done",
        "P-SBA",
        "Control.tla",
        '[] i = 2 -> <<"Word", w = [Word(Top) EXCEPT !.passes = 0, !.ld = FALSE]>> \\* P-SBA',
        '[] i = 2 -> <<"Word", w = [Word(Top) EXCEPT !.passes = 0]>>               \\* P-SBA',
        "MC.cfg",
        ("SbaBeforePrio", "TrigBeforePrio"),
    ),
    (
        "loop-skips-the-check",
        "P-SBA",
        "MC.tla",
        "/\\ \\E w \\in Words : FrameSet_LoopDone(w)\n  /\\ SbaClear",
        "/\\ \\E w \\in Words : FrameSet_LoopDone(w)\n  /\\ TRUE",
        "MC.cfg",
        ("SbaBeforePrio",),
    ),
    (
        "hook-puts-before-the-check",
        "P-SBA",
        "MC.tla",
        "/\\ FramePush_TriggerOrder\n  /\\ SbaClear",
        "/\\ FramePush_TriggerOrder\n  /\\ TRUE",
        "MC.cfg",
        ("CheckBeforePut",),
    ),
    (
        "untap-gives-priority",
        "P-PRIO",
        "Control.tla",
        'GivesPriority(id) == id \\notin {"untap", "cleanup"}',
        'GivesPriority(id) == id # "cleanup"',
        "MC.cfg",
        ("PriorityStep",),
    ),
    (
        "any-seat-orders",
        "P-TRIG",
        "Control.tla",
        'seat = (IF kind = "TriggerOrder" THEN Placing ELSE Top.seat)',
        '(kind = "TriggerOrder" \\/ seat = Top.seat)',
        "MC-order.cfg",
        ("ApnapOrder",),
    ),
    (
        "loop-done-with-rows-pending",
        "P-TRIG",
        "Control.tla",
        '[] i = 2 -> <<"NothingPending",                                  \\* CR 603.3, P-TRIG\n                  \\/ NoRowsLeft',
        '[] i = 2 -> <<"NothingPending",                                  \\* CR 603.3, P-TRIG\n                  \\/ TRUE',
        "MC.cfg",
        ("TrigBeforePrio",),
    ),
    (
        "any-seat-puts-next",
        "P-TRIG",
        "Control.tla",
        's = (IF mid.k = "order" THEN mid.seat ELSE Placing)>>',
        "s \\in Placers>>",
        "MC.cfg",
        ("ApnapOrder",),
    ),
    (
        "entry-chosen-again",
        "P-REPL",
        "Control.tla",
        '<<"AppliedOnce", e \\notin Top.set>>',
        '<<"AppliedOnce", TRUE>>',
        "MC.cfg",
        ("ReplOnce",),
    ),
    (
        "any-seat-asked",
        "P-REPL",
        "Control.tla",
        '[] i = 9  -> <<"RightSeat", PoseSeat(seat, kind)>>',
        '[] i = 9  -> <<"RightSeat", TRUE>>',
        "MC.cfg",
        ("ReplDecider", "PrioRight", "DeciderLive"),
    ),
    (
        "left-seat-leaves-again",
        "P-LEAVE",
        "Control.tla",
        's \\in Live \\/ (Def("stale-seat-leaves") /\\ Top.k = "Sba")>>',
        "TRUE>>",
        "MC.cfg",
        ("LeaveOnce",),
    ),
    (
        "any-answerer",
        "P-LEAVE",
        "Control.tla",
        'ans = (IF seat \\in Live \\/ Def("choice-stays-with-leaver")',
        'ans \\in Seats \\/ ans = (IF seat \\in Live \\/ Def("choice-stays-with-leaver")',
        "MC.cfg",
        ("AnswererLive",),
    ),
    (
        "left-seat-asked",
        "P-LEAVE",
        "Control.tla",
        '[] i = 10 -> <<"SeatLive", seat \\in Live \\/ Top.k = "Replace">>',
        '[] i = 10 -> <<"SeatLive", TRUE>>',
        "MC.cfg",
        ("DeciderLive",),
    ),
    (
        "pass-removes-an-unstaged-seat",
        "P-LEAVE",
        "MC.tla",
        "/\\ InSba => s \\in staged                                    \\* ghost guard",
        "/\\ TRUE",
        "MC.cfg",
        ("LosersGathered",),
    ),
    (
        "last-loser-wins",
        "P-LEAVE",
        "MC.tla",
        "/\\ InSba => staged \\cap Live = {}   \\* ghost guard: they lose together (CR 104.4a)",
        "/\\ TRUE",
        "MC.cfg",
        ("LosersTogether",),
    ),
    (
        "departure-ends-early",
        "P-LEAVE",
        "Control.tla",
        '[] i = 3 -> <<"DepartureDone", ~TwoLive \\/ LeaversGone>>',
        '[] i = 3 -> <<"DepartureDone", TRUE>>',
        "MC.cfg",
        ("Deadlock",),
    ),
    (
        "handlers-run-while-tail-owed",
        "P-LEAVE",
        "Control.tla",
        '[] i = 5 -> <<"NoTailOwed", ~tailOwed \\/ Top.k = "Replace">>',
        '[] i = 5 -> <<"NoTailOwed", TRUE>>',
        "MC.cfg",
        ("TailFirst",),
    ),
    (
        "last-seat-is-asked",
        "P-LEAVE",
        "Control.tla",
        "TwoLive == NLive >= (IF Def(\"game-goes-on\") THEN 1 ELSE 2)",
        "TwoLive == NLive >= 1",
        "MC.cfg",
        ("GameEnds",),
    ),
    (
        "game-over-twice",
        "P-LEAVE",
        "Control.tla",
        'CASE i = 1 -> <<"NotOver", ~over>>                                 \\* once, P-LEAVE',
        'CASE i = 1 -> <<"NotOver", TRUE>>                                  \\* once, P-LEAVE',
        "MC.cfg",
        ("OverOnce",),
    ),
    (
        "any-winners",
        "P-LEAVE",
        "Control.tla",
        '[] i = 4 -> <<"Winners", w = Live>>',
        '[] i = 4 -> <<"Winners", TRUE>>',
        "MC.cfg",
        ("OverRight",),
    ),
    (
        "any-option-count",
        "P-OPT",
        "Control.tla",
        '[] i = 12 -> <<"Options", PoseCount(seat, kind, n)>>',
        '[] i = 12 -> <<"Options", TRUE>>',
        "MC.cfg",
        ("Options",),
    ),
    (
        "handler-runs-under-a-decision",
        "P-WF",
        "Control.tla",
        '[] i = 2 -> <<"NoDecisionPosed", ~Asked>>                        \\* P-WF\n    [] i = 3 -> <<"NotOver", ~over>>                                 \\* P-WF',
        '[] i = 2 -> <<"NoDecisionPosed", TRUE>>                          \\* P-WF\n    [] i = 3 -> <<"NotOver", ~over>>                                 \\* P-WF',
        "MC.cfg",
        ("WellFormed",),
    ),
    (
        "resolve-pops-with-object",
        "P-WF",
        "Control.tla",
        '[] i = 7 -> <<"ObjectLeftStack", Resolving = {}>>',
        '[] i = 7 -> <<"ObjectLeftStack", TRUE>>',
        "MC.cfg",
        ("WellFormed",),
    ),
    (
        "one-option-pick-refused",
        "P-OPT",
        "Control.tla",
        '[] i = 7 -> <<"Offered", decision.n >= 1>>                                \\* P-OPT\nChoiceMade_Pick(by) ==',
        '[] i = 7 -> <<"Offered", decision.n >= 2>>                                \\* P-OPT\nChoiceMade_Pick(by) ==',
        "MC.cfg",
        ("Answerable",),
    ),
    (
        "priority-frame-never-pops",
        "P-PROG",
        "Control.tla",
        '[] i = 8 -> <<"StackEmpty", stack = <<>> >>                      \\* CR 500.2, P-PRIO\nFramePop_Priority ==',
        '[] i = 8 -> <<"StackEmpty", FALSE>>                              \\* CR 500.2, P-PRIO\nFramePop_Priority ==',
        "MC.cfg",
        ("Deadlock",),
    ),
    (
        "no-step-gives-priority",
        "P-PROG",
        "Control.tla",
        'GivesPriority(id) == id \\notin {"untap", "cleanup"}',
        'GivesPriority(id) == id \\notin StepIds',
        "MC-live.cfg",
        ("Progress",),
    ),
)

STATES = re.compile(r"^(\d+) states generated, (\d+) distinct states found", re.M)
DEPTH = re.compile(r"^The depth of the complete state graph search is (\d+)", re.M)
BROKEN = (
    (re.compile(r"^Error: Invariant (\w+) is violated", re.M), None),
    (re.compile(r"^Error: Action property (\w+) is violated", re.M), None),
    (re.compile(r"^Error: Deadlock reached", re.M), "Deadlock"),
    (re.compile(r"^Error: Temporal property (\w+) was violated", re.M), None),
    (re.compile(r"^Error: Temporal properties were violated", re.M), "Temporal"),
)
STATE = re.compile(r"^State (\d+): ", re.M)
ACTION = re.compile(r"^<(\w+) line \d+, col \d+ to line \d+, col \d+ of module (\w+)(?: \([\d ]+\))?>: (\d+):(\d+)", re.M)
PROPERTIES = re.compile(r"^PROPERT(?:Y|IES)\b(.*?)(?=^[A-Z_]+\b|\Z)", re.M | re.S)


def parse(out):
    """What a TLC run printed: counts, depth, what broke, the counterexample's length."""
    states = STATES.findall(out)
    depth = DEPTH.findall(out)
    broken = None
    for pattern, name in BROKEN:
        m = pattern.search(out)
        if m:
            broken = name or m.group(1)
            break
    steps = [int(n) for n in STATE.findall(out)]
    return {
        "generated": int(states[-1][0]) if states else None,
        "distinct": int(states[-1][1]) if states else None,
        "depth": int(depth[-1]) if depth else None,
        "broken": broken,
        "trace": max(steps) if steps else None,
        "clean": "Model checking completed. No error has been found." in out,
    }


def coverage(out):
    """Per action of Next: (distinct, generated), from a `-coverage` run's last report."""
    table = {}
    for name, module, distinct, generated in ACTION.findall(out):
        if module == "MC":
            table[name] = (int(distinct), int(generated))
    return table


def temporal(cfg_text):
    """The names under PROPERTY/PROPERTIES of a config."""
    names = []
    for block in PROPERTIES.findall(cfg_text):
        names += [line.split("\\*")[0].strip() for line in block.splitlines()]
    return [n for n in names if n]


def verdict(kind, result, expected, properties=()):
    """(verdict, ok). kind: "check" must be clean; "seed"/"mutation" must break `expected`."""
    broken = result["broken"]
    if kind == "check":
        if result["clean"] and broken is None:
            return "pass", True
        return "FAIL", False
    if broken is None:
        return ("NOT CAUGHT" if result["clean"] else "ERROR"), False
    if broken == "Temporal":
        hit = any(p in expected for p in properties)
    else:
        hit = broken in expected
    if hit:
        return "caught", True
    return "caught, not as listed", False


def seeded(cfg_text, name):
    """The base config with one defect on."""
    line = "Defects = {}"
    if cfg_text.count(line) != 1:
        raise ValueError("the config must hold `%s` once" % line)
    return cfg_text.replace(line, 'Defects = {"%s"}' % name)


def mutated(text, old, new):
    """`text` with the one occurrence of `old` replaced."""
    if text.count(old) != 1:
        raise ValueError("a mutation's line must occur once, found %d: %s" % (text.count(old), old))
    return text.replace(old, new)


def plan(args):
    """The runs, in order: (name, kind, cfg file, defect, mutation, expected)."""
    runs = [("base", "check", "MC.cfg", None, None, ())]
    runs += [("deep", "check", "MC-b3.cfg", None, None, ()), ("order", "check", "MC-order.cfg", None, None, ())]
    if args.wide:
        runs.append(("wide", "check", "MC-wide.cfg", None, None, ()))
    if args.liveness:
        runs.append(("liveness", "check", "MC-live.cfg", None, None, ()))
    for name, _source, expected in SEEDS:
        runs.append(("seed " + name, "seed", "MC.cfg", name, None, expected))
    if args.mutations:
        for name, _prop, module, old, new, cfg, expected in MUTATIONS:
            runs.append(("mutation " + name, "mutation", cfg, None, (module, old, new), expected))
    if args.only:
        runs = [r for r in runs if any(o in r[0] for o in args.only)]
    return runs


def sha256(path):
    digest = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def tools_folder():
    return Path(os.environ.get("GX_TLA_TOOLS") or Path.home() / ".cache" / "gaussian" / "tla-tools")


def pinned(name, url, pin, accepted):
    """The path of a jar in the tools folder, fetched when missing; its sha256 is checked."""
    tools = tools_folder()
    path = tools / name
    if not path.exists():
        tools.mkdir(parents=True, exist_ok=True)
        part = tools / (name + ".part")
        print("fetching %s" % url, file=sys.stderr)
        with urllib.request.urlopen(url, timeout=120) as response, open(part, "wb") as f:
            shutil.copyfileobj(response, f)
        if sha256(part) != pin:
            part.unlink()
            sys.exit("run.py: %s does not have the pinned sha256 %s" % (url, pin))
        part.replace(path)
    if sha256(path) not in accepted:
        sys.exit("run.py: %s is not a pinned %s (sha256 %s)" % (path, name, sha256(path)))
    return path


def jar():
    """The path of tla2tools.jar."""
    return pinned(JAR, JAR_URL, JAR_SHA256, JAR_ACCEPTED)


def trace_jar():
    """The path of a tla2tools.jar that ships the `Json` module, or None.

    It is the 1.8.0 build pinned above, looked for in the tools folder under
    the model check's name and under its own. It is never fetched.
    """
    for name in (JAR, TRACE_JAR):
        path = tools_folder() / name
        if path.exists() and sha256(path) == TRACE_JAR_SHA256:
            return path
    return None


def trace_jar_missing():
    """The one line that says what trace validation needs and does not have."""
    return (
        "no TLA+ tools jar with the Json module in %s: put the 1.8.0 build of sha256 %s there as %s "
        "(it is not fetched: that release asset is rebuilt in place)" % (tools_folder(), TRACE_JAR_SHA256, TRACE_JAR)
    )


def workers():
    jobs = os.environ.get("GX_JOBS", "")
    return max(1, min(4, int(jobs))) if jobs.isdigit() else 4


def run_tlc(jar_path, meta, run, extra=()):
    """Runs one config in its own folder; returns (result, output, seconds)."""
    name, _kind, cfg, defect, mutation, _expected = run
    work = meta / re.sub(r"[^A-Za-z0-9]+", "-", name)
    shutil.rmtree(work, ignore_errors=True)
    work.mkdir(parents=True)
    for module in MODULES:
        text = (SPEC / module).read_text()
        if mutation and mutation[0] == module:
            text = mutated(text, mutation[1], mutation[2])
        (work / module).write_text(text)
    cfg_text = (SPEC / cfg).read_text()
    if defect:
        cfg_text = seeded(cfg_text, defect)
    (work / "MC.cfg").write_text(cfg_text)
    cmd = ["java", "-XX:+UseParallelGC", "-Xmx8g", "-cp", str(jar_path), "tlc2.TLC", "-workers", str(workers())]
    cmd += ["-metadir", str(work / "states"), "-config", "MC.cfg", *extra, "MC.tla"]
    if shutil.which("nice"):
        cmd = ["nice", "-n", "15", *cmd]
    start = time.monotonic()
    done = subprocess.run(cmd, cwd=work, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, check=False)
    seconds = time.monotonic() - start
    (work / "tlc.out").write_text(done.stdout)
    shutil.rmtree(work / "states", ignore_errors=True)
    result = parse(done.stdout)
    result["properties"] = temporal(cfg_text)
    return result, done.stdout, seconds


def row(name, result, seconds, word):
    def num(v):
        return "-" if v is None else str(v)

    return (
        name,
        num(result["generated"]),
        num(result["distinct"]),
        num(result["depth"]),
        "%.0fs" % seconds,
        word,
        result["broken"] or "-",
        num(result["trace"]),
    )


def render(rows):
    head = ("config", "generated", "distinct", "depth", "wall", "verdict", "broken", "trace")
    table = [head, *rows]
    widths = [max(len(r[i]) for r in table) for i in range(len(head))]
    lines = []
    for r in table:
        cells = [r[0].ljust(widths[0])] + [c.rjust(w) for c, w in zip(r[1:5], widths[1:5])]
        cells += [c.ljust(w) for c, w in zip(r[5:], widths[5:])]
        lines.append("  ".join(cells).rstrip())
    return "\n".join(lines)


def render_coverage(table):
    lines = ["action".ljust(22) + "distinct".rjust(10) + "generated".rjust(11)]
    for name in sorted(table):
        distinct, generated = table[name]
        lines.append(name.ljust(22) + str(distinct).rjust(10) + str(generated).rjust(11))
    never = sorted(n for n, (_d, g) in table.items() if g == 0)
    lines.append("actions that never fired: %s" % (", ".join(never) or "none"))
    return "\n".join(lines)


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--mutations", action="store_true", help="also run the mutation table")
    ap.add_argument("--liveness", action="store_true", help="also check the temporal properties")
    ap.add_argument("--wide", action="store_true", help="also run the wide bounds")
    ap.add_argument("--coverage", action="store_true", help="also print the base check's count per action")
    ap.add_argument("--only", action="append", help="only runs whose name contains this")
    ap.add_argument("--list", action="store_true", help="print the runs and stop")
    args = ap.parse_args(argv)
    runs = plan(args)
    if not runs:
        print("run.py: no run has a name with %s in it" % " or ".join(args.only or ()), file=sys.stderr)
        return 2
    if args.list:
        for name, kind, cfg, _defect, _mutation, expected in runs:
            print("%-48s %-9s %-12s %s" % (name, kind, cfg, " or ".join(expected) or "no error"))
        return 0
    if not shutil.which("java"):
        sys.exit("run.py: java is not on PATH")
    jar_path = jar()
    meta = Path(os.environ.get("GX_TLA_META") or Path.home() / ".cache" / "gaussian" / "tla-meta")
    rows, failed, cover = [], [], None
    for run in runs:
        name, kind, _cfg, _defect, _mutation, expected = run
        extra = ("-coverage", "1") if args.coverage and name == "base" else ()
        result, out, seconds = run_tlc(jar_path, meta, run, extra)
        word, ok = verdict(kind, result, expected, result["properties"])
        if not ok:
            failed.append(name)
        if extra:
            cover = coverage(out)
        rows.append(row(name, result, seconds, word))
        print("%s: %s" % (name, word), file=sys.stderr)
    print(render(rows))
    if cover is not None:
        print()
        print(render_coverage(cover))
    if failed:
        print("tla: FAIL %s (TLC's output: %s/<run>/tlc.out)" % (", ".join(failed), meta))
        return 1
    print("tla: PASS %d runs" % len(rows))
    return 0


if __name__ == "__main__":
    sys.exit(main())
