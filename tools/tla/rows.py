#!/usr/bin/env python3
"""Reader of event traces (`gx_log::trace`, line format version 2).

    python3 tools/tla/rows.py decode IN OUT [--jobs N]

An event trace holds each event row as its own fields and no more (the format is in the module
doc of `crates/gx-log/src/trace.rs`). This reader is the one place that knows what a control row
packs into its operands. It keeps the rows (cut back at every `rb` line), rebuilds the frame stack
from the kept rows alone, and gives each line back with the decoded fields added:

- `FramePush`: `fk` the kind pushed, `at` its offset, `pc` its stage, `size`, `hf` its header
  flags, `below` the kind under it (null for none), `dp` the depth after;
- `FramePop`: `fk`, `at`, `pc` of the frame popped, `dp` the depth after;
- `FrameSet`: `fk`, `at`, `pc` of the frame that holds the byte (`pc` after the write) and `off`
  the offset inside it (`abs` when no frame holds it), `w` the width in bytes, `v` the value;
- `ChoiceMade`: `fk`, `at`, `pc`, `off` as for `FrameSet`, `cls` the action class, `op` its operand;
- `SetDecision`: `seat`, `ans`, `dk`, `df`, `n` options, `fk`, `at`, `pc` of the posing frame;
- `SeatLeaves`: `mask`, `why`; `GameOver`: `winners`; `StepBegin`, `StepEnd`: `step`.

A `dec` line carries the store's own frame stack; the rebuilt one must equal it, frame for frame
and header byte for header byte, and the decision it states must be the one the last kept
`SetDecision` row posed (its `pend` flag is 1 exactly when a kept row poses one). The `call` and
`ret` lines must bracket: no call inside a call, no `ret` without one, no `dec` or `end` line
inside one, and no row or rollback outside one once the game is played (after the `play` note of
a scenario or template run, anywhere in a soak game). A difference is an error that names the
file and the row (`Reader.errors`, `Reader.report`), as is a line out of step (`i`, `ln`, a
rollback's `to`, the `end` line's `rows`).

`decode` writes the decoded lines (IN and OUT a file, or two directories; `.gz` by suffix, and a
directory's files are written compressed) and exits 1 when anything did not hold. A file with an
error gets no output under its name: what was decoded stays as `OUT.tmp`. A `*.tmp` file under IN
is a trace whose run did not finish (the recorder renames a whole file) and is an error too.

The decoded lines are the lines of format version 1, field for field: `ln` is dropped, a frame of
`fs` is `[kind, stage, offset, size, body]`, `step` is the step id of the `Step` frame and `ok`
says whether the rebuilt stack was the store's. A file that is version 1 already passes through.

Standard library only. Test: tools/tla/test_rows.py.
"""
import argparse
import gzip
import json
import multiprocessing
import os
import sys

FRAME = ("Game", "Turn", "Step", "Priority", "Cast", "Activate", "Resolve", "Choose", "TriggerOrder", "Sba",
         "Replace", "DeclareAttackers", "DeclareBlockers", "CombatDamage", "Subgame", "Melee")
DECISION = ("Priority", "Choose", "TriggerOrder", "DeclareAttackers", "DeclareBlockers", "Mulligan")
HEADER = 8           # bytes of a frame header: kind 0, flags 1, size 2..3, stage 4..5, frame below 6..7
NONE_BELOW = 0xFFFF  # `below` of the bottom frame
STAGED = ("stn", "st")


def name(table, i):
    return table[i] if i < len(table) else "?"


def word(hdr, i):
    return hdr[i] | hdr[i + 1] << 8


def header(kind, flags, size, pc, below):
    return bytes((kind & 255, flags & 255)) + b"".join((v & 0xFFFF).to_bytes(2, "little") for v in (size, pc, below))


def holder(stack, off):
    """The place in `stack` of the topmost frame that holds frame byte `off`, or None."""
    for i in range(len(stack) - 1, -1, -1):
        at, hdr = stack[i]
        if at <= off < at + word(hdr, 2):
            return i
    return None


