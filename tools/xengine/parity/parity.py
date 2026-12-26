"""parity.py: compare per-engine parity traces and write the report data.

    python3 -I tools/xengine/parity/parity.py compare --trace ENGINE=FILE ... [--perf results.json] --out parity.json
    python3 -I tools/xengine/parity/parity.py report parity.json

Design: .spike/design-bot-policy-1202.md section 4; the record formats are in
crates/gx-oracle/src/trace.rs and canon.rs. The canonical policy is a pure function of a `D`
record, so the first line where two traces differ is where a live lockstep run would have
stopped. This tool only reads traces; it never runs an engine. Output is deterministic (sorted
keys, no clock). A measured parity.json or report is never committed.

Classes of the first divergence (a game's pair record stream is its D, S, B, E and X lines in file
order; O, P, U, C, F, M and R lines are side data keyed by game and stream index):

  start        the first S (k = 0) differs
  sequence     a different record kind, k, seat, kind or purpose at the same place
  options      same decision, different options hash or count (with O: the options one side lists)
  policy       same decision, options and bot view: the bot copies disagree (detail.repro is the missing golden row)
  projection   decisions equal, an S hash differs (with P: the differing field names)
  botview      the bot's input differs (B), with U: the differing field names
  payment      a projection whose differing fields are only tapped flags or pool
  follow       an `X follow` at or before the divergence: a follower could not take the leader's
               payment step (detail `<side>:<token>`, e.g. `b:not-offered 0114`)
  chars        D and S agree and a `C` differs: a permanent's power, toughness, types or colours after
               the layers (with F: the differing field names and `detail.permanents`); keywords are later; with no S on
               one side (two engines) the n-th `C` of a k pairs with the other's, the game's end not compared
  terminal     the E record differs, or one trace ends where the other goes on

A `Y` record (each seat's mana pool at a sync point, #6039) is read into `game["Y"][k]`, side data too: it
changes no class; at a divergence `detail.pool` names the seats whose pools differ when both sides wrote one.

An `L` record (each seat's `hand;library` refs at a sync point, #6122) is read into `game["L"][k]`, side data too:
it changes no class; at a divergence `detail.hidden` names `seatN.hand` / `seatN.library` where both sides wrote one
and they differ (the hand as a sorted list, the library in order).

An `M` record (the payment a leader made) is read into `game["M"][(k, n)]`, side data like `O`,
`P` and `U`: it is never part of the pair stream, so it changes no class and no rolling digest. Where both sides
wrote any, the first payment made from other sources is the result's `payment_at` ([`payment_at`]). The
trailing `offer=RRRR:t,…` field (the sources the leader's window offered; XPAY5, report-only) is
optional, so an `M` record carries 8 or 9 fields after the tag. The header's optional
`pay=lead|follow` key says which role a trace was written under; a `payment` class
in a pair where either trace is a follower is reported with the field suffix ` after-follow`.

For `policy` when both sides have O and U at k, `detail.repro` carries the inputs of the missing
heuristic.tsv row (the seed comes from game g's start line, which parity.py does not read).

An `R` record (`R game k seat len perm [refs [b|c]]`: one library shuffle the leader made after the deal,
`perm` the comma-separated old positions of the cards now at 0..len-1, empty for an empty library;
`refs`, when the leader knows its library as the shuffle found it, the canonical ref of the card at
each old position, so the follower applies `perm` to that order; a trailing `b` marks a bottom
order, cards put on the bottom of a library in a random order (CR 401.4), where `refs` are the
cards in the order the effect began with and `perm[j]` is the place there of the card now `j`th;
a trailing `c` marks cards that went from the seat's hand to its graveyard, `refs` in that order)
is side data like `M`: read into the ordered list `game["R"]`, never part of the pair stream, so it
changes no class and no rolling digest. The follower replays the shuffles and bottom orders it lists
(the answer script), so a game whose only random results are those is no longer excluded as
`chance`.

A `G` record (`G game k seat source object`: an object the mana ability of `source` took as its cost in
a payment, chosen by the contract's rule and posed to nobody, `canon.rs` grain rule 2) is side data too.
A pair's result carries `silent`, the number of them on each side, when there are any: in such a game agreement says that
the states after the pick agreed, not that the choice was put to the policy and compared.

An `N` record (`N game k turn seat act source x kicked found`) is a play the engine's adapter left out of the option
list at decision `k` because the payment rule finds no plan for it; `found` is 1 where a copy of the engine's game
found a payment (`left-out-payable`), else 0: not shown, which is no proof that it cannot be paid. A pair's result
carries `left_out`, for each side the plays left out (each once a turn) and those found payable. A diverged
game also carries `left_out_at_k`, for each side the plays left out at the divergence's own decision `k` and those found
payable, when there are any; a tally counts the games where either side has one found payable as
`left_out_payable_at_divergence` (the glue's own plan, not the engines, is the first difference there).

A `T` record (`T game k seat act source by steps`, verbose) is a play chosen at decision `k` that was taken back before
the next priority decision: `by` is `glue` where the adapter's payment rule found no plan and gave it up, `engine` where
the engine did (a cast whose card is back where it was); `steps` are the questions in between, each `kind=answer`.

A `J` record (`J game k issue seat source`) is one use of a workaround in the partner's adapter for a fault of the partner's
own card data that `issue` names: for one card, and side data. A pair's result carries `worked_round`, `{issue: uses}`,
when there are any: such a game says nothing about that fault, and what follows a use may come from it.

A game is excluded from a pair (never a pass) when an X record of class chance, stall,
unencodable, error or panic sits at or before the divergence (or anywhere in an identical game)
on either side, when an `error` X detail starts with `refused` (class `refused`: a refused deck),
or when one engine has no trace for it (class `missing`). A diverged game is also excluded, class
`i16-bound`, when a bot view at or before the divergence, on either side, holds a permanent whose
power or toughness sits at the `i16` bound (#3015: gaussian clamps there, the follower does not),
or when the same seat's life is at or under -32,000 on both sides by then (the damage such a power
deals; owner decision A31 a keeps the clamp and excludes these games). `panic` is a recovered driver panic,
counted on its own so a crashed game is never read as an engine that cannot encode a decision.
"""
import collections
import json
import os
import re
import sys

_HERE = os.path.dirname(os.path.abspath(__file__))
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)

from botview_diff import (BF_FIELDS, PERM_FIELDS, VIEW_VERSION, _decode_projection,
                          _decode_view, _diff_projection, projection_fields, view_fields)
from chars_diff import chars_detail, chars_fields

__all__ = ("BF_FIELDS", "PERM_FIELDS", "VIEW_VERSION", "_decode_projection",
           "_decode_view", "_diff_projection", "projection_fields", "view_fields")

