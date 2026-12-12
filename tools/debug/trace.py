"""trace.py: read two parity traces and say where they first differ.

    python3 -I tools/debug/trace.py diff A.tsv B.tsv [--game G] [--after N] [--json]
    python3 -I tools/debug/trace.py choices A.tsv --game G [--first K] [--last K]
    python3 -I tools/debug/trace.py board A.tsv --game G [--k K]

`diff` prints, per game (or the one named), the first differing record, the decision
before it (the choice both sides had made), the options only one side lists (when both
traces carry `O` records) and the board at the last sync point before the difference;
`--after N` adds the next N decisions of both sides. A game that a trace stopped on purpose
(an `X` record) is `excluded`, with the side, the reason and the decision it stopped at.
`choices` lists the decisions of one trace, a line each, with every option.
`board` prints the board of one trace at a decision. It reads files only and never runs an
engine; the reader and the decoders are those of tools/xengine/parity (parity.py,
botview_diff.py), so a format change lands in one place. Cards are shown as the
canonical refs the trace holds (4 hex digits); a trace holds no names.
Design: docs/hld/27-decision-api.md; issue #4290 (step 1).
"""
import argparse
import json
import os
import re
import sys

_HERE = os.path.dirname(os.path.abspath(__file__))
_PARITY = os.path.join(_HERE, "..", "xengine", "parity")
if _PARITY not in sys.path:
    sys.path.insert(0, _PARITY)

import parity  # noqa: E402  (path set above)
from botview_diff import BF_FIELDS  # noqa: E402


# Records that say how a game went, never a kind of record one engine does not write.
OUTCOMES = frozenset("XE")
_CANON = os.path.join(_HERE, "..", "..", "crates", "gx-oracle", "src", "canon.rs")


def _ref(x):
    return f"{x:04x}"


def _canon_names(module):
    """{value: name} of the u8 constants in one `pub mod` of canon.rs; {} when it is not there."""
    try:
        with open(_CANON, encoding="utf-8") as fh:
            body = re.search(rf"pub mod {module} \{{(.*?)\n\}}", fh.read(), re.S)
    except OSError:
        return {}
    found = re.findall(r"pub const (\w+): u8 = (\w+);", body.group(1)) if body else []
    return {int(v, 0): n for n, v in found}


ACTS, KINDS = _canon_names("act"), _canon_names("kind")


def code_text(code):
    """A canonical action code (16 hex digits) as `NAME a=REF b=REF x=N flags=F`, zero fields left
    out (a `b` of 0 is seat 0 where the act names a recipient, so it stays)."""
    v = int(code, 16)
    act, a, b, x, flags = v >> 56, v >> 40 & 0xFFFF, v >> 24 & 0xFFFF, v >> 8 & 0xFFFF, v & 0xFF
    name = ACTS.get(act, f"{act:02x}")
    parts = [name]
    parts += [f"a={_ref(a)}"] if a else []
    parts += [f"b={_ref(b)}"] if b or name in ("TARGET", "ASSIGN", "ATTACK") else []
    parts += [f"x={x}"] if x else []
    parts += [f"flags={flags:02x}"] if flags else []
    return " ".join(parts)


def _projection_at(game, idx, k):
    """The last decoded projection at or before stream index idx (S payload, else a bot view)."""
    best = None
    for at, payload in (game.get("P_at") or {}).items():
        if at <= idx and (best is None or at > best[0]):
            best = (at, payload, "P")
    for at, payload in (game.get("U_at") or {}).items():
        if at <= idx and (best is None or at > best[0]):
            best = (at, payload, "U")
    if best is None:
        return None
    try:
        if best[2] == "P":
            return parity._decode_projection(best[1])[0]
        return parity._decode_view(best[1])["projection"]
    except Exception:
        return None


def board(proj):
    """A decoded projection as a JSON-ready dict: turn, step, seats, zones, battlefield."""
    seats = {}
    for key, val in proj.items():
        if key.startswith("seat"):
            seat, _, name = key.partition(".")
            seats.setdefault(seat, {})[name] = val if not isinstance(val, tuple) else list(val)
    bf = [{n: _ref(v) if n in ("ref", "attached_to") else v for n, v in zip(BF_FIELDS, e)}
          for e in proj["battlefield"]]
    return {
        "turn": proj["turn"], "step": proj["step"], "active": proj["active"],
        "priority": proj["priority"], "seats": seats,
        "graveyard": [_ref(r) for r in proj["graveyard"]],
        "exile": [_ref(r) for r in proj["exile"]],
        "command": [_ref(r) for r in proj["command"]],
        "stack": [_ref(r) for r in proj["stack"]],
        "battlefield": bf,
    }


def _decision(rec):
    if rec is None or rec[0] != "D":
        return None
    return {"k": rec[2], "seat": rec[3], "kind": rec[4], "purpose": rec[5],
            "n_options": rec[6], "options_hash": rec[7], "chosen": rec[8],
            "chosen_code": rec[9]}


def _choice_before(stream, idx):
    """The last decision strictly before stream index idx, or None."""
    for i in range(min(idx, len(stream)) - 1, -1, -1):
        if stream[i][0] == "D":
            return _decision(stream[i])
    return None