def written(stack, off, data):
    """`stack` after `data` is written at frame byte `off`: header bytes change, a body is not kept."""
    out = list(stack)
    for i, (at, hdr) in enumerate(stack):
        lo, hi = max(off, at), min(off + len(data), at + HEADER)
        if lo < hi:
            out[i] = (at, hdr[:lo - at] + data[lo - off:hi - off] + hdr[hi - at:])
    return tuple(out)


def frame_fields(frame):
    at, hdr = frame
    return {"fk": name(FRAME, hdr[0]), "at": at, "pc": word(hdr, 4)}


def open_text(path, mode="rt", packed=None):
    """A trace file as text: gzip when its name ends `.gz` (or `packed` says so)."""
    packed = path.endswith(".gz") if packed is None else packed
    return (gzip.open if packed else open)(path, mode, encoding="utf-8")


class Reader:
    """One event trace, line by line. `stack` is the frame stack after the kept rows: a tuple of
    (offset, 8 header bytes), bottom first. `before[i]` is the state before kept row `i` (the
    stack and the decision posed and not yet answered), so a rollback restores `before[to]`."""

    def __init__(self, path=""):
        self.path = path
        self.stack = ()
        self.posed = None
        self.before = []
        self.ln = 0
        self.errors = []     # (rows kept when it was seen, what did not hold, the particulars)
        self.ended = False
        self.size = 0        # bytes of text read
        self.call = None     # the engine call that is open: its `call` line was read, its `ret` not
        self.played = False  # rows are the game's from here on, so each is inside a call

    def error(self, what, detail=""):
        self.errors.append((len(self.before), what, detail))

    def report(self):
        """One line per error: the file, the row, what did not hold."""
        return ["%s: row %d: %s%s" % (self.path, row, what, detail and ": " + detail)
                for row, what, detail in self.errors]

    # ---------------------------------------------------------------- rows

    def row(self, o):
        """The decoded line of one `e` line (its own fields, then the decoded ones, then the staged
        words); the row is kept."""
        if o.get("i") != len(self.before):
            self.error("row index out of step", "i is %s" % o.get("i"))
        if self.played and self.call is None:
            self.error("row outside a call", str(o.get("k")))
        self.before.append((self.stack, self.posed))
        out = {k: v for k, v in o.items() if k not in STAGED}
        decode = getattr(self, "on_" + str(o.get("k")), None)
        if decode is not None:
            decode(out, o.get("a", 0), o.get("b", 0), o.get("c", 0), o.get("ca", 0))
        out.update((k, o[k]) for k in STAGED if k in o)
        return out

    def on_FramePush(self, out, _a, b, c, _ca):
        top = self.stack[-1] if self.stack else None
        at = (top[0] + word(top[1], 2)) & 0xFFFF if top else 0
        size = ((c >> 8) & 0xFFF) * 8
        frame = (at, header(c & 0xFF, (c >> 20) & 0xF, size, b, top[0] if top else NONE_BELOW))
        self.stack += (frame,)
        out.update(frame_fields(frame))
        out.update(size=size & 0xFFFF, hf=(c >> 20) & 0xF, below=name(FRAME, top[1][0]) if top else None,
                   dp=len(self.stack))

    def on_FramePop(self, out, _a, _b, _c, _ca):
        if self.stack:
            out.update(frame_fields(self.stack[-1]))
            self.stack = self.stack[:-1]
        else:
            self.error("pop of an empty stack")
        out["dp"] = len(self.stack)

    def write(self, out, off, data):
        """A write into the frame region: the frame that held the byte before it, as it is after."""
        i = holder(self.stack, off)
        self.stack = written(self.stack, off, data)
        if i is None:
            out["abs"] = off
        else:
            out.update(frame_fields(self.stack[i]))
            out["off"] = off - self.stack[i][0]

    def on_FrameSet(self, out, a, b, c, _ca):
        w = 1 << ((c >> 16) & 3)
        v = (b | a << 32) & ((1 << 8 * w) - 1)
        self.write(out, c & 0xFFFF, v.to_bytes(w, "little"))
        out.update(w=w, v=v)

    def on_ChoiceMade(self, out, a, b, c, _ca):
        self.write(out, c, b.to_bytes(4, "little"))
        out.update(cls=a >> 24, op=a & 0xFFFFFF)
        self.posed = None

    def on_SetDecision(self, out, a, b, _c, _ca):
        seat, ans, dk, df = a & 255, a >> 8 & 255, a >> 16 & 255, a >> 24
        out.update(seat=seat, ans=ans, dk=name(DECISION, dk), df=df, n=b >> 16)
        i = holder(self.stack, b & 0xFFFF)
        out.update({"at": b & 0xFFFF} if i is None else frame_fields(self.stack[i]))
        self.posed = (seat, ans, name(DECISION, dk), b & 0xFFFF, b >> 16)

    def on_SeatLeaves(self, out, _a, b, _c, ca):
        out.update(mask=b, why="lose" if ca == 0 else "concede")

    def on_GameOver(self, out, _a, b, _c, _ca):
        out["winners"] = b

    def on_StepBegin(self, out, _a, _b, c, _ca):
        out["step"] = c

    on_StepEnd = on_StepBegin

    def rollback(self, o):
        """An `rb` line: the rows from `to` on did not happen."""
        to = o.get("to", 0)
        if self.played and self.call is None:
            self.error("rollback outside a call")
        if not 0 <= to <= len(self.before) or len(self.before) - to != o.get("drop"):
            self.error("rollback out of step", "to %s, drop %s" % (to, o.get("drop")))
            to = max(0, min(to, len(self.before)))
        if to < len(self.before):
            self.stack, self.posed = self.before[to]
            del self.before[to:]

    # ---------------------------------------------------------------- the other lines

    def frames(self):
        """The rebuilt frame stack as a `dec` line of version 2 states the store's."""
        return [[at, name(FRAME, h[0]), h[1], word(h, 2), word(h, 4), word(h, 6)] for at, h in self.stack]

    def decision(self, o):
        """The decoded line of a `dec` line; the rebuilt stack is checked against the store's."""
        store = [f[:6] for f in o.get("fs", [])]
        ok = store == self.frames()
        if o.get("i") != len(self.before):
            self.error("decision row index out of step", "i is %s" % o.get("i"))
        if not ok:
            self.error("rebuilt stack differs from the store's at a decision", "%s, the store's %s" % (self.frames(), store))
            kinds = [FRAME.index(f[1]) if f[1] in FRAME else 255 for f in store]
            self.stack = tuple((f[0], header(k, *f[2:6])) for f, k in zip(store, kinds))
        stated = (o.get("seat"), o.get("ans"), o.get("dk"), o.get("at"), o.get("n"))
        if self.posed is not None and self.posed != stated:
            self.error("decision differs from its SetDecision row", "%s, the row's %s" % (stated, self.posed))
        if (self.posed is None) != (o.get("pend") != 1):
            self.error("decision-pending flag differs from the rows",
                       "pend is %s, %s" % (o.get("pend"), "no kept row poses one" if self.posed is None else "a row poses one"))
        if self.call is not None:
            self.error("decision line inside a call", self.call)
        out = {k: v for k, v in o.items() if k != "ln"}
        out["fs"] = [[f[1], f[4], f[0], f[3], f[6]] for f in o.get("fs", [])]
        for f in o.get("fs", []):
            if f[1] == "Step" and f[6]:
                out["step"] = int(f[6][:2], 16)
        out["ok"] = int(ok)
        return out

    def feed(self, o):
        """The decoded line of any line of a version 2 file."""
        t = o.get("t")
        if self.ended:
            self.error("line after the end line")
        if t == "trace":
            self.played = o.get("harness") == "soak"
            return dict(o, v=1)
        if t == "e":
            return self.row(o)
        self.ln += 1
        if o.get("ln") != self.ln:
            self.error("line number out of step: a line is missing", "ln is %s, not %d" % (o.get("ln"), self.ln))
            self.ln = o["ln"] if isinstance(o.get("ln"), int) else self.ln
        if t == "rb":
            self.rollback(o)
        elif t == "dec":
            return self.decision(o)
        elif t == "end":
            self.ended = True
            if o.get("rows") != len(self.before):
                self.error("end row count out of step", "rows is %s" % o.get("rows"))
            if self.call is not None:
                self.error("end inside a call", "%s, why %s" % (self.call, o.get("why")))
        elif t == "call":
            if self.call is not None:
                self.error("call inside a call", "%s inside %s" % (o.get("o"), self.call))
            self.call = str(o.get("o"))
        elif t == "ret":
            if self.call is None:
                self.error("ret without a call", str(o.get("o")))
            self.call = None
        elif t == "note":
            self.played = self.played or o.get("o") == "play"
        else:
            self.error("unknown line type", repr(t))
        return {k: v for k, v in o.items() if k != "ln"}