EXCLUDE = ("chance", "stall", "unencodable", "refused", "error", "panic", "missing", "i16-bound")
# Power and toughness are i16 in gaussian (clamped, docs/hld/06-layers.md); a game that reaches
# the bound is past any real result (#3015).
I16_BOUND = (32767, -32768)
# A life total both engines took past this came from such a power (gaussian stops near -32768,
# the follower goes on): the same game, excluded as `i16-bound` (owner A31 a, 12-06).
LIFE_BOUND = -32000
CLASSES = ("start", "sequence", "options", "policy", "projection", "botview", "payment", "follow",
           "chars", "terminal")
X_CLASSES = ("chance", "stall", "unencodable", "error", "panic", "follow")
KEEP = 10
SCHEMA = "parity/1"


class ParseError(Exception):
    """A malformed trace line; the message starts with `file:line:`."""


# ---------------------------------------------------------------- parsing

def _int(s, lo, hi):
    if not s.isdigit() and not (s[:1] == "-" and s[1:].isdigit()):
        raise ValueError(f"invalid integer {s!r}")
    v = int(s)
    if not lo <= v <= hi:
        raise ValueError(f"integer {s!r} out of range")
    return v


def _hex(s, digits=16):
    if len(s) != digits or any(c not in "0123456789abcdef" for c in s):
        raise ValueError(f"invalid lowercase hex field {s!r}")
    return s


def _header(rest):
    fields = {}
    for tok in rest.split():
        k, eq, v = tok.partition("=")
        if not eq:
            raise ValueError("invalid trace header")
        fields[k] = v
    for need in ("engine", "commit", "policy", "start", "seats"):
        if need not in fields:
            raise ValueError(f"header lacks {need}=")
    if fields.get("view", "masked") not in ("masked", "clairvoyant"):
        raise ValueError("invalid view mode")
    if fields.get("pay", "lead") not in ("lead", "follow"):
        raise ValueError("invalid pay role")
    _int(fields["seats"], 0, 255)
    fields.setdefault("view", "masked")
    out = {k: fields[k] for k in ("engine", "commit", "policy", "view", "start", "seats")}
    if "pay" in fields:
        out["pay"] = fields["pay"]
    return out


def _decision(f):
    return ("D", _int(f[0], 0, 2**32 - 1), _int(f[1], 0, 2**32 - 1), _int(f[2], 0, 255),
            _int(f[3], 0, 255), _hex(f[4]), _int(f[5], 0, 65535), _hex(f[6]),
            _int(f[7], 0, 65535), _hex(f[8]))


def _sync(f):
    return ("S", _int(f[0], 0, 2**32 - 1), _int(f[1], 0, 2**32 - 1), _hex(f[2]))


def _end(f):
    return ("E", _int(f[0], 0, 2**32 - 1), _int(f[1], -128, 127), _int(f[2], 0, 2**32 - 1),
            _int(f[3], 0, 2**32 - 1), _int(f[4], 0, 2**32 - 1), _int(f[5], 0, 2**32 - 1))


def _exception(f):
    if f[2] not in X_CLASSES:
        raise ValueError("invalid exception class")
    return ("X", _int(f[0], 0, 2**32 - 1), _int(f[1], 0, 2**32 - 1), f[2], f[3])


def _options(f):
    raw = f[2]
    opts = [_hex(t) for t in raw.split(",")] if raw else []
    return ("O", _int(f[0], 0, 2**32 - 1), _int(f[1], 0, 2**32 - 1), opts)


def _projection(f):
    raw = f[2]
    if len(raw) % 2 or any(c not in "0123456789abcdef" for c in raw):
        raise ValueError("invalid lowercase hex field")
    return ("P", _int(f[0], 0, 2**32 - 1), _int(f[1], 0, 2**32 - 1), bytes.fromhex(raw))


def _chars_hash(f):
    return ("C", _int(f[0], 0, 2**32 - 1), _int(f[1], 0, 2**32 - 1), _hex(f[2]))


def _chars_bytes(f):
    rec = _projection(f)
    return ("F",) + rec[1:]


def _botview(f):
    return ("B", _int(f[0], 0, 2**32 - 1), _int(f[1], 0, 2**32 - 1), _hex(f[2]))


def _view_bytes(f):
    raw = f[2]
    if len(raw) % 2 or any(c not in "0123456789abcdef" for c in raw):
        raise ValueError("invalid lowercase hex field")
    return ("U", _int(f[0], 0, 2**32 - 1), _int(f[1], 0, 2**32 - 1), bytes.fromhex(raw))


def _hexn(s, n):
    if len(s) != n or any(c not in "0123456789abcdef" for c in s):
        raise ValueError(f"invalid lowercase hex field {s!r}")
    return s


def _pay_step(step):
    """One mana step `RRRR/WUBRGC` or one `~tag` non-mana part of a payment."""
    if step == "~unknown":
        return True
    if step.startswith("~"):
        tag, sep, arg = step[1:].partition(":")
        if not sep:
            return False
        if tag in ("tap", "exile", "sac"):
            return len(arg) == 4 and all(c in "0123456789abcdef" for c in arg)
        return tag == "life" and bool(arg) and all(c in "0123456789" for c in arg)
    source, sep, counts = step.partition("/")
    return bool(sep) and len(source) == 4 and len(counts) == 6 \
        and all(c in "0123456789abcdef" for c in source + counts)


def _pay_steps(steps):
    return steps == "-" or (bool(steps) and all(_pay_step(s) for s in steps.split(",")))


def _cost(cost):
    generic, sep, counts = cost.partition("/")
    return bool(sep) and len(generic) == 2 and len(counts) == 6 \
        and all(c in "0123456789abcdef" for c in generic + counts)


def _pool(pool):
    if not pool:
        return False
    for group in pool.split(","):
        if group[:1] == "r":
            group = group[1:]
        if len(group) != 6 or any(c not in "0123456789abcdef" for c in group):
            return False
    return True


def _offer(value):
    """An `offer` trailer's value: `-`, or a comma list of `RRRR:t` (XPAY5)."""
    if value == "-":
        return True
    if not value:
        return False
    for entry in value.split(","):
        obj, sep, ty = entry.partition(":")
        if not (sep and len(obj) == 4 and len(ty) == 1
                and all(c in "0123456789abcdef" for c in obj) and ty in "WUBRGC"):
            return False
    return True


