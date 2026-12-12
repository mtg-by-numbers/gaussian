"""trace.py: read two parity traces and say where they first differ.

    python3 -I tools/debug/trace.py diff A.tsv B.tsv [--game G] [--json]
    python3 -I tools/debug/trace.py board A.tsv --game G [--k K]

`diff` prints, per game (or the one named), the first differing record, the decision
before it (the choice both sides had made), the options only one side lists (when both
traces carry `O` records) and the board at the last sync point before the difference.
`board` prints the board of one trace at a decision. It reads files only and never runs an
engine; the reader and the decoders are those of tools/xengine/parity (parity.py,
botview_diff.py), so a format change lands in one place. Cards are shown as the
canonical refs the trace holds (4 hex digits); a trace holds no names.
Design: docs/hld/27-decision-api.md; issue #4290 (step 1).
"""
import argparse
import json
import os
import sys

_HERE = os.path.dirname(os.path.abspath(__file__))
_PARITY = os.path.join(_HERE, "..", "xengine", "parity")
if _PARITY not in sys.path:
    sys.path.insert(0, _PARITY)

import parity  # noqa: E402  (path set above)
from botview_diff import BF_FIELDS  # noqa: E402


def _ref(x):
    return f"{x:04x}"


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
            "n_options": rec[6], "options_hash": rec[7], "chosen": rec[8]}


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


def diff_game(ga, gb, drop=frozenset()):
    """One game: {"status": "identical"|"diverged", ...} with the context of the first difference.

    drop: record kinds only one trace carries; they are left out of the comparison.
    """
    oa, ob = ga, gb
    if drop:
        ga, ka = _restrict(oa, drop)
        gb, kb = _restrict(ob, drop)
    else:
        ka, kb = None, None
    res = parity.compare_game(ga, gb)
    if res["status"] != "diverged":
        return {"status": res["status"], **({"reason": res["reason"]} if "reason" in res else {})}
    idx = res["_idx"]
    sa, sb = ga["stream"], gb["stream"]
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
    return out


def one_sided(ta, tb):
    """(kinds only ta carries, kinds only tb carries)."""
    ka, kb = kinds(ta), kinds(tb)
    return sorted(ka - kb), sorted(kb - ka)


def diff_traces(ta, tb, game=None):
    """{game: diff_game} over the games both traces hold (or the one named).

    Kinds only one trace carries anywhere are left out of every comparison.
    """
    ids = sorted(set(ta["games"]) & set(tb["games"]))
    if game is not None:
        ids = [g for g in ids if g == game]
    drop = frozenset(k for side in one_sided(ta, tb) for k in side)
    return {g: diff_game(ta["games"][g], tb["games"][g], drop) for g in ids}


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
            f"options={c['n_options']} chosen={c['chosen']}")


def format_diff(results):
    lines = []
    for g, r in results.items():
        if r["status"] != "diverged":
            lines.append(f"game {g}: {r['status']}" + (f" ({r['reason']})" if "reason" in r else ""))
            continue
        lines.append(f"game {g}: {r['class']} ({r['field']}) at k={r['k']}, record {r['index']}")
        lines.append(f"  left : {r['left']}")
        lines.append(f"  right: {r['right']}")
        lines.append(f"  choice before, left : {_fmt_choice(r['choice_before']['left'])}")
        lines.append(f"  choice before, right: {_fmt_choice(r['choice_before']['right'])}")
        if "detail" in r:
            lines.append(f"  detail: {r['detail']}")
        if "only_left" in r:
            lines.append(f"  only left lists : {' '.join(r['only_left']) or '-'}")
            lines.append(f"  only right lists: {' '.join(r['only_right']) or '-'}")
        for side, b in r.get("board", {}).items():
            lines.append(f"  board ({side}):")
            lines.extend(_fmt_board(b))
    return "\n".join(lines)


def main(argv=None):
    ap = argparse.ArgumentParser(prog="trace.py", description=__doc__.split("\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    d = sub.add_parser("diff", help="first difference of two traces")
    d.add_argument("left")
    d.add_argument("right")
    d.add_argument("--game", type=int)
    d.add_argument("--json", action="store_true")
    b = sub.add_parser("board", help="the board of one trace at a decision")
    b.add_argument("trace")
    b.add_argument("--game", type=int, required=True)
    b.add_argument("--k", type=int)
    b.add_argument("--json", action="store_true")
    args = ap.parse_args(argv)
    try:
        if args.cmd == "diff":
            ta, tb = parity.parse_trace(args.left), parity.parse_trace(args.right)
            res = diff_traces(ta, tb, args.game)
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