def read(path, reader=None):
    """The decoded lines of the event trace at `path`. `reader.errors` lists what did not hold; a
    file of format version 1 is given back as it is."""
    reader = reader if reader is not None else Reader(path)
    old = False
    try:
        with open_text(path) as f:
            for n, line in enumerate(f):
                reader.size += len(line.encode("utf-8"))
                if not line.strip():
                    continue
                o = json.loads(line)
                if n == 0:
                    old = o.get("t") == "trace" and o.get("v") == 1
                    if o.get("t") != "trace" or o.get("v") not in (1, 2):
                        reader.error("first line is no header of version 1 or 2")
                yield o if old else reader.feed(o)
    except (OSError, ValueError, EOFError) as e:
        reader.error("unreadable: %s" % type(e).__name__)
    if not old and not reader.ended:
        reader.error("no end line")


def dumps(o):
    """One line as the recorder writes it: no spaces, the keys in order."""
    return json.dumps(o, separators=(",", ":"), ensure_ascii=False)


def decode(src, dst):
    """Writes the decoded lines of `src` to `dst`; returns the errors. With an error nothing is
    left under `dst`'s name: what was decoded stays in `dst + ".tmp"`."""
    reader = Reader(src)
    os.makedirs(os.path.dirname(os.path.abspath(dst)), exist_ok=True)
    with open_text(dst + ".tmp", "wt", packed=dst.endswith(".gz")) as out:
        for o in read(src, reader):
            out.write(dumps(o) + "\n")
    if not reader.errors:
        os.replace(dst + ".tmp", dst)
    elif os.path.exists(dst):
        os.remove(dst)  # an earlier run's output: it is not this input's
    return reader.report()