def _pay(f):
    steps, cost, pool = f[5], f[6], f[7]
    if not (_pay_steps(steps) and _cost(cost) and _pool(pool)):
        raise ValueError("invalid payment record")
    # The `offer=…` trailer is optional and additive: a record from a leader
    # before XPAY5 carries 8 fields after the tag, one from after it carries 9.
    offer = ""
    if len(f) == 9:
        field = f[8]
        if not field.startswith("offer=") or not _offer(field[len("offer="):]):
            raise ValueError("invalid payment record")
        offer = field[len("offer="):]
    return ("M", _int(f[0], 0, 2**32 - 1), _int(f[1], 0, 2**32 - 1), _int(f[2], 0, 255),
            _hexn(f[3], 16), _int(f[4], 0, 65535), steps, cost, pool, offer)


def _pools(f):
    """`Y`: each seat's mana pool at a sync point, one `M`-style pool field per seat (#6039)."""
    if not f[2:] or not all(_pool(p) for p in f[2:]):
        raise ValueError("invalid pool record")
    return ("Y", _int(f[0], 0, 2**32 - 1), _int(f[1], 0, 2**32 - 1), tuple(f[2:]))


_REFS = re.compile(r"[0-9a-f]{1,4}(,[0-9a-f]{1,4})*")


def _zones(f):
    """`L`: each seat's `hand;library` refs at a sync point (#6122), one field per seat."""
    pairs = []
    for p in f[2:]:
        hand, sep, lib = p.partition(";")
        if not sep or not all(not x or _REFS.fullmatch(x) for x in (hand, lib)):
            raise ValueError("invalid zones record")
        pairs.append((hand, lib))
    return ("L", _int(f[0], 0, 2**32 - 1), _int(f[1], 0, 2**32 - 1), tuple(pairs))


def _shuffle(f):
    seat, n, perm = _int(f[2], 0, 255), _int(f[3], 0, 65535), f[4]
    if len(f) == 6 and f[5] == "f":
        bits = tuple(_int(w, 0, 1) for w in perm.split(",")) if perm else ()
        if n == 0 or len(bits) != n:
            raise ValueError("invalid flip record")
        return ("R", _int(f[0], 0, 2**32 - 1), _int(f[1], 0, 2**32 - 1), seat, bits, "f")
    order = [_int(w, 0, 65535) for w in perm.split(",")] if perm else []
    if len(order) != n or sorted(order) != list(range(n)):
        raise ValueError("invalid shuffle record")
    head = ("R", _int(f[0], 0, 2**32 - 1), _int(f[1], 0, 2**32 - 1), seat, tuple(order))
    if len(f) == 5:
        return head
    refs = tuple(_int(w, 0, 65535) for w in f[5].split(","))
    if len(refs) != n or len(set(refs)) != n:
        raise ValueError("invalid shuffle record")
    if len(f) == 6:
        return head + (refs,)
    # "b": cards put on the bottom; "c": cards that went from the hand to the graveyard.
    if f[6] not in ("b", "c"):
        raise ValueError("invalid shuffle record")
    return head + (refs, f[6])


def _given(f):
    return ("G", _int(f[0], 0, 2**32 - 1), _int(f[1], 0, 2**32 - 1), _int(f[2], 0, 255),
            _int(f[3], 0, 65535), _int(f[4], 0, 65535))


def _left_out(f):
    flags = tuple(_int(w, 0, 1) for w in f[7:])
    return ("N", _int(f[0], 0, 2**32 - 1), _int(f[1], 0, 2**32 - 1), _int(f[2], 0, 65535), _int(f[3], 0, 255),
            _int(f[4], 0, 255), _int(f[5], 0, 65535), _int(f[6], 0, 65535)) + flags


def _taken_back(f):
    if f[5] not in ("glue", "engine"):
        raise ValueError("bad taker-back")
    return ("T", _int(f[0], 0, 2**32 - 1), _int(f[1], 0, 2**32 - 1), _int(f[2], 0, 255), _int(f[3], 0, 255),
            _int(f[4], 0, 65535), f[5], f[6])


def _worked_round(f):
    return ("J", _int(f[0], 0, 2**32 - 1), _int(f[1], 0, 2**32 - 1), _int(f[2], 1, 2**32 - 1), _int(f[3], 0, 255),
            _int(f[4], 0, 65535))


def _skipped(f):
    # A question or option the adapter left out: game, k, seat, source ref, reason.
    return ("Z", _int(f[0], 0, 2**32 - 1), _int(f[1], 0, 2**32 - 1), _int(f[2], 0, 255), _int(f[3], 0, 65535), f[4])


# tag -> (field counts after the tag, constructor). A tag whose count is a one
# element tuple has exactly that many; a longer tuple allows the record's
# optional trailing fields (`M`'s `offer`).
RECORDS = {"D": (9, _decision), "S": (3, _sync), "E": (6, _end), "X": (4, _exception),
           "O": (3, _options), "P": (3, _projection), "B": (3, _botview), "U": (3, _view_bytes),
           "C": (3, _chars_hash), "F": (3, _chars_bytes),
           "M": ((8, 9), _pay), "R": ((5, 6, 7), _shuffle),
           "Y": (tuple(range(3, 11)), _pools), "L": (tuple(range(3, 11)), _zones),
           "G": (5, _given), "N": (9, _left_out), "T": (7, _taken_back),
           "J": (5, _worked_round), "Z": (5, _skipped)}


def parse_line(line):
    """One trace line (no newline) to a record tuple; ValueError when malformed."""
    if not line:
        raise ValueError("empty trace line")
    if line.startswith("# "):
        return ("#", _header(line[2:]))
    parts = line.split("\t")
    spec = RECORDS.get(parts[0])
    if spec is None:
        raise ValueError("unknown record tag")
    want = spec[0] if isinstance(spec[0], tuple) else (spec[0],)
    if len(parts) - 1 not in want:
        raise ValueError("wrong number of TSV fields")
    return spec[1](parts[1:])


def _find_owner(stream, tag, k, at_map, after=-1):
    for idx in range(len(stream) - 1, after, -1):
        r = stream[idx]
        if r[0] == tag and r[2] == k:
            return None if idx in at_map else idx
    return None


def _last_tag(stream, tag, k):
    for idx in range(len(stream) - 1, -1, -1):
        if stream[idx][0] == tag and stream[idx][2] == k:
            return idx
    return -1


