#!/usr/bin/env python3
"""Turns the engine's decoded event traces into event lists of the rules alphabet.

    python3 tools/tla/rules/glue.py OUT.jsonl TRACE.ndjson[.gz]...   # or folders of them

Input: the decoded lines of `gx_log::trace` (tools/tla/rows.py decode). Output: one JSON
object per line, an event list `tools/tla/rules/tlc.py trace` reads:
`{"id", "harness", "commit", "snap", "events": [[k, p, o, x, row], ...], "glue": {...}}`.
The alphabet is tools/tla/rules/ALPHABET.md; the table of what engine row becomes what
event is in tools/tla/rules/README.md ("The engine's glue") and is the code below.

This file knows the engine's rows and no rule. It renames; it never decides whether an
event was allowed. It is one of the fallible sources: at every decision line it compares
its own count of stack objects and waiting triggers with the engine's, and reports the
differences (`glue.stack_diff`, `glue.waiting_diff`).

A recorded run is cut into lists. A random game is one list from the start of the game.
A scenario or template run starts a list at the first priority decision after its setup,
and again after every call that is the test harness acting and not the game (`op`,
`inject`, `settle`): what the harness did between is in the next list's snapshot.
"""

import gzip
import json
import sys
from pathlib import Path

STEPS = ("untap", "upkeep", "draw", "main1", "begin_combat", "attackers", "blockers", "damage",
         "end_combat", "main2", "end", "cleanup")
# Action classes of a ChoiceMade row (gx-core `legal`): the answer to a priority decision.
PASS, SPECIAL, MANA = 0x00, 0x10, 0x20
# ZoneMove and PopStack causes (gx-state `zone::Cause`).
EFFECT, COUNTER, RESOLVE, SBA, LEAVE, CEASE = 0, 6, 7, 10, 11, 13
NO_SEAT = 15
HARNESS_CALLS = ("op", "inject", "settle")


def slot(obj):
    return obj & 0xFFFF