def _rec_text(rec):
    return None if rec is None else "\t".join(str(f) for f in rec)


def kinds(trace):
    """The record kinds a trace carries anywhere: stream kinds and the side data kinds."""
    out = set()
    for g in trace["games"].values():
        out.update(r[0] for r in g["stream"])
        out.update(t for t in ("O", "P", "U", "M", "R") if g.get(t))
    return out


def _restrict(game, drop):
    """(game without the stream kinds in drop, for each new stream index the original one).

    A kind one trace never writes cannot be compared, so its records leave the pair stream
    (the side data keyed to a kept record moves with it); parity.py has no such rule because
    its traces both carry S.
    """
    keep = [i for i, r in enumerate(game["stream"]) if r[0] not in drop]
    new = {i: n for n, i in enumerate(keep)}
    out = dict(game, stream=[game["stream"][i] for i in keep])
    for key in ("P_at", "O_at", "U_at"):
        out[key] = {new[at]: v for at, v in game[key].items() if at in new}
    return out, keep


def diff_game(ga, gb, drop=frozenset(), after=0):
    """One game: {"status": "identical"|"diverged"|"excluded", ...} with the context of the first
    difference, or where and why a trace stopped.

    drop: record kinds only one trace carries; they are left out of the comparison.
    after: how many decisions of each side to add, from the first difference on.
    """
    oa, ob = ga, gb
    if drop:
        ga, ka = _restrict(oa, drop)
        gb, kb = _restrict(ob, drop)
    else:
        ka, kb = None, None
    res = parity.compare_game(ga, gb)
    sa, sb = ga["stream"], gb["stream"]
    if res["status"] == "excluded":
        return _excluded(res, sa, sb)
    if res["status"] != "diverged":
        return {"status": res["status"]}
    idx = res["_idx"]
    out = {
        "status": "diverged", "class": res["class"], "field": res["field"], "k": res["k"],
        "index": idx,
        "left": _rec_text(sa[idx] if idx < len(sa) else None),
        "right": _rec_text(sb[idx] if idx < len(sb) else None),
        "choice_before": {"left": _choice_before(sa, idx), "right": _choice_before(sb, idx)},
    }
    detail = res.get("detail")
    if isinstance(detail, dict) and "only_left" in detail:
        out["only_left"], out["only_right"] = detail["only_left"], detail["only_right"]
    elif isinstance(detail, str):
        out["detail"] = detail
    for side, g, keep in (("left", oa, ka), ("right", ob, kb)):
        at = idx if keep is None else (keep[idx] if idx < len(keep) else len(g["stream"]))
        proj = _projection_at(g, at, res["k"])
        if proj is not None:
            out.setdefault("board", {})[side] = board(proj)
    if after:
        out["after"] = {side: choices(g, res["k"], res["k"] + after - 1)
                        for side, g in (("left", oa), ("right", ob))}
    return out


def _excluded(res, sa, sb):
    """An excluded game: the reason, and the side and decision of the `X` record when one names it."""
    out = {"status": "excluded", "reason": res["reason"]}
    for side, s in (("left", sa), ("right", sb)):
        rec = s[res["_idx"]] if res["_idx"] < len(s) else None
        if rec is not None and rec[0] == "X":
            out.update(side=side, k=rec[2], detail=rec[4])
            break
    return out


def choices(game, first=0, last=None):
    """The decisions first..last of one game, each with its options when the trace has them."""
    out = []
    for i, rec in enumerate(game["stream"]):
        if rec[0] == "D" and rec[2] >= first and (last is None or rec[2] <= last):
            out.append(dict(_decision(rec), options=game["O_at"].get(i)))
    return out


def one_sided(ta, tb):
    """(kinds only ta carries, kinds only tb carries); an outcome record is never one of them."""
    ka, kb = kinds(ta) - OUTCOMES, kinds(tb) - OUTCOMES
    return sorted(ka - kb), sorted(kb - ka)


def diff_traces(ta, tb, game=None, after=0):
    """{game: diff_game} over the games both traces hold (or the one named).

    Kinds only one trace carries anywhere are left out of every comparison.
    """
    ids = sorted(set(ta["games"]) & set(tb["games"]))
    if game is not None:
        ids = [g for g in ids if g == game]
    drop = frozenset(k for side in one_sided(ta, tb) for k in side)
    return {g: diff_game(ta["games"][g], tb["games"][g], drop, after) for g in ids}


def header_line(ta, tb):
    """The one line naming the kinds left out, or "" when both carry the same kinds."""
    only_a, only_b = one_sided(ta, tb)
    if not (only_a or only_b):
        return ""
    return (f"kinds left out of the comparison: only left carries {' '.join(only_a) or '-'}; "
            f"only right carries {' '.join(only_b) or '-'}")


def board_at(trace, game, k=None):
    """The board of one game at decision k (the last one when None), or None without a state."""
    g = trace["games"].get(game)
    if g is None:
        return None
    stream = g["stream"]
    idx = len(stream) - 1
    if k is not None:
        hits = [i for i, r in enumerate(stream) if r[0] == "D" and r[2] == k]
        if not hits:
            return None
        idx = hits[0]
    proj = _projection_at(g, idx, k)
    return None if proj is None else board(proj)