def parse_trace(path, text=None):
    """Parse a trace file into {"header", "games": {g: game}}; ParseError names file:line."""
    if text is None:
        with open(path, encoding="utf-8") as fh:
            text = fh.read()
    lines = text.split("\n")
    if lines and lines[-1] == "":
        lines.pop()
    header, games, pending = None, {}, {}
    for no, raw in enumerate(lines, 1):
        try:
            rec = parse_line(raw.rstrip("\r"))
            if rec[0] == "#":
                if header is not None or no != 1:
                    raise ValueError("header must be the first line, once")
                header = rec[1]
                continue
            if header is None:
                raise ValueError("record before the header line")
        except ValueError as e:
            raise ParseError(f"{path}:{no}: {e}") from None
        game = games.setdefault(rec[1], {
            "stream": [], "O": {}, "P": {}, "U": {}, "O_at": {}, "P_at": {}, "U_at": {},
            "M": {}, "Y": {}, "L": {}, "R": [], "G": [], "N": [], "T": [], "J": [], "Z": [], "C": {}, "F": {}, "C_at": {}, "F_at": {}, "C_seq": [], "F_seq": [],
        })
        if rec[0] == "M":
            # Side data like O, P and U: the payment a leader made, never part of the pair stream.
            game["M"][(rec[2], rec[5])] = rec
            continue
        if rec[0] == "Y":
            # Side data: the seats' pools at the sync point of k, read only to name a field at a divergence.
            game["Y"][rec[2]] = rec[3]
            continue
        if rec[0] == "L":
            # Side data: the seats' hands and libraries at the sync point of k, read only to name what differs.
            game["L"][rec[2]] = rec[3]
            continue
        if rec[0] in ("R", "G", "N", "T", "J", "Z"):
            # Side data too: a shuffle the leader made after the deal, an object a payment gave up, a play left out
            # of an option list, a play taken back, or a fault worked round, in order.
            game[rec[0]].append(rec)
            continue
        pend, tag = pending.setdefault(rec[1], {}), rec[0]
        if tag in ("O", "P", "U", "C", "F"):
            k, payload, stream = rec[2], rec[3], game["stream"]
            game[tag][k] = payload
            if tag in ("C", "F"):
                # In file order too: a trace stripped of its S records (two engines) pairs them by (k, n).
                game[tag + "_seq"].append((k, payload))
            if tag in ("P", "C", "F"):
                # Side data of the S of the same k (`C` and `F`: its layer results, #5174).
                idx = _find_owner(stream, "S", k, game[tag + "_at"])
                if idx is not None:
                    game[tag + "_at"][idx] = payload
                else:
                    pend[(tag, k)] = payload
            elif tag == "O":
                idx = _find_owner(stream, "D", k, game["O_at"], after=_last_tag(stream, "B", k))
                if idx is not None:
                    game["O_at"][idx] = payload
                else:
                    pend[("O", k)] = payload
            else:
                b_idx = _find_owner(stream, "B", k, game["U_at"])
                if b_idx is not None:
                    game["U_at"][b_idx] = payload
                d_idx = _find_owner(stream, "D", k, game["U_at"], after=b_idx if b_idx is not None else -1)
                if d_idx is not None:
                    game["U_at"][d_idx] = payload
                else:
                    pend[("U", k)] = payload
        else:
            idx = len(game["stream"])
            game["stream"].append(rec)
            if tag == "S":
                for side in ("P", "C", "F"):
                    if (side, rec[2]) in pend:
                        game[side + "_at"][idx] = pend.pop((side, rec[2]))
            elif tag == "B" and ("U", rec[2]) in pend:
                # U before B: the B gets it too; it stays pending for the D at this k
                game["U_at"][idx] = pend[("U", rec[2])]
            elif tag == "D":
                if ("O", rec[2]) in pend:
                    game["O_at"][idx] = pend.pop(("O", rec[2]))
                if ("U", rec[2]) in pend:
                    game["U_at"][idx] = pend.pop(("U", rec[2]))
    if header is None:
        raise ParseError(f"{path}:1: no header line")
    return {"header": header, "games": games}


# ---------------------------------------------------------------- one pair, one game

def _side(game, tag, i, k):
    if not game:
        return None
    at = game.get(tag + "_at")
    if at is not None and i is not None:
        return at.get(i)
    return game.get(tag, {}).get(k)


def _rec_equal(ra, rb):
    if ra is not None and rb is not None and ra[0] == "E" and rb[0] == "E":
        return ra[:5] == rb[:5]
    return ra == rb


def _next_decision(game, i, k):
    """The first D record after stream index i with the same k, or None."""
    if not game or i is None:
        return None
    for r in game["stream"][i + 1:]:
        if r[0] == "D" and r[2] == k:
            return r
        if r[0] in ("B", "S", "E", "X"):
            return None
    return None


def _pair_field(tag, ra, rb, ga=None, gb=None, i=None):
    """Class and field text for the first differing records ra, rb (non-X)."""
    if ra is None or rb is None:
        return "terminal", "missing-end"
    if "E" in (ra[0], rb[0]) and ra[0] != rb[0]:
        return "terminal", "early-end"
    if ra[0] != rb[0]:
        return "sequence", "record"
    if tag == "E":
        names = ("game", "winner", "turns", "canonical")
        return "terminal", ",".join(n for n, x, y in zip(names, ra[1:5], rb[1:5]) if x != y)
    if ra[2] != rb[2]:
        return "sequence", "k"
    if tag == "S":
        return None
    if tag == "B":
        # A B is written before its D, so an asker that differs shows first as a view
        # difference. When the D that follows differs in seat, kind or purpose, that is
        # a sequence defect (CR 101.4a: who is asked), and it names the asker.
        da, db = _next_decision(ga, i, ra[2]), _next_decision(gb, i, rb[2])
        if da is not None and db is not None:
            seq = [n for n, x, y in zip(("seat", "kind", "purpose"), da[3:6], db[3:6]) if x != y]
            if seq:
                return "sequence", ",".join(seq)
        ua, ub = _side(ga, "U", i, ra[2]), _side(gb, "U", i, rb[2])
        if ua is None or ub is None:
            return "botview", "view_hash"
        return "botview", ",".join(view_fields(ua, ub)) or "bytes"
    seq = [n for n, x, y in zip(("seat", "kind", "purpose"), ra[3:6], rb[3:6]) if x != y]
    if seq:
        return "sequence", ",".join(seq)
    if ra[6] != rb[6] or ra[7] != rb[7]:
        return "options", "options_hash"
    return "policy", "chosen"


def _sync_class(ga, gb, ra, i):
    k = ra[2]
    if k == 0 and not any(r[0] == "S" for r in ga["stream"][:i]):
        return "start", "projection_hash"
    pa, pb = _side(ga, "P", i, k), _side(gb, "P", i, k)
    if pa is None or pb is None:
        return "projection", "projection_hash"
    names = projection_fields(pa, pb)
    if names and all(n in ("battlefield.tapped", "pool") for n in names):
        return "payment", ",".join(names)
    return "projection", ",".join(names) or "bytes"