def _decode(pair):
    return decode(*pair)


def unfinished(root):
    """The `*.tmp` files under a directory: traces whose run did not finish, or a `decode` that
    found an error."""
    found = []
    for base, _dirs, files in os.walk(root):
        found += [os.path.join(base, f) for f in files if f.endswith(".tmp")]
    return sorted(found)


def pairs(src, dst):
    """(file in, file out) for a file, or for every trace under a directory (written compressed)."""
    if not os.path.isdir(src):
        return [(src, dst)]
    out = []
    for base, _dirs, files in os.walk(src):
        for f in sorted(files):
            if f.endswith((".ndjson", ".ndjson.gz")):
                rel = os.path.relpath(os.path.join(base, f), src)
                out.append((os.path.join(src, rel), os.path.join(dst, rel.removesuffix(".gz") + ".gz")))
    return sorted(out)


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("verb", choices=["decode"])
    ap.add_argument("src", metavar="IN")
    ap.add_argument("dst", metavar="OUT")
    ap.add_argument("--jobs", type=int, default=4)
    a = ap.parse_args(argv)
    work = pairs(a.src, a.dst)
    left = unfinished(a.src) if os.path.isdir(a.src) else []
    errors = len(left)
    for path in left:
        print("%s: an unfinished trace (the recorder renames a whole file)" % path, file=sys.stderr)
    bad = 0
    with multiprocessing.Pool(min(a.jobs, max(1, len(work)))) as pool:
        for found in pool.imap(_decode, work, chunksize=4):
            errors += len(found)
            bad += bool(found)
            for e in found[:5]:
                print(e, file=sys.stderr)
    print("rows: %d file(s) decoded, %d not (left as .tmp), %d unfinished, %d error(s)" % (
        len(work) - bad, bad, len(left), errors))
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