class Glue:
    def __init__(self, header):
        self.header = header
        self.seats = header["seats"]
        self.layout = None            # the store's seat count: zone numbers depend on it
        self.lists = []
        self.events = None            # the open list's events, or None between lists
        self.snap = None
        self.next_obj = 1
        self.stack = {}               # slot -> [number, controller seat (1-based, 0 unknown), committed]
        self.order = []               # slots on the stack, bottom first
        self.pending = {}             # pending record -> [number, index of its Trig event or None]
        self.life = None              # per seat, once a GameSetup row said it
        self.left = 0
        self.chosen = False           # the last priority answer was a cast or an activation
        self.chosen_puts = set()      # ids of the Put events a player chose
        self.log = []                 # undo journal: (row, fn) newest last
        self.row = 0
        self.asked = None             # seat (1-based) of the pending decision
        self.last_dec_i = None
        self.active = 0
        self.sba = []                 # open Sba frames: [depth, index of the Check event, count]
        self.resolving = []           # open Resolve frames: (depth, slot of the object)
        self.depth = 0
        self.attack = None            # [declared count, emitted] in an attackers step
        self._open_puts = []          # Put events of casts and activations not yet finished
        self.marks = 0                # undo marks open
        self.put_mark = {}            # object number -> the undo mark its cast or activation opened
        self.reask = None             # the seat whose priority decision was withdrawn, to be asked again
        self.passed_run = []          # seats that passed in succession since the last action
        self.pushed_trigger = None
        self.stats = {"decisions": 0, "stack_diff": 0, "waiting_diff": 0, "undeclared_put": 0}
        self.playing = header["harness"] == "soak"
        self.cut = not self.playing   # waiting for a priority decision to start a list
        if self.playing:
            self.open_list(self.game_start())

    # -- lists

    def game_start(self):
        n = self.seats
        return {"order": list(range(1, n + 1)), "active": 0, "step": "none", "turn": 0, "stack": [], "prio": 0,
                "passed": [], "waiting": [], "life": [40] * n, "poison": [0] * n, "cmdr": [0] * n}

    def open_list(self, snap):
        self.events = [["Start", 0, 1, "", self.row]]
        self.snap = snap
        self.cut = False

    def close_list(self):
        if self.events is not None and len(self.events) > 1:
            first_damage(self.events)
            hid = self.header["id"] + (f"#{len(self.lists) + 1}" if self.header["harness"] != "soak" else "")
            self.lists.append({"id": hid, "harness": self.header["harness"], "commit": self.header.get("commit", ""),
                               "snap": self.snap, "events": self.events})
        self.events = None

    def emit(self, k, p=0, o=0, x=""):
        if self.events is None:
            return None
        asked_again = self.reask
        if k != "Leaves":             # anything else that happens ends a pending "asked again"
            self.reask = None         # (a second player leaving does not: the question is still open)
        self.events.append([k, p, o, x, self.row])
        n = len(self.events)

        def undo():
            self.reask = asked_again  # an event that is rolled back ended nothing
            if self.events is not None:
                del self.events[n - 1:]
        self.log.append((self.row, undo))
        return n - 1

    def set(self, d, key, value):
        """d[key] = value (None deletes), undone by a rollback past this row."""
        old = d.get(key, KeyError)
        if value is None:
            d.pop(key, None)
        else:
            d[key] = value

        def undo():
            if old is KeyError:
                d.pop(key, None)
            else:
                d[key] = old
        self.log.append((self.row, undo))

    def push(self, s, number, seat):
        self.set(self.stack, s, [number, seat, False])
        order = list(self.order)
        self.order = order + [s]
        self.log.append((self.row, lambda: setattr(self, "order", order)))

    def pop(self, s):
        self.set(self.stack, s, None)
        order = list(self.order)
        self.order = [x for x in order if x != s]
        self.log.append((self.row, lambda: setattr(self, "order", order)))

    def fresh(self):
        n = self.next_obj
        self.next_obj += 1
        return n

    # -- lines

    def feed(self, d):
        t = d["t"]
        if t == "e":
            self.row = d["i"]
            self.event_row(d)
        elif t == "rb":
            self.rollback(d["to"])
        elif t == "dec":
            self.decision(d)
        elif t == "note" and d.get("o") == "play":
            self.playing = True
        elif t == "call" and d["o"] in HARNESS_CALLS and self.header["harness"] != "soak":
            self.close_list()
            self.cut = True
        elif t == "end":
            self.close_list()

    def rollback(self, to):
        undone_puts = []
        while self.log and self.log[-1][0] >= to:
            self.log.pop()[1]()
        # A cast or activation whose first row is gone was taken back (CR 733.1): its Put stays in the
        # list, what followed it is gone, and an Undo closes it.
        if self.events is not None:
            for ev in self._open_puts:
                # A Put no player chose (no cast or activate answer before it) and that is rolled
                # back at once is the engine trying whether the cast is possible: not an event.
                if ev[4] >= to and ev not in self.events and id(ev) in self.chosen_puts:
                    undone_puts.append(ev)
            for ev in undone_puts[:1]:
                self.events.append(ev)
                self.events.append(["Undo", ev[1], ev[2], "", to])
                self.reask = ev[1]    # the player still holds the priority the cast began under
        self._open_puts = [ev for ev in self._open_puts if ev[4] < to]
        self.chosen_puts = {id(ev) for ev in self._open_puts if id(ev) in self.chosen_puts}

    def decision(self, d):
        self.stats["decisions"] += 1
        if self.layout is None:
            self.layout = len(d["trig"])
        self.left = d.get("left", 0)
        self.active = d.get("act", 0) + 1
        if d["stack"] != len(self.order):
            self.stats["stack_diff"] += 1
        if sum(d["trig"]) != len(self.pending):
            self.stats["waiting_diff"] += 1
        self.asked = d["seat"] + 1
        self.chosen = False
        if d["dk"] != "Priority" or d["i"] == self.last_dec_i:
            self.last_dec_i = d["i"]
            return
        self.last_dec_i = d["i"]
        again, self.reask = self.reask == self.asked, None
        if again and self.events is not None:
            return
        self.row = d["i"] - 0.5       # the decision stands before row i: a rollback to i keeps it
        if self.events is None:
            if self.playing and self.cut and d["stack"] == len(self.order) and sum(d["trig"]) == len(self.pending):
                self.open_list(self.position(d))
            return
        self.attackers_declared()
        self.emit("Grant", self.asked)

    def position(self, d):
        n = d["seats"]
        order = [s + 1 for s in range(n) if not (d.get("left", 0) >> s) & 1]
        life = [self.life[s - 1] if self.life else 20 for s in order]
        step = d.get("step", d.get("cur", 0))
        return {"order": order, "active": d["act"] + 1, "step": STEPS[step] if step < len(STEPS) else "none",
                "turn": d.get("turn", 0), "prio": d["seat"] + 1,
                "passed": sorted({p for p in self.passed_run if p in order and p != d["seat"] + 1}),
                "stack": [{"o": self.stack[s][0], "p": self.stack[s][1]} for s in self.order],
                "waiting": [{"o": v[0], "p": 0} for v in self.pending.values()],
                "life": [max(x, 0) for x in life], "poison": [0] * len(order), "cmdr": [0] * len(order)}

    def attackers_declared(self):
        if self.attack and not self.attack[1]:
            self.attack[1] = True
            # With the active player gone the turn goes on without one (CR 800.4j): nobody declares.
            if not (self.left >> (self.active - 1)) & 1:
                self.emit("Attack", self.active, self.attack[0])

    def seat_of(self, d):
        s = d.get("s", NO_SEAT)
        return s + 1 if s != NO_SEAT else (self.asked or 0)

    def stack_zone(self):
        return 3 * (self.layout or self.seats) + 1

    def event_row(self, d):
        k = d["k"]
        if k == "FramePush":
            self.depth = d.get("dp", self.depth + 1)
            if d.get("fk") == "Sba":
                self.sba.append([self.depth, self.emit("Check", 0, 0), 0])
            elif d.get("fk") == "Resolve":
                # The frame's first word is the slot of the object it resolves.
                self.resolving = self.resolving + [(self.depth, (d.get("st") or [None])[0])]
        elif k == "FramePop":
            if self.resolving and self.resolving[-1][0] == self.depth:
                self.resolving = self.resolving[:-1]
            if self.sba and self.sba[-1][0] == self.depth:
                _, at, count = self.sba.pop()
                if at is not None and self.events is not None and at < len(self.events):
                    self.events[at][2] = max(count, 1)
            self.depth -= 1
        elif k == "TurnBegin":
            self.active = d.get("s", 0) + 1
            self.emit("TurnBegin", self.active, 0, "extra" if d.get("f", 0) & 1 else "")
        elif k == "StepBegin":
            step = d.get("step", d.get("c", 0))
            self.attack = [0, False] if step == 5 else None
            self.passed_run = []
            self.emit("StepBegin", 0, 0, STEPS[step])
        elif k == "StepEnd":
            self.attackers_declared()
            self.emit("StepEnd", 0, 0, STEPS[d.get("step", d.get("c", 0))])
        elif k == "DeclareAttacker":
            if self.attack and not d.get("f", 0) & 1:
                self.attack[0] += 1
        elif k == "ChoiceMade":
            if d.get("fk") == "Priority" and self.asked:
                cls = d.get("cls", 0)
                if cls == PASS:
                    self.passed_run = self.passed_run + [self.asked]
                elif cls != 0xFF:
                    self.passed_run = []
                    self.chosen = cls not in (SPECIAL, MANA)
                if cls == PASS:
                    self.emit("Pass", self.asked)
                elif cls == SPECIAL:
                    self.emit("Act", self.asked, 0, "special")
                elif cls == MANA:
                    self.emit("Act", self.asked, 0, "mana")
                elif cls == 0xFF:
                    # The question was withdrawn (another player left): asking the same seat again
                    # is the same priority, not a new one.
                    self.reask = self.asked
        elif k == "PushSpell":
            self.put(d, slot(d.get("a", 0)), self.seat_of(d), "spell")
        elif k == "PushAbility":
            if d.get("f", 0) & 1:
                self.put(d, slot(d.get("a", 0)), self.seat_of(d), "activated")
            else:
                # A triggered ability: its TriggerPut row, which follows, names the waiting record.
                self.pushed_trigger = (slot(d.get("a", 0)), self.seat_of(d))
        elif k == "TriggerPend":
            # The row does not name its pending record: the store takes the lowest free one.
            rec = 0
            while rec in self.pending:
                rec += 1
            n = self.fresh()
            at = self.emit("Trig", 0, n)
            self.set(self.pending, rec, [n, at])
        elif k == "TriggerPut":
            rec = self.pending.get(d.get("c", 0))
            if d.get("ca", 0) == 1:
                if rec:
                    self.emit("TrigDrop", 0, rec[0])
                    self.set(self.pending, d.get("c", 0), None)
            else:
                s, seat = self.pushed_trigger or (slot(d.get("a", 0)), self.asked or 0)
                self.pushed_trigger = None
                if rec:
                    n = rec[0]
                    if rec[1] is not None and self.events is not None and rec[1] < len(self.events):
                        self.events[rec[1]][1] = seat      # the Trig event learns its controller here
                    self.set(self.pending, d.get("c", 0), None)
                else:
                    n = self.fresh()
                    self.stats["undeclared_put"] += 1
                self.push(s, n, seat)
                self.emit("Put", seat, n, "triggered")
        elif k == "CopyStack":
            n = self.fresh()
            seat = self.seat_of(d)
            self.push(slot(d.get("a", 0)), n, seat)
            self.emit("Put", seat, n, "copy")
        elif k == "CastCommitted":
            rec = self.stack.get(slot(d.get("a", 0)))
            if rec:
                self.set(self.stack, slot(d.get("a", 0)), [rec[0], rec[1], True])
                self.emit("Done", rec[1], rec[0])
                self._open_puts = [e for e in self._open_puts if e[2] != rec[0]]
        elif k == "MarkOpen":
            self.marks = d.get("a", 0)
        elif k == "MarkClose":
            # The undo mark of a cast or an activation closes when it commits (events.toml): an
            # activation has no other row for "finished activating" (CR 602.2b). A mark opened
            # inside it (a mana ability activated to pay) closes without finishing it.
            for ev in self._open_puts[-1:]:
                if self.put_mark.get(ev[2]) == d.get("a", 0):
                    self.emit("Done", ev[1], ev[2])
                    self._open_puts = self._open_puts[:-1]
            self.marks = d.get("a", 1) - 1
        elif k == "PopStack":
            self.leave_stack(slot(d.get("a", 0)), d.get("ca", 0), False)
        elif k == "ZoneMove":
            s = slot(d.get("a", 0))
            ca = d.get("ca", 0)
            if s in self.stack:
                # A spell removed without resolving says so in `b` (not when it enters the battlefield).
                unresolved = bool(d.get("b", 0) & 1) and d.get("c", 0) & 0xFF != 3 * (self.layout or self.seats)
                self.leave_stack(s, ca, unresolved)
            elif d.get("c", 0) & 0xFF == self.stack_zone() and ca != 12:
                self.put(d, s, self.seat_of(d), "spell")
            if ca == SBA and self.sba:
                self.sba[-1][2] += 1
        elif k == "SeatLeaves":
            mask = d.get("b", 0)
            for s in range(16):
                if (mask >> s) & 1:
                    self.left |= 1 << s
                    if self.sba and d.get("ca", 0) == 0:
                        self.sba[-1][2] += 1
                    self.emit("Leaves", s + 1, 0, "concede" if d.get("ca", 0) == 1 else "lose")
        elif k == "GameOver":
            mask = d.get("b", 0)
            winners = [s + 1 for s in range(16) if (mask >> s) & 1]
            self.emit("Over", winners[0] if len(winners) == 1 else 0)
        elif k == "GameSetup":
            if d.get("b", 0) and self.life is None:
                self.life = [d["b"]] * self.seats
                if self.snap and self.events is not None and len(self.events) == 1:
                    self.snap["life"] = list(self.life)
        elif k in ("GainLife", "LoseLife"):
            s = d.get("s", NO_SEAT)
            if self.life is not None and s < len(self.life):
                old = self.life[s]
                self.life[s] = old + (d.get("b", 0) if k == "GainLife" else -d.get("b", 0))
                life = self.life
                self.log.append((self.row, lambda: life.__setitem__(s, old)))
                self.emit("Life", s + 1, max(self.life[s], 0))
        elif k == "Draw":
            if "a" not in d or d["a"] == 0xFFFFFFFF:
                self.emit("DrawEmpty", d.get("s", 0) + 1)

    def put(self, d, s, seat, how):
        n = self.fresh()
        self.push(s, n, seat)
        at = self.emit("Put", seat, n, how)
        if at is not None:
            self._open_puts = self._open_puts + [self.events[at]]
            if self.chosen or how == "triggered":
                self.chosen_puts.add(id(self.events[at]))
            self.put_mark[n] = self.marks

    def leave_stack(self, s, ca, unresolved):
        rec = self.stack.get(s)
        if not rec:
            return
        self.pop(s)
        self.passed_run = []
        mine = bool(self.resolving) and self.resolving[-1][1] == s
        gone = bool(rec[1]) and bool((self.left >> (rec[1] - 1)) & 1)   # its controller has left
        if ca == CEASE and not gone:
            ca = None if mine else EFFECT     # ended by an effect (the turn or the combat ends), nobody left
        if ca == RESOLVE and unresolved:
            self.emit("Gone", 0, rec[0], "fizzled")
        elif ca == RESOLVE or (mine and ca not in (COUNTER, LEAVE, CEASE)):
            # The resolving object, moved by its own effect, has finished resolving (CR 608.2n): the
            # trace has no other row for it. An ability removed without resolving leaves by the same
            # row as one that resolved, so it is recorded as Resolved too (the trace cannot tell).
            self.emit("Resolved", 0, rec[0])
        else:
            why = "countered" if ca == COUNTER else "left" if ca in (LEAVE, CEASE) else "moved"
            self.emit("Gone", 0, rec[0], why)