def _pool_fields(ga, gb, k):
    """`seatN.pool` for each seat whose floating mana differs at k, from both sides' `Y` rows; [] when a side has none."""
    ya, yb = ga.get("Y", {}).get(k), gb.get("Y", {}).get(k)
    if ya is None or yb is None:
        return []
    return [f"seat{n}.pool" for n in range(max(len(ya), len(yb)))
            if (ya[n] if n < len(ya) else None) != (yb[n] if n < len(yb) else None)]


def _hidden_fields(ga, gb, k):
    """`seatN.hand` / `seatN.library` for each seat whose zone differs at k, from both sides' `L` rows; [] when a side has none."""
    la, lb = ga.get("L", {}).get(k), gb.get("L", {}).get(k)
    if la is None or lb is None:
        return []
    out = []
    for n in range(max(len(la), len(lb))):
        if n >= len(la) or n >= len(lb):
            out.append(f"seat{n}.hand")
            continue
        out += [f"seat{n}.{name}" for name, x, y in zip(("hand", "library"), la[n], lb[n]) if x != y]
    return out


def _walk(sa, sb, start=0):
    """Index of the first differing record of two streams at or after start, or None."""
    for i in range(start, max(len(sa), len(sb))):
        ra = sa[i] if i < len(sa) else None
        rb = sb[i] if i < len(sb) else None
        if not _rec_equal(ra, rb):
            return i
    return None


# Projection fields a game-over sync point does not compare (canon contract,
# "Projection"): once the game is over (CR 104.2a, 104.3a) where its objects
# went is engine bookkeeping. One engine stops at the loss; another applies the
# leaver's departure first (CR 800.4a: a card its "until" effect exiled comes
# back, an Aura it controlled goes to the graveyard), which no player decides.
GAME_OVER_ZONES = ("battlefield", "graveyard", "exile", "command", "stack")


def _game_over(proj):
    seats = [k[:-5] for k in proj if k.endswith(".lost")]
    lost = [s for s in seats if proj[s + ".lost"]]
    return bool(lost) and len(seats) - len(lost) <= 1


def _game_over_zones_only(ga, gb, ra, rb, i):
    """True when ra, rb are game-over S records whose projections differ only in object lists."""
    if ra is None or rb is None or ra[0] != "S" or rb[0] != "S" or ra[2] != rb[2]:
        return False
    pa, pb = _side(ga, "P", i, ra[2]), _side(gb, "P", i, rb[2])
    if pa is None or pb is None:
        return False
    try:
        fa, fb = _decode_projection(pa)[0], _decode_projection(pb)[0]
    except Exception:
        return False
    if not (_game_over(fa) and _game_over(fb)):
        return False
    names = _diff_projection(fa, fb)
    return bool(names) and all(n.split(".")[0] in GAME_OVER_ZONES for n in names)


def _exclusion(streams, limit):
    """Earliest (idx, reason, detail) for an excluding X at index <= limit (None: any) on either side,
    or None; detail is the X record's own text, which `known-classes.tsv` rows match.

    `X follow` is not an exclusion: it names the cause of a first difference and is read by
    `_follow` instead.
    """
    best = None
    for s in streams:
        for i, r in enumerate(s):
            if limit is not None and i > limit:
                break
            if r[0] != "X":
                continue
            reason = "refused" if r[3] == "error" and r[4].startswith("refused") else r[3]
            if reason not in EXCLUDE:
                continue
            if best is None or i < best[0]:
                best = (i, reason, r[4] if len(r) > 4 else "")
            break
    return best


def _at_i16_bound(games, i):
    """True when a bot view at stream index <= i on either side has a power or toughness at the bound."""
    for g in games:
        for at, payload in (g.get("U_at") or {}).items():
            if at > i:
                continue
            try:
                perms = _decode_view(payload)["perm"]
            except Exception:
                continue
            if any(p[0] in I16_BOUND or p[1] in I16_BOUND for p in perms):
                return True
    return _life_past_bound(games, i)


def _life_past_bound(games, i):
    """True when, on both sides, the same seat's life is at or under LIFE_BOUND in a projection
    or bot view at stream index <= i: damage from a power at the i16 bound (#3015, owner A31 a)."""
    seats = []
    for g in games:
        low = set()
        for key, decode in (("P_at", lambda b: _decode_projection(b)[0]),
                            ("U_at", lambda b: _decode_view(b)["projection"])):
            for at, payload in (g.get(key) or {}).items():
                if at > i:
                    continue
                try:
                    fields = decode(payload)
                except Exception:
                    continue
                low.update(k for k, v in fields.items() if k.endswith(".life") and v <= LIFE_BOUND)
        seats.append(low)
    return len(seats) == 2 and bool(seats[0] & seats[1])


def _follow(streams, limit):
    """Earliest (idx, side, record) for an `X follow` at index <= limit on either side, or None."""
    best = None
    for side, s in zip("ab", streams):
        for i, r in enumerate(s):
            if limit is not None and i > limit:
                break
            if r[0] == "X" and r[3] == "follow":
                if best is None or i < best[0]:
                    best = (i, side, r)
                break
    return best


def _decisions_before(stream, i):
    return sum(1 for r in stream[:i] if r[0] == "D")


def _total(*streams):
    return max([1] + [sum(1 for r in s if r[0] == "D") for s in streams])


def compare_game(ga, gb):
    """Result for one game and one engine pair: excluded, identical or the first divergence; `silent` counts each
    side's `G` records when there are any."""
    res = _compare(ga, gb)
    if ga.get("G") or gb.get("G"):
        res["silent"] = [len(ga["G"]), len(gb["G"])]
    if ga.get("N") or gb.get("N"):
        res["left_out"] = [_plays_left_out(ga), _plays_left_out(gb)]
    uses = collections.Counter(str(r[3]) for g in (ga, gb) for r in g.get("J", ()))
    if uses:
        res["worked_round"] = dict(sorted(uses.items()))
    pay = payment_at(ga, gb)
    if pay:
        res["payment_at"] = pay
    return _compare_left(res, ga, gb)


def payment_at(ga, gb):
    """The first payment, by `k`, for which the two sides used other sources (#6122): its `k`, seat, purpose and each side's
    steps and cost; None when all agree or a side wrote no `M`. The order of the steps and the mana each made do not count.
    A payment only one side wrote is not looked at: the other took the play back (`T`), or asked for nothing."""
    def by_play(game):
        out = {}
        for (k, _), r in sorted(game.get("M", {}).items()):
            out.setdefault((k, r[3], r[4]), []).append(r)
        return out

    a, b = by_play(ga), by_play(gb)
    for key in sorted(a.keys() & b.keys()):
        for ra, rb in zip(a[key], b[key]):
            sa, sb = (sorted(s.partition("/")[0] for s in r[6].split(",")) for r in (ra, rb))
            if sa != sb and "~unknown" not in sa + sb:
                return {"k": key[0], "seat": key[1], "purpose": key[2], "steps": [ra[6], rb[6]], "cost": [ra[7], rb[7]]}
    return None