def _fmt_board(b, indent="    "):
    lines = [f"{indent}turn {b['turn']} step {b['step']} active {b['active']} priority {b['priority']}"]
    for name, s in sorted(b["seats"].items()):
        lines.append(f"{indent}{name}: life {s['life']} hand {s['hand']} library {s['library']}"
                     f"{' LOST' if s['lost'] else ''}")
    for zone in ("graveyard", "exile", "command", "stack"):
        if b[zone]:
            lines.append(f"{indent}{zone}: {' '.join(b[zone])}")
    for e in b["battlefield"]:
        flags = " tapped" if e["tapped"] else ""
        lines.append(f"{indent}bf {e['ref']} ctl {e['controller']}{flags} dmg {e['damage']}")
    return lines


def _fmt_choice(c):
    if c is None:
        return "none"
    return (f"k={c['k']} seat={c['seat']} kind={c['kind']} purpose={c['purpose']} "
            f"options={c['n_options']} chosen={c['chosen']} ({code_text(c['chosen_code'])})")


def _fmt_decision(c):
    """One decision a line: what was chosen, then every option."""
    opts = c["options"]
    listed = (f"{c['n_options']} options, not recorded" if opts is None
              else " | ".join(code_text(o) for o in opts))
    return (f"k={c['k']} seat={c['seat']} {KINDS.get(c['kind'], c['kind'])} "
            f"=> {code_text(c['chosen_code'])}   [{listed}]")


def format_diff(results):
    lines = []
    for g, r in results.items():
        if r["status"] != "diverged":
            where = f" at k={r['k']}, {r['side']}: {r['detail']}" if "side" in r else ""
            lines.append(f"game {g}: {r['status']}" + (f" ({r['reason']})" if "reason" in r else "") + where)
            continue
        lines.append(f"game {g}: {r['class']} ({r['field']}) at k={r['k']}, record {r['index']}")
        lines.append(f"  left : {r['left']}")
        lines.append(f"  right: {r['right']}")
        lines.append(f"  choice before, left : {_fmt_choice(r['choice_before']['left'])}")
        lines.append(f"  choice before, right: {_fmt_choice(r['choice_before']['right'])}")
        if "detail" in r:
            lines.append(f"  detail: {r['detail']}")
        if "only_left" in r:
            for side, key in (("left ", "only_left"), ("right", "only_right")):
                lines.append(f"  only {side} lists: {' | '.join(code_text(c) for c in r[key]) or '-'}")
        for side, b in r.get("board", {}).items():
            lines.append(f"  board ({side}):")
            lines.extend(_fmt_board(b))
        for side, ds in r.get("after", {}).items():
            lines.append(f"  from there on ({side}):")
            lines.extend("    " + _fmt_decision(c) for c in ds)
    return "\n".join(lines)


def main(argv=None):
    ap = argparse.ArgumentParser(prog="trace.py", description=__doc__.split("\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    d = sub.add_parser("diff", help="first difference of two traces")
    d.add_argument("left")
    d.add_argument("right")
    d.add_argument("--game", type=int)
    d.add_argument("--after", type=int, default=0, metavar="N")
    d.add_argument("--json", action="store_true")
    c = sub.add_parser("choices", help="the decisions of one trace, a line each")
    c.add_argument("trace")
    c.add_argument("--game", type=int, required=True)
    c.add_argument("--first", type=int, default=0)
    c.add_argument("--last", type=int)
    b = sub.add_parser("board", help="the board of one trace at a decision")
    b.add_argument("trace")
    b.add_argument("--game", type=int, required=True)
    b.add_argument("--k", type=int)
    b.add_argument("--json", action="store_true")
    args = ap.parse_args(argv)
    try:
        if args.cmd == "diff":
            ta, tb = parity.parse_trace(args.left), parity.parse_trace(args.right)
            res = diff_traces(ta, tb, args.game, args.after)
            if not res:
                print("no game in common", file=sys.stderr)
                return 2
            if args.json:
                only_a, only_b = one_sided(ta, tb)
                print(json.dumps({"left_only_kinds": only_a, "right_only_kinds": only_b,
                                  "games": {str(g): r for g, r in res.items()}}, sort_keys=True, indent=1))
            else:
                head = header_line(ta, tb)
                print((head + "\n" if head else "") + format_diff(res))
            return 0
        if args.cmd == "choices":
            game = parity.parse_trace(args.trace)["games"].get(args.game)
            rows = choices(game, args.first, args.last) if game else []
            print("\n".join(map(_fmt_decision, rows)) or "no decision there")
            return 0 if rows else 2
        bd = board_at(parity.parse_trace(args.trace), args.game, args.k)
        if bd is None:
            print("no state recorded there", file=sys.stderr)
            return 2
        print(json.dumps(bd, sort_keys=True, indent=1) if args.json else "\n".join(_fmt_board(bd, "")))
        return 0
    except (parity.ParseError, OSError) as e:
        print(e, file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