def first_damage(events):
    """The first of two combat damage steps of one combat is `first_damage` (CR 510.4)."""
    begins = []
    for n, ev in enumerate(events):
        if ev[0] == "StepBegin" and ev[3] == "damage":
            begins.append(n)
        elif ev[0] in ("TurnBegin",) or (ev[0] == "StepBegin" and ev[3] not in ("damage",)):
            if len(begins) == 2:
                for m in range(begins[0], begins[1]):
                    if events[m][0] in ("StepBegin", "StepEnd") and events[m][3] == "damage":
                        events[m][3] = "first_damage"
            begins = []
    if len(begins) == 2:
        for m in range(begins[0], begins[1]):
            if events[m][0] in ("StepBegin", "StepEnd") and events[m][3] == "damage":
                events[m][3] = "first_damage"


def read(path):
    opener = gzip.open if str(path).endswith(".gz") else open
    glue = None
    with opener(path, "rt", encoding="utf-8") as f:
        for line in f:
            d = json.loads(line)
            if d["t"] == "trace":
                glue = Glue(d)
            elif glue is not None:
                glue.feed(d)
    if glue is None:
        return [], {}
    glue.close_list()
    return glue.lists, glue.stats


def files(paths):
    for p in paths:
        p = Path(p)
        if p.is_dir():
            yield from sorted(q for q in p.rglob("*.ndjson*") if q.is_file() and not q.name.endswith(".tmp"))
        else:
            yield p


def main(argv):
    if len(argv) < 3:
        sys.exit(__doc__)
    total = {"files": 0, "lists": 0, "events": 0, "decisions": 0, "stack_diff": 0, "waiting_diff": 0, "undeclared_put": 0}
    with open(argv[1], "w", encoding="utf-8") as out:
        for path in files(argv[2:]):
            lists, stats = read(path)
            total["files"] += 1
            for key, v in stats.items():
                total[key] += v
            for item in lists:
                total["lists"] += 1
                total["events"] += len(item["events"])
                out.write(json.dumps(item, separators=(",", ":")) + "\n")
    print("glue\t" + "\t".join(f"{k}={v}" for k, v in total.items()), file=sys.stderr)


if __name__ == "__main__":
    main(sys.argv)