def _compare_left(res, ga, gb):
    """`res` with `left_out_at_k` added when it diverged and either side left a play out at its decision `k`."""
    if res.get("status") == "diverged":
        at = [_plays_left_out(g, res["k"]) for g in (ga, gb)]
        if any(n for n, _ in at):
            res["left_out_at_k"] = at
    return res


def _plays_left_out(game, k=None):
    """The plays a side left out of its lists as unpayable, each once a turn, and how many of them a copy of its game
    could pay (class `left-out-payable`). The others are not shown to be payable, which is no proof that they are not."""
    found = {}
    for rec in game.get("N", ()):
        if k is not None and rec[2] != k:
            continue
        play = rec[3:9]
        found[play] = found.get(play, 0) or rec[9]
    return [len(found), sum(found.values())]


def _chars_walk(ga, gb, limit):
    """(stream index, left F, right F) of the first sync point whose `C` (layer results) hashes differ on the two
    sides, before index `limit` (None: no limit), or None. A sync point is read only when both sides wrote a `C`
    for it, and a game-over one is not (its object lists are not compared, `GAME_OVER_ZONES`). With no `C` owned
    by an `S` on both sides (a cross-engine pair: only gaussian writes `S`, and `matched.strip` drops it),
    `_chars_seq_walk` pairs them by k instead."""
    ca, cb = ga.get("C_at") or {}, gb.get("C_at") or {}
    if not (ca.keys() & cb.keys()):
        return _chars_seq_walk(ga, gb, limit)
    for i in sorted(ca.keys() & cb.keys()):
        if limit is not None and i >= limit:
            return None
        if ca[i] != cb[i] and not _game_over_chars(ga, gb, i):
            k = ga["stream"][i][2]
            return i, _side(ga, "F", i, k), _side(gb, "F", i, k)
    return None


def _seq(game, tag, end):
    """{(k, n): payload} of a side's `C` or `F` records: the n-th of that k in file order, below k `end`."""
    out, seen = {}, {}
    for k, payload in game.get(tag + "_seq") or ():
        n = seen[k] = seen.get(k, -1) + 1
        if end is None or k < end:
            out[(k, n)] = payload
    return out


def _chars_seq_walk(ga, gb, limit):
    """The S-less pairing of `_chars_walk`: a sync point is the n-th `C` of a k on each side (the game's start and
    each priority decision posed, before its `D`). One at a k of the game's last `E` count or more is its end,
    not compared (`GAME_OVER_ZONES`). The point belongs to the first stream record of its k or after: a `C` at the
    k of the first difference comes before it, so it wins."""
    sa = ga["stream"]
    ends = [r[4] for r in sa + gb["stream"] if r[0] == "E"]
    end = min(ends) if ends else None
    ca, cb = _seq(ga, "C", end), _seq(gb, "C", end)
    fa, fb = _seq(ga, "F", end), _seq(gb, "F", end)
    for key in sorted(ca.keys() & cb.keys()):
        if ca[key] == cb[key]:
            continue
        idx = next((j for j, r in enumerate(sa) if r[0] in ("D", "S") and r[2] >= key[0]),
                   next((j for j, r in enumerate(sa) if r[0] == "E"), len(sa)))
        if limit is not None and idx > limit:
            return None
        return idx, fa.get(key), fb.get(key)
    return None


def _game_over_chars(ga, gb, i):
    pa, pb = _side(ga, "P", i, ga["stream"][i][2]), _side(gb, "P", i, gb["stream"][i][2])
    try:
        return _game_over(_decode_projection(pa)[0]) and _game_over(_decode_projection(pb)[0])
    except Exception:
        return False


def _compare(ga, gb):
    sa, sb = ga["stream"], gb["stream"]
    i = _walk(sa, sb)
    while i is not None and _game_over_zones_only(
            ga, gb, sa[i] if i < len(sa) else None, sb[i] if i < len(sb) else None, i):
        i = _walk(sa, sb, i + 1)
    # D and S agree up to i, so a `C` that differs before it is a layer fault alone: class `chars`.
    ci = _chars_walk(ga, gb, i)
    if ci is not None:
        i, cfa, cfb = ci
    ex = _exclusion((sa, sb), i)
    if ex:
        return {"status": "excluded", "reason": ex[1], "detail": ex[2], "_idx": ex[0]}
    if i is None:
        return {"status": "identical", "depth": 1.0}
    if _at_i16_bound((ga, gb), i):
        return {"status": "excluded", "reason": "i16-bound", "_idx": i}
    fol = _follow((sa, sb), i)
    if fol is not None:
        idx, side, r = fol
        return {"status": "diverged", "class": "follow", "k": r[2], "field": "follow",
                "detail": f"{side}:{r[4]}",
                "depth": round(min(1.0, r[2] / _total(sa, sb)), 6), "_idx": idx}
    ra = sa[i] if i < len(sa) else None
    rb = sb[i] if i < len(sb) else None
    tag = (ra or rb)[0]
    found = _pair_field(tag, ra, rb, ga, gb, i)
    if ci is not None:
        cls, field = "chars", _chars_field(cfa, cfb)
    elif found is None:
        cls, field = _sync_class(ga, gb, ra, i)
    else:
        cls, field = found
    if tag == "E" or ra is None or rb is None:
        k = min(_decisions_before(sa, i), _decisions_before(sb, i)) if ra and rb else \
            _decisions_before(sa if ra else sb, i)
    else:
        k = ra[2]
    res = {"status": "diverged", "class": cls, "k": k, "field": field}
    if cls == "options":
        detail = _option_detail(ga, gb, ra, rb, i)
    elif cls == "policy":
        detail = _policy_detail(ga, gb, ra, rb, i)
    elif cls == "chars":
        detail = _chars_detail(cfa, cfb)
    else:
        detail = None
    pools = _pool_fields(ga, gb, k)
    if pools:
        detail = dict(detail or {}, pool=pools)
    hidden = _hidden_fields(ga, gb, k)
    if hidden:
        detail = dict(detail or {}, hidden=hidden)
    if detail:
        res["detail"] = detail
    res["depth"] = round(min(1.0, k / _total(sa, sb)), 6)
    res["_idx"] = i
    return res


def _chars_field(fa, fb):
    if fa is None or fb is None:
        return "chars_hash"
    return ",".join(chars_fields(fa, fb)) or "bytes"


