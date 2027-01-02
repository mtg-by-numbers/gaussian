#!/usr/bin/env python3
"""Projects a recorded run of the engine onto the lines `Trace.tla` reads.

    python3 tools/tla/project.py TRACE.ndjson[.gz]...        # the lines, on stdout
    python3 tools/tla/project.py --stats TRACE...            # only the counts

A raw trace (one row of the `Full` journal per line, in the recorder's decoded
line shape: `e` rows, `call`/`ret` brackets, `rb` rollbacks, `dec` snapshots)
becomes one line per action instance of docs/hld/tla/Control.tla: the action
family and the parameters the README's "Where each parameter comes from" table
lists, plus the raw row index and the source line for diagnostics.

The projector selects; it never judges. It tracks only what selection needs:
the frame stack with kinds and the bytes of each frame's body (for the
Priority frame's word and the TriggerOrder frame's bound), stack object to
stack position, and the controller of each pending trigger row. Whether a row
is allowed is the spec's job. A row becomes an `Unknown` line, which the spec
refuses, when the decoder could not name it, when its kind is not in
docs/hld/spec/events.toml, or when its kind is of the control stream (the
groups `control`, `choice` and `stack`) and has neither a handler nor a
reason in `DROPPED` here; so does a line of a type the recorder does not
write. A rules event of any other group with no handler is an `Effect`.
A run with no header line or no end line is counted as broken.

Rows that carry no protocol state are dropped by the one table `DROPPED`
below, each with its reason, and counted. Every other rules event is an
`Effect`; neighbouring ones are one line with a count.

Rollbacks (docs/hld/03-events-journal.md "Undo marks", "Savepoints"): every
appended row is projected in the order it was written, also a row that a
rollback later cut. Before the first row a rollback cuts there is a `Save`
line, and at the rollback an `Undo` line (the journal is cut back to the
savepoint: the state before that row returns) or, when the row cut first is
the `MarkOpen` of the action's own undo mark, a `Rollback` line (CR 734.1).
The one exception is counted apart: a `PushSpell` written and cut at once
with nothing else (the option listing asks "could this be cast"), `probe`.

Harness calls (`inject`, `op`, a scenario's setup before `play`, and any row
written while no Game frame is at the bottom) are not moves of the game: their
lines carry `h` 1 and the trace spec adopts them. After such a call the
position's priority holder and departed seats are taken from the next decision
line, and objects the setup placed on the stack are adopted there. The
scenario harness's `settle` call runs the engine's own handlers: its lines
carry `h` 2 and are checked in full.
"""

import argparse
import copy
import gzip
import json
import sys
import tomllib
from pathlib import Path

VERSION = 1

# Kinds that are not protocol state: (reason). One place; printed with counts.
DROPPED = {
    "SbaChecked": "the state-based check read the drew-from-empty flags: a bookkeeping row of the pass",
    "SaveLine": "a savepoint's frame line moved: journal bookkeeping under an open undo mark",
    "StackWord": "a stack object's targets and choice pools: card values",
    "EmptyBatch": "a batch that wrote nothing",
}
DROPPED_FRAMESET = "a FrameSet on a frame other than Priority and TriggerOrder: that frame's own stage and registers"
DROPPED_TRIGGER_STAGE = "a FrameSet of the TriggerOrder frame's stage or held bit: not the round's bound"
DROPPED_NESTED_MARK = "an undo mark opened under the action's own (a payment inside a cast): a level of an opaque frame"
DROPPED_PROBE = "a PushSpell written and cut at once (the option listing's castability probe)"
DROPPED_ZERO_RB = "a rollback that cut no row"

CLASSES = {
    0: "pass",
    1: "keep",
    2: "mulligan",
    16: "special",
    32: "mana",
    48: "cast",
    64: "activate",
    80: "choose",
    96: "order",
    112: "attack",
    128: "block",
    240: "done",
    255: "withdrawn",
}
CAUSES = {6: "counter", 7: "resolve", 13: "cease"}
DECLARES = {"DeclareAttackers": 1, "DeclareBlockers": 2, "CombatDamage": 3}
ONE_SHOT = 128  # the pending record's flag of an "until" return (emit::pflag)
CMDR_RETURN = 9  # the designation a commander's offered return holds (event.rs)
END_KINDS = (5, 6)  # SkipNext operands: the turn, the combat phase is being ended (control::turn_end)
HARNESS_CALLS = ("inject", "op")
EVENTS = Path(__file__).resolve().parents[2] / "docs" / "hld" / "spec" / "events.toml"
CONTROL_GROUPS = ("control", "choice", "stack")  # every kind of these has a handler or a reason in DROPPED
BROKEN_NO_HEADER = "no header line"
BROKEN_NO_END = "no end line (the run was cut)"
_KINDS = {}