def _chars_detail(fa, fb):
    return {"permanents": chars_detail(fa, fb)} if fa is not None and fb is not None else None


def _option_detail(ga, gb, ra, rb, i=None):
    oa, ob = _side(ga, "O", i, ra[2]), _side(gb, "O", i, rb[2])
    if oa is None or ob is None:
        return None
    return {"only_left": sorted(set(oa) - set(ob)), "only_right": sorted(set(ob) - set(oa))}


def _policy_detail(ga, gb, ra, rb, i=None):
    k = ra[2]
    oa, ob = _side(ga, "O", i, k), _side(gb, "O", i, k)
    ua, ub = _side(ga, "U", i, k), _side(gb, "U", i, k)
    if oa is None or ob is None or ua is None or ub is None:
        return None
    return {"repro": {
        "kind": ra[4],
        "purpose": ra[5],
        "options": ",".join(oa),
        "view_hex": ua.hex(),
        "left_chosen": ra[8],
        "right_chosen": rb[8],
    }}


# ---------------------------------------------------------------- aggregation

class Tally:
    """Counts for one pair (or all engines): games, exclusions, classes, first divergences."""

    def __init__(self):
        self.compared = 0
        self.identical = 0
        self.depths = []
        self.excluded = {}
        self.excluded_detail = {}
        self.classes = {}
        self.first = {}
        self.left_at_k = 0

    def add(self, game, res):
        if res["status"] == "excluded":
            reason, detail = res["reason"], res.get("detail", "")
            self.excluded[reason] = self.excluded.get(reason, 0) + 1
            by = self.excluded_detail.setdefault(reason, {})
            by[detail] = by.get(detail, 0) + 1
            return
        self.compared += 1
        self.depths.append(res["depth"])
        if res["status"] == "identical":
            self.identical += 1
            return
        if any(p for _, p in res.get("left_out_at_k", ())):
            self.left_at_k += 1
        cls = res["class"]
        self.classes[cls] = self.classes.get(cls, 0) + 1
        keep = self.first.setdefault(cls, [])
        if len(keep) < KEEP:
            row = {"game": game, "k": res["k"], "class": cls, "field": res["field"]}
            if "detail" in res:
                row["detail"] = res["detail"]
            keep.append(row)

    def out(self):
        n = self.compared
        return {
            "games_compared": n,
            "games_excluded": sum(self.excluded.values()),
            "excluded_by_reason": dict(sorted(self.excluded.items())),
            "excluded_by_detail": {r: dict(sorted(d.items()))
                                   for r, d in sorted(self.excluded_detail.items())},
            "identical": self.identical,
            "identical_rate": round(self.identical / n, 6) if n else None,
            "mean_agreement_depth": round(sum(self.depths) / n, 6) if n else None,
            "class_histogram": dict(sorted(self.classes.items())),
            "left_out_payable_at_divergence": self.left_at_k,
            "first_divergences": {c: self.first[c] for c in sorted(self.first)},
        }


def _stats(values):
    if not values:
        return None
    return {"mean": round(sum(values) / len(values), 6), "min": min(values), "max": max(values)}


def engine_stats(trace):
    ends = [r for g in trace["games"].values() for r in g["stream"] if r[0] == "E"]
    left = [_plays_left_out(g) for g in trace["games"].values()]
    used = collections.Counter(i for g in trace["games"].values() for i in {str(r[3]) for r in g["J"]})
    return {
        "header": trace["header"],
        "games": len(trace["games"]),
        "games_ended": len(ends),
        "canonical_per_game": _stats([r[4] for r in ends]),
        "native_per_game": _stats([r[5] for r in ends]),
        "elided_per_game": _stats([r[6] for r in ends]),
        "left_out": sum(n for n, _ in left),
        "left_out_payable": sum(n for _, n in left),
        "worked_round_games": dict(sorted(used.items())),
    }


def _perf_row(perf, engine):
    """The engine's per-game timing means from a perf-compare results.json, joined by label."""
    row = (perf.get("summary") or {}).get(engine)
    if not row:
        return None
    def mean(key):
        v = row.get(key)
        return v.get("mean") if isinstance(v, dict) else None
    return {"us_per_game": _div(mean("wall_ns_per_game"), 1000.0),
            "instructions_per_game": mean("instructions_per_game")}


def _div(a, b):
    return round(a / b, 6) if (a is not None and b) else None


def join_perf(stats, perf):
    for engine, st in stats.items():
        row = _perf_row(perf, engine)
        for per, key in (("canonical", "canonical_per_game"), ("native", "native_per_game")):
            mean = st[key]["mean"] if st[key] else None
            st[f"us_per_{per}_decision"] = _div(row and row["us_per_game"], mean)
            st[f"instructions_per_{per}_decision"] = _div(row and row["instructions_per_game"], mean)


def compare(traces, perf=None):
    """traces: {engine: parsed trace}. Returns the parity.json document."""
    names = sorted(traces)
    pairs = {}
    all_tally = Tally()
    per_game = {}
    games = sorted({g for t in traces.values() for g in t["games"]})
    for i, a in enumerate(names):
        for b in names[i + 1:]:
            tally = Tally()
            followed = "follow" in (traces[a]["header"].get("pay"), traces[b]["header"].get("pay"))
            for g in games:
                ga, gb = traces[a]["games"].get(g), traces[b]["games"].get(g)
                res = {"status": "excluded", "reason": "missing"} if ga is None or gb is None \
                    else compare_game(ga, gb)
                if res.get("class") == "payment" and followed:
                    # A payment difference in a followed pair is a driver defect: a follow failed
                    # earlier without a record (design §7).
                    res["field"] += " after-follow"
                per_game.setdefault(g, []).append((f"{a}~{b}", res))
                tally.add(g, res)
            pairs[f"{a}~{b}"] = tally.out()
    for g in games:
        all_tally.add(g, _all_engines(g, traces, names, per_game.get(g, [])))
    stats = {n: engine_stats(traces[n]) for n in names}
    if perf is not None:
        join_perf(stats, perf)
    return {"schema": SCHEMA, "engines": names, "pairs": pairs, "all": all_tally.out(),
            "per_engine": stats, "warnings": _warnings(traces)}


def _all_engines(g, traces, names, pair_results):
    """One result for a game across every engine given: earliest divergence or exclusion."""
    if len(names) < 2 or any(g not in traces[n]["games"] for n in names):
        return {"status": "excluded", "reason": "missing"}
    diverged = [(r["_idx"], key, r) for key, r in pair_results if r["status"] == "diverged"]
    excluded = [(r["_idx"], key, r) for key, r in pair_results if r["status"] == "excluded"]
    min_div = min(diverged, key=lambda t: (t[0], t[1])) if diverged else None
    min_exc = min(excluded, key=lambda t: (t[0], t[1])) if excluded else None
    if min_exc is not None and (min_div is None or min_exc[0] <= min_div[0]):
        return min_exc[2]
    return min_div[2] if min_div is not None else {"status": "identical", "depth": 1.0}


def _warnings(traces):
    out = []
    for key in ("policy", "view", "seats", "start"):
        vals = {n: t["header"][key] for n, t in traces.items()}
        if len(set(vals.values())) > 1:
            out.append(f"header {key} differs: " + ", ".join(f"{n}={v}" for n, v in sorted(vals.items())))
    for n, t in sorted(traces.items()):
        if t["header"]["view"] != "masked":
            out.append(f"{n}: view is {t['header']['view']} (parity runs use masked)")
    return out


# ---------------------------------------------------------------- report

def _pct(x):
    return "n/a" if x is None else f"{100.0 * x:.1f}%"


def _num(x, nd=2):
    return "n/a" if x is None else f"{x:.{nd}f}"


def _stat(s, field):
    return "n/a" if s is None else _num(s[field])


def report(doc):
    """Markdown section for the run report."""
    a = doc["all"]
    out = ["## Cross-engine parity", ""]
    out.append(f"All {len(doc['engines'])} engines ({', '.join(doc['engines'])}): "
               f"**{a['identical']}/{a['games_compared']}** games identical ({_pct(a['identical_rate'])}), "
               f"mean agreement depth {_num(a['mean_agreement_depth'], 3)}, "
               f"{a['games_excluded']} excluded.")
    out.append("")
    for w in doc.get("warnings", []):
        out.append(f"- Warning: {w}")
    if doc.get("warnings"):
        out.append("")
    left = [(name, e) for name, e in sorted(doc["per_engine"].items()) if e.get("left_out")]
    for name, e in left:
        out.append(f"- {name} left {e['left_out']} plays out of its lists as unpayable (each counted once a turn); a copy "
                   f"of its game could pay {e['left_out_payable']} of them (`left-out-payable`), the rest are not shown.")
    used = [(name, i, n) for name, e in sorted(doc["per_engine"].items()) for i, n in e.get("worked_round_games", {}).items()]
    for name, i, n in used:
        out.append(f"- {n} games of {name} used the workaround of #{i} (`J` records): they say nothing about that fault.")
    if left or used:
        out.append("")
    classes = list(CLASSES)
    rows = [("all engines", a)] + sorted(doc["pairs"].items())
    out.append("| Pair | Compared | Excluded | Identical | Rate | Mean depth | " + " | ".join(classes) + " |")
    out.append("|---|---|---|---|---|---|" + "---|" * len(classes))
    for name, p in rows:
        hist = p["class_histogram"]
        out.append(f"| {name} | {p['games_compared']} | {p['games_excluded']} | {p['identical']} | "
                   f"{_pct(p['identical_rate'])} | {_num(p['mean_agreement_depth'], 3)} | "
                   + " | ".join(str(hist.get(c, 0)) for c in classes) + " |")
    out.append("")
    out.append("| Pair | " + " | ".join(EXCLUDE) + " |")
    out.append("|---|" + "---|" * len(EXCLUDE))
    for name, p in rows:
        by = p["excluded_by_reason"]
        out.append(f"| {name} | " + " | ".join(str(by.get(c, 0)) for c in EXCLUDE) + " |")
    out.append("")
    out.append("| Engine | Canonical/game (mean, min, max) | Native/game | Elided/game | "
               "us/canonical | instr/canonical | us/native | instr/native |")
    out.append("|---|---|---|---|---|---|---|---|")
    for name in doc["engines"]:
        s = doc["per_engine"][name]
        cells = [f"{_stat(s[k], 'mean')}, {_stat(s[k], 'min')}, {_stat(s[k], 'max')}"
                 for k in ("canonical_per_game", "native_per_game", "elided_per_game")]
        perf = [_num(s.get(k)) for k in ("us_per_canonical_decision", "instructions_per_canonical_decision",
                                          "us_per_native_decision", "instructions_per_native_decision")]
        out.append(f"| {name} | " + " | ".join(cells + perf) + " |")
    out.append("")
    out.append("First divergences, all engines (game, k, field):")
    out.append("")
    out.append("| Class | First ten |")
    out.append("|---|---|")
    for cls in classes:
        rows_ = a["first_divergences"].get(cls, [])
        out.append(f"| {cls} | " + "; ".join(f"g{r['game']} k{r['k']} {r['field']}" for r in rows_) + " |")
    out.append("")
    return "\n".join(out)


# ---------------------------------------------------------------- command line

def _usage():
    print(__doc__.split("\n\n")[0], file=sys.stderr)
    return 2


def cmd_compare(argv):
    traces, perf_path, out_path = {}, None, None
    it = iter(argv)
    for arg in it:
        if arg == "--trace":
            label, eq, path = next(it, "").partition("=")
            if not eq or not label or not path:
                print("parity: --trace wants ENGINE=FILE", file=sys.stderr)
                return 2
            if label in traces:
                print(f"parity: engine {label} given twice", file=sys.stderr)
                return 2
            traces[label] = path
        elif arg == "--perf":
            perf_path = next(it, None)
        elif arg == "--out":
            out_path = next(it, None)
        else:
            return _usage()
    if not traces or not out_path:
        return _usage()
    try:
        parsed = {n: parse_trace(p) for n, p in traces.items()}
        perf = None
        if perf_path:
            with open(perf_path, encoding="utf-8") as fh:
                perf = json.load(fh)
    except (ParseError, OSError, ValueError) as e:
        print(f"parity: {e}", file=sys.stderr)
        return 2
    doc = compare(parsed, perf)
    try:
        with open(out_path, "w", encoding="utf-8") as fh:
            json.dump(doc, fh, indent=1, sort_keys=True)
            fh.write("\n")
    except OSError as e:
        print(f"parity: {e}", file=sys.stderr)
        return 2
    a = doc["all"]
    print(f"parity: {a['identical']}/{a['games_compared']} identical; wrote {out_path}")
    return 0


def cmd_report(argv):
    if len(argv) != 1:
        return _usage()
    try:
        with open(argv[0], encoding="utf-8") as fh:
            doc = json.load(fh)
    except (OSError, ValueError) as e:
        print(f"parity: {e}", file=sys.stderr)
        return 2
    print(report(doc))
    return 0


def main(argv):
    if not argv or argv[0] not in ("compare", "report"):
        return _usage()
    return (cmd_compare if argv[0] == "compare" else cmd_report)(argv[1:])


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