def kinds():
    """Kind name to group, from the event table (read once)."""
    if not _KINDS:
        with open(EVENTS, "rb") as fh:
            for kind in tomllib.load(fh)["kind"]:
                _KINDS[kind["name"]] = kind.get("group", "")
    return _KINDS
FIELDS = ("a", "k", "s", "t", "n", "p", "l", "d", "q", "r", "g", "c", "h")
NO_SEAT = 15
QUIET = 0x80
LOOP_DONE = 1
BOUND_SET = 1 << 16


def line(a, r=0, g=0, **kw):
    """One projected line: every field present, so the spec reads any of them.

    The push of a Replace frame has one field more, `x`: the entries already
    applied to its event (each an entry's number plus one).
    """
    out = {"a": a, "k": "", "s": NO_SEAT, "t": 0, "n": 0, "p": 0, "l": 0, "d": 0, "q": 0, "r": r, "g": g, "c": 1, "h": 0}
    out.update(kw)
    return out


def seats_of(mask):
    return [s for s in range(16) if mask & (1 << s)]


def bits(data):
    """The numbers of the bits set in `data`, low bit of the first byte first."""
    return [8 * i + j for i, byte in enumerate(data) for j in range(8) if byte >> j & 1]


class Frame:
    """One frame the projector tracks: kind, offset, and its bytes."""

    __slots__ = ("k", "at", "size", "bytes", "mana", "line", "seat", "cand")

    def __init__(self, k, at, size, st):
        self.k = k
        self.at = at
        self.size = size
        self.bytes = bytearray(max(size, 16))
        for i, w in enumerate(st or ()):
            at8 = 8 + 2 * i
            if at8 + 1 < len(self.bytes):
                self.bytes[at8] = w & 0xFF
                self.bytes[at8 + 1] = (w >> 8) & 0xFF
        self.mana = False
        self.line = None  # the Push line, while no other line follows it
        self.seat = NO_SEAT  # the seat register as the lines have told it
        self.cand = ()  # a Replace frame's candidates (entry numbers)

    def write(self, off, width, value):
        for i in range(width):
            if 0 <= off + i < len(self.bytes):
                self.bytes[off + i] = (value >> (8 * i)) & 0xFF

    def word(self):
        """The Priority frame's word: pass counter, live seats, loop-done flag, quiet mark."""
        flags = self.bytes[10]
        return {"p": self.bytes[8], "l": self.bytes[9], "d": flags & LOOP_DONE, "q": 1 if flags & QUIET else 0}

    def bound(self):
        return int.from_bytes(self.bytes[8:12], "little")


class State:
    """What selection needs, and nothing the spec decides."""

    def __init__(self):
        self.frames = []
        self.stack = []  # slots, bottom first
        self.pend = {}  # pending row -> controller
        self.marks = 0  # undo marks open
        self.put_seat = NO_SEAT  # the controller of the last ability pushed
        self.left = set()  # seats that left

    def top(self):
        return self.frames[-1] if self.frames else None

    def frame_at(self, at):
        for depth, f in enumerate(reversed(self.frames)):
            if f.at == at:
                return depth, f
        return None, None


def read_lines(path):
    opener = gzip.open if str(path).endswith(".gz") else open
    with opener(path, "rt") as fh:
        return [json.loads(x) for x in fh if x.strip()]


def rollback_plan(raw):
    """Which source lines a rollback cuts first, and which rollbacks are probes.

    Returns (saves, kinds): saves[line of a row] = how many rollbacks cut back to
    just before it; kinds[line of an rb] = "probe", "none" or "undo", and for
    "undo" the line of the row it cuts first.
    """
    rows = []  # (source line, kind) of the rows alive
    saves, kinds, probe_rows = {}, {}, set()
    for g, d in enumerate(raw):
        t = d["t"]
        if t == "e":
            rows.append((g, d["k"]))
        elif t == "rb":
            to = d["to"]
            cut = rows[to:]
            del rows[to:]
            if not cut:
                kinds[g] = ("none", None)
            elif len(cut) == 1 and cut[0][1] == "PushSpell":
                kinds[g] = ("probe", cut[0][0])
                probe_rows.add(cut[0][0])
            else:
                kinds[g] = ("undo", cut[0][0])
                saves[cut[0][0]] = saves.get(cut[0][0], 0) + 1
    return saves, kinds, probe_rows


class Projector:
    """Projects one run. `out` gets the lines; `stats` the counts."""

    def __init__(self, raw, run_id):
        self.raw = raw
        self.run_id = run_id
        self.out = []
        self.stats = {"rows": 0, "full": 0, "adopted": 0, "dropped": {}, "unknown": 0, "diag": {}, "broken": {}}
        self.st = State()
        self.saved = []  # (State copy, the row was the action's MarkOpen)
        self.harness = False
        self.header = raw[0] if raw and raw[0].get("t") == "trace" else {}
        # The byte of a frame that names the seat it asks. A Replace frame's
        # decider follows its two entry sets, sized by the layout's slots
        # (160 a seat in a layout of two, four or eight seats;
        # control::size::replace_set).
        seats = self.header.get("seats", 4)
        layout = 2 if seats <= 2 else 4 if seats <= 4 else 8
        sets = (160 * layout // 32 + 3) // 4 * 4
        self.seat_at = {"Choose": 9, "Replace": 8 + 2 * sets}
        self.entry_bytes = sets
        self.played = self.header.get("harness") == "soak"
        self.call = None
        self.effect = None  # the open Effect line
        self.unseen = True  # the harness wrote rows since the last decision line
        self.holder_known = False  # a row or a snapshot gave the priority holder

    # -- emission ---------------------------------------------------------
    def emit(self, a, row_=None, src_=0, rows=1, **kw):
        self.effect = None
        h = self.mode()
        ln = line(a, r=(row_ or {}).get("i", 0), g=src_, h=h, c=rows, **kw)
        self.out.append(ln)
        self.count(rows, h)
        return ln

    def count(self, rows, h):
        self.stats["adopted" if h == 1 else "full"] += rows

    def drop(self, reason, rows=1):
        self.stats["dropped"][reason] = self.stats["dropped"].get(reason, 0) + rows

    def diag(self, what):
        self.stats["diag"][what] = self.stats["diag"].get(what, 0) + 1

    def adopting(self):
        """A harness call, a scenario's setup, or a position with no Game frame under it."""
        frames = self.st.frames
        return self.harness or not self.played or not frames or frames[0].k != "Game"

    def mode(self):
        """A line's h: 1 adopted, 2 the scenario harness's settle call (checked in full), 0 the engine's own."""
        if self.adopting():
            return 1
        return 2 if self.call == "settle" else 0

    def emit_effect(self, d, g):
        h = self.mode()
        if self.effect is not None and self.effect["h"] == h:
            self.effect["c"] += 1
            self.count(1, h)
            return
        self.effect = self.emit("Effect", d, g)

    # -- the run ------------------------------------------------------------
    def run(self):
        saves, kinds, probe_rows = rollback_plan(self.raw)
        head = self.header
        if not head:
            self.stats["broken"][BROKEN_NO_HEADER] = 1
        self.out.append(line("Begin", k=head.get("harness", ""), n=head.get("seats", 0), s=self.run_id))
        for g, d in enumerate(self.raw):
            t = d["t"]
            if t == "e":
                self.stats["rows"] += 1
                if g in probe_rows:
                    self.drop(DROPPED_PROBE)
                    continue
                for _ in range(saves.get(g, 0)):
                    self.saved.append((copy.deepcopy(self.st), d["k"] == "MarkOpen" and self.st.marks == 0))
                    self.effect = None
                    self.out.append(line("Save", r=d["i"], g=g, c=0))
                self.row(d, g)
            elif t == "rb":
                self.rollback(d, g, kinds[g])
            elif t == "call":
                self.begin_call(d, g)
            elif t == "ret":
                self.end_call(d, g)
            elif t == "note":
                if d.get("o") == "play":
                    self.played = True
                    self.effect = None
            elif t == "dec":
                self.effect = None
                self.check(d, g)
            elif t == "end":
                self.effect = None
                self.out.append(line("End", k=d.get("why", ""), n=d.get("rows", 0), g=g, c=0))
            elif t != "trace" or g != 0:
                self.stats["unknown"] += 1
                self.emit("Unknown", d, g, k="line " + str(t))
        if not self.out or self.out[-1]["a"] != "End":
            self.stats["broken"][BROKEN_NO_END] = 1
            self.out.append(line("End", k="cut", c=0))
        self.out[0]["t"] = len(self.out)
        return self.out, self.stats

    def begin_call(self, d, g):
        self.effect = None
        self.call = d.get("o")
        self.harness = self.call in HARNESS_CALLS
        self.unseen = self.unseen or self.adopting()
        if self.call == "settle" and not self.adopting():
            self.out.append(line("Settle", g=g, c=0, h=2))
        if self.call == "leave":
            # A concession the engine puts off writes nothing: `ret blocked`.
            after = self.raw[g + 1] if g + 1 < len(self.raw) else {}
            blocked = after.get("t") == "ret" and after.get("o") == "blocked"
            for s in seats_of(d.get("mask", 0)):
                a = "Blocked" if blocked else "Concede"
                self.out.append(line(a, s=s, g=g, c=0, h=1 if self.adopting() else 0))

    def sync(self, g):
        """After a harness call: what the next decision line says of the position.

        The harness sets the priority holder and removes seats with no row;
        each is taken from the snapshot only when no row up to it could
        have changed it.
        """
        seen = set()
        for d in self.raw[g + 1 :]:
            if d["t"] == "e":
                seen.add(d["k"])
            elif d["t"] == "dec":
                break
        else:
            return
        if "SeatLeaves" not in seen:
            for s in seats_of(d.get("left", 0)):
                if s not in self.st.left:
                    self.st.left.add(s)
                    self.out.append(line("SeatLeaves", s=s, k="lose", g=g, c=0, h=1))
        if not self.st.frames:
            return
        if not seen & {"PriorityTo", "TurnBegin"}:
            self.out.append(line("Prio", s=d.get("pri", NO_SEAT), g=g, c=0, h=1))
        elif not self.holder_known:
            # A row moves the holder before the snapshot: the position's
            # holder is taken to be its turn's active seat.
            turn = next((f for f in self.st.frames if f.k == "Turn"), None)
            if turn is not None:
                self.out.append(line("Prio", s=turn.bytes[12], g=g, c=0, h=1))
        self.holder_known = True

    def end_call(self, d, g):
        self.effect = None
        if self.harness:
            self.sync(g)
        if not self.adopting():
            self.out.append(line("Ret", k=d.get("o", ""), s=self.call_code(), g=g, c=0))
        self.harness = False
        self.call = None

    def call_code(self):
        return {"step": 1, "apply": 2, "leave": 3, "start": 4, "settle": 5}.get(self.call, 0)

    def rollback(self, d, g, kind):
        self.effect = None
        what, _target = kind
        if what == "none":
            self.drop(DROPPED_ZERO_RB, 0)
            return
        if what == "probe":
            return
        state, action_mark = self.saved.pop()
        self.st = state
        h = 1 if self.adopting() else 0
        self.out.append(line("Rollback" if action_mark else "Undo", r=d["to"], g=g, n=d.get("drop", 0), c=0, h=h))

    def check(self, d, g):
        """The recorder's own view of the store at a decision, against what is tracked."""
        # Objects a scenario's setup put on the stack with no stack row: adopted here.
        while len(self.st.stack) < d.get("stack", 0) and self.unseen:
            self.st.stack.append(None)
            self.out.append(line("PushSpell", g=g, c=0, h=1))
        self.unseen = False
        fs = d.get("fs") or []
        mine = [(f.k, f.at) for f in self.st.frames]
        theirs = [(f[0], f[2]) for f in fs]
        if mine != theirs:
            self.diag("frames differ from the decision line")
        if len(self.st.stack) != d.get("stack", 0):
            self.diag("stack size differs from the decision line")
        trig = d.get("trig") or []
        counts = [0] * len(trig)
        for ctl, _oneshot in self.st.pend.values():
            if ctl < len(counts):
                counts[ctl] += 1
        if counts != trig:
            self.diag("pending rows differ from the decision line")

    # -- one row ----------------------------------------------------------------
    def row(self, d, g):
        k = d["k"]
        handler = getattr(self, "on_" + k, None)
        if handler is not None:
            handler(d, g)
        elif k in DROPPED:
            self.drop(DROPPED[k])
        elif "kn" in d or kinds().get(k, "control") in CONTROL_GROUPS:
            self.stats["unknown"] += 1
            self.emit("Unknown", d, g, k=str(d.get("kn", k)))
        elif self.bookkeeping(d):
            self.emit("Effect", d, g, k="note")
        else:
            self.emit_effect(d, g)

    def bookkeeping(self, d):
        """A bookkeeping row of an Sba batch (09 "Pass"): it performs nothing."""
        top = self.st.top()
        if top is None or top.k != "Sba":
            return False
        k = d["k"]
        return k == "DeathtouchSeen" or (k == "Undesignate" and d.get("c", 0) & 0xFF == CMDR_RETURN)

    def on_FramePush(self, d, g):
        fk, st = d["fk"], d.get("st") or []
        f = Frame(fk, d["at"], d["size"], st)
        first = not self.st.frames
        self.st.frames.append(f)
        b = f.bytes
        if fk == "Game":
            self.emit("Start" if first else "Push", d, g, k="Game", s=b[8], n=d.get("pc", 0))
        elif fk == "Turn":
            self.emit("Push", d, g, k="Turn", s=b[12])
        elif fk == "Step":
            self.emit("Push", d, g, k="Step", n=b[8])
        elif fk == "Priority":
            self.emit("Push", d, g, k="Priority", **f.word())
        elif fk in ("Cast", "Activate"):
            f.mana = fk == "Activate" and bool(b[15] & 1)
            self.emit("Push", d, g, k="Mana" if f.mana else fk, s=b[16])
        elif fk == "Resolve":
            self.emit("Push", d, g, k="Resolve", s=b[14])
        elif fk == "Replace":
            # 07 "Data": the entries applied to the cursor row, its candidates,
            # the decider, then the batch id and the cursor. The event a frame
            # is for is its batch and cursor.
            at = self.seat_at[fk]
            sets = self.entry_bytes
            f.seat = b[at]
            f.cand = bits(b[8 + sets : at])
            batch = b[at + 8] | b[at + 9] << 8
            cursor = b[at + 12] | b[at + 13] << 8
            event = 1 + ((batch & 0x3FFF) << 16 | cursor)
            f.line = self.emit("Push", d, g, k=fk, s=f.seat, n=event, x=[e + 1 for e in bits(b[8 : 8 + sets])])
        elif fk in self.seat_at:
            f.seat = b[self.seat_at[fk]]
            f.line = self.emit("Push", d, g, k=fk, s=f.seat)
        elif fk in DECLARES:
            self.emit("Push", d, g, k="Declare", n=DECLARES[fk])
        else:
            self.emit("Push", d, g, k=fk)

    def on_FramePop(self, d, g):
        f = self.st.frames.pop() if self.st.frames else None
        fk = d["fk"]
        if f is None or f.k != fk:
            self.diag("a pop of a frame that is not the tracked top")
        k = "Declare" if fk in DECLARES else fk
        if f is not None and f.mana:
            k = "Mana"
        self.emit("Pop", d, g, k=k, n=DECLARES.get(fk, 0))
        top = self.st.top()
        at = self.seat_at.get(top.k) if top is not None else None
        if at is not None and top.bytes[at] != top.seat:
            top.seat = top.bytes[at]
            self.emit("SetS", d, g, rows=0, k=top.k, s=top.seat)

    def on_FrameSet(self, d, g):
        if "abs" in d:
            self.drop(DROPPED_FRAMESET)
            return
        depth, f = self.st.frame_at(d["at"])
        if f is None:
            self.diag("a FrameSet on a frame that is not tracked")
            self.drop(DROPPED_FRAMESET)
            return
        before = f.bound() if f.k == "TriggerOrder" else 0
        at = self.seat_at.get(f.k)
        f.write(d["off"], d["w"], d["v"])
        if at is not None and d["off"] <= at < d["off"] + d["w"]:
            # The frame's seat register: part of the push while nothing else
            # was written since, else the frame turns to its next seat (told
            # once the frame is on top again).
            if depth == 0 and f.line is not None and self.out and self.out[-1] is f.line:
                f.seat = f.line["s"] = f.bytes[at]
                f.line["c"] += 1
                self.count(1, f.line["h"])
            elif depth == 0 and f.bytes[at] != f.seat:
                f.seat = f.bytes[at]
                self.emit("SetS", d, g, k=f.k, s=f.seat)
            else:
                self.count(1, self.mode())
            return
        if f.k == "Priority" and d["off"] + d["w"] > 8 and d["off"] < 12:
            self.emit("SetP", d, g, t=depth, **f.word())
        elif f.k == "TriggerOrder" and d["off"] + d["w"] > 8 and d["off"] < 12:
            after = f.bound()
            if after & BOUND_SET and not before & BOUND_SET:
                self.emit("SetT", d, g, k="bound", t=depth)
            elif before & BOUND_SET and not after & BOUND_SET:
                self.emit("SetT", d, g, k="round", t=depth)
            else:
                self.drop(DROPPED_TRIGGER_STAGE)
        else:
            self.drop(DROPPED_FRAMESET)

    def on_SetDecision(self, d, g):
        dk = d["dk"]
        self.emit("Ask", d, g, k="Declare" if dk in DECLARES else dk, s=d["seat"], t=d["ans"], n=d["n"])

    def on_ChoiceMade(self, d, g):
        cls = CLASSES.get(d["cls"], "class%d" % d["cls"])
        entry = d["op"] & 0xFFFF
        top = self.st.top()
        if top is not None and top.k == "Replace":
            # The entry chosen, plus one; 0 when the answer names none of the
            # frame's candidates (an optional replacement is declined).
            entry = entry + 1 if entry in top.cand else 0
        self.emit("Ans", d, g, k=cls, n=entry)

    def on_PriorityTo(self, d, g):
        self.holder_known = True
        self.emit("Prio", d, g, s=d.get("s", NO_SEAT))

    def on_TurnBegin(self, d, g):
        self.holder_known = True
        self.emit("TurnBegin", d, g, s=d.get("s", NO_SEAT), n=d.get("f", 0))

    def on_StepBegin(self, d, g):
        self.emit("StepBegin", d, g, n=d.get("step", 0))

    def on_StepEnd(self, d, g):
        self.emit("StepEnd", d, g, n=d.get("step", 0))

    def on_PushSpell(self, d, g):
        self.st.stack.append(d.get("a", 0) & 0xFFFF)
        self.emit("PushSpell", d, g, s=d.get("s", NO_SEAT))

    def on_PushAbility(self, d, g):
        self.st.stack.append(d.get("a", 0) & 0xFFFF)
        self.st.put_seat = d.get("s", NO_SEAT)
        activated = d.get("f", 0) == 1
        self.emit("PushAbility", d, g, k="activated" if activated else "triggered", s=d.get("s", NO_SEAT))

    def on_CopyStack(self, d, g):
        self.st.stack.append(d.get("a", 0) & 0xFFFF)
        self.emit("PushCopy", d, g, s=d.get("s", NO_SEAT))

    def leave_stack(self, d, g, slot):
        j = self.st.stack.index(slot)
        del self.st.stack[j]
        ca = d.get("ca", 0)
        self.emit("LeaveStack", d, g, k=CAUSES.get(ca, "move"), n=j + 1, t=ca)

    def on_SkipNext(self, d, g):
        if d.get("c", 0) & 0xFF in END_KINDS:
            self.emit("Ending", d, g, n=0 if d.get("f", 0) & 1 else 1)
        else:
            self.emit_effect(d, g)

    def on_PopStack(self, d, g):
        slot = d.get("a", 0) & 0xFFFF
        if slot not in self.st.stack and None in self.st.stack:
            # An object the setup put there: the topmost one nothing named.
            j = len(self.st.stack) - 1 - self.st.stack[::-1].index(None)
            self.st.stack[j] = slot
        if slot in self.st.stack:
            self.leave_stack(d, g, slot)
        else:
            self.diag("a PopStack of an object that is not tracked on the stack")
            self.emit("LeaveStack", d, g, k=CAUSES.get(d.get("ca", 0), "move"), n=0)

    def on_ZoneMove(self, d, g):
        slot = d.get("a", 0) & 0xFFFF
        top = self.st.top()
        if d.get("ca", 0) == 7 and top is not None and top.k == "Resolve" and slot not in self.st.stack:
            if None in self.st.stack:  # the resolving object a scenario's setup put on the stack
                self.st.stack[len(self.st.stack) - 1 - self.st.stack[::-1].index(None)] = slot
        if d.get("ca", 0) != 12 and slot in self.st.stack:
            self.leave_stack(d, g, slot)
        else:
            self.emit_effect(d, g)

    def on_CastCommitted(self, d, g):
        self.emit("CastCommitted", d, g)

    def on_MarkOpen(self, d, g):
        self.st.marks += 1
        if self.st.marks == 1:
            self.emit("MarkOpen", d, g)
        else:
            self.drop(DROPPED_NESTED_MARK)

    def on_MarkClose(self, d, g):
        self.st.marks = max(0, self.st.marks - 1)
        if self.st.marks == 0:
            self.emit("MarkClose", d, g)
        else:
            self.drop(DROPPED_NESTED_MARK)

    def on_TriggerPend(self, d, g):
        st = d.get("st") or []
        ctl = st[9] & 0xFF if len(st) > 9 else NO_SEAT
        row = 0  # the fold takes the lowest free row of the pending area
        while row in self.st.pend:
            row += 1
        # An "until" return (CR 610.3): done at once in the frame, never put.
        oneshot = len(st) > 9 and bool((st[9] >> 8) & ONE_SHOT)
        self.st.pend[row] = (ctl, oneshot)
        self.emit("Pend", d, g, s=ctl, k="oneshot" if oneshot else "")

    def on_TriggerPut(self, d, g):
        if d.get("ca", 0) == 2:  # MORE: the row waits on, and only its amount grows
            return
        ctl, oneshot = self.st.pend.pop(d.get("c", 0), (NO_SEAT, False))
        put = d.get("ca", 0) != 1
        if ctl == NO_SEAT:
            # A row pended before the trace began (a scenario's setup): the
            # ability just pushed names the seat.
            self.diag("a TriggerPut of a row that is not tracked")
            ctl = self.st.put_seat if put else NO_SEAT
        self.emit("Put" if put else "Drop", d, g, s=ctl, k="oneshot" if oneshot and not put else "")

    def on_SeatLeaves(self, d, g):
        self.st.left.update(seats_of(d.get("mask", 0)))
        for s in seats_of(d.get("mask", 0)):
            self.emit("SeatLeaves", d, g, s=s, k=d.get("why", ""))

    def on_TailOwed(self, d, g):
        self.emit("TailOwed", d, g, n=d.get("b", 0))

    def on_GameOver(self, d, g):
        self.emit("GameOver", d, g, l=d.get("winners", 0))


def project(raw, run_id=0):
    """(lines, stats) of one run given its parsed raw lines."""
    return Projector(raw, run_id).run()


def project_file(path, run_id=0):
    return project(read_lines(path), run_id)


def merge(total, stats):
    for key in ("rows", "full", "adopted", "unknown"):
        total[key] = total.get(key, 0) + stats[key]
    for key in ("dropped", "diag", "broken"):
        into = total.setdefault(key, {})
        for name, n in stats[key].items():
            into[name] = into.get(name, 0) + n
    return total


def dumps(ln):
    return json.dumps(ln, separators=(",", ":"))


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("traces", nargs="+")
    ap.add_argument("--stats", action="store_true", help="print only the counts")
    args = ap.parse_args(argv)
    total = {}
    for run_id, path in enumerate(args.traces):
        lines, stats = project_file(path, run_id)
        merge(total, stats)
        if not args.stats:
            for ln in lines:
                sys.stdout.write(dumps(ln) + "\n")
    if args.stats:
        json.dump(total, sys.stdout, indent=1, sort_keys=True)
        sys.stdout.write("\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
