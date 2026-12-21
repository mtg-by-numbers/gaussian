#!/usr/bin/env python3
"""Packs disagreements for a third-party judge, and reads the verdicts back.

    python3 tools/tla/rules/judge.py pack OUTDIR DISPUTES.jsonl --a A.tla --b B.tla [--swap]
    python3 tools/tla/rules/judge.py tally OUTDIR
    python3 tools/tla/rules/judge.py against OUTDIR a|b
    python3 tools/tla/rules/judge.py cut LISTS.jsonl REFUSED.jsonl OUT.jsonl

`pack` turns the classes `tlc.py cross` printed into the blind file a judge reads: the two
sides become X and Y (`--swap` makes A the Y side), and each refusing side's cited rules
carry that module's own statement of them. The key that says which side is which is written
beside OUTDIR, not in it. `tally` joins `verdicts.jsonl` with the key: verdicts against each
source. `cut` makes disputes out of what `tlc.py trace` refused (the list's source is side
A and allows; the module is side B). The judge's brief is tools/tla/rules/JUDGE.md.
"""

import argparse
import json
import re
import sys
from pathlib import Path


def rule_words(path):
    """Rule id -> the module's own statement of it (its `\\* @rule` comments)."""
    words = {}
    if not path or not Path(path).is_file():
        return words
    lines = Path(path).read_text(encoding="utf-8").splitlines()
    for n, line in enumerate(lines):
        m = re.match(r"^\\\* @rule ([^:]+):\s*(.*)$", line)
        if not m:
            continue
        text = [m.group(2).strip()]
        k = n + 1
        while k < len(lines) and lines[k].startswith("\\*") and "@rule" not in lines[k]:
            text.append(lines[k][2:].strip())
            k += 1
        is_check = k < len(lines) and lines[k].startswith("R_")
        for rid in m.group(1).split(","):
            rid = rid.strip()
            if is_check or rid not in words:
                words[rid] = " ".join(text)
    return words


def defining_rules():
    """Event kind -> the rule ids ALPHABET.md's table gives for it."""
    path = Path(__file__).resolve().parent / "ALPHABET.md"
    out = {}
    for line in path.read_text(encoding="utf-8").splitlines():
        m = re.match(r"^\| `(\w+)` \|.*\| CR ([^|]*)\|\s*$", line)
        if m:
            out[m.group(1)] = re.findall(r"\d{3}(?:\.\d+[a-z]?)?", m.group(2))
    return out


def side(rules, words):
    if not rules:
        return {"position": "allows"}
    return {"position": "refuses", "rules": rules, "says": {r: words.get(r, "") for r in rules}}


def cmd_pack(args):
    out = Path(args.outdir)
    out.mkdir(parents=True, exist_ok=True)
    wa, wb = rule_words(args.a), rule_words(args.b)
    defining = defining_rules()
    key = {"x": "b" if args.swap else "a", "y": "a" if args.swap else "b", "a": args.a, "b": args.b, "disputes": []}
    n = 0
    with open(out / "disputes.jsonl", "w", encoding="utf-8") as f:
        for path in args.disputes:
            for line in Path(path).read_text(encoding="utf-8").splitlines():
                if not line.strip():
                    continue
                d = json.loads(line)
                n += 1
                sa, sb = side(d.get("a_rules", []), wa), side(d.get("b_rules", []), wb)
                item = {"n": n, "after": d["after"], "event": d["event"],
                        "x": sb if args.swap else sa, "y": sa if args.swap else sb}
                if d.get("snap"):
                    item["snap"] = d["snap"]
                kinds = [e[0] for e in d["after"][1:]] + [d["event"][0]]
                item["see"] = sorted({r for k in kinds for r in defining.get(k, [])})
                f.write(json.dumps(item) + "\n")
                key["disputes"].append({"n": n, "id": d.get("id", ""), "event": d["event"],
                                        "a_rules": d.get("a_rules", []), "b_rules": d.get("b_rules", [])})
    Path(str(out) + ".key.json").write_text(json.dumps(key, indent=1), encoding="utf-8")
    print(f"judge\tpacked {n} disputes into {out}")


def position(snap, events):
    """The game as the events leave it, by plain bookkeeping (no rule is applied): who is still
    in, whose turn, the open step, the stack, the waiting abilities."""
    snap = json.loads(json.dumps(snap))
    seats = list(snap["order"])
    for k, p, o, x in (e[:4] for e in events):
        if k == "TurnBegin":
            snap["active"], snap["turn"] = p, snap.get("turn", 0) + 1
        elif k == "StepBegin":
            snap["step"] = x
        elif k == "StepEnd":
            snap["step"] = "none"
        elif k == "Put":
            snap["stack"].append({"o": o, "p": p})
            snap["waiting"] = [w for w in snap["waiting"] if w["o"] != o]
        elif k in ("Resolved", "Gone", "Undo"):
            snap["stack"] = [w for w in snap["stack"] if w["o"] != o]
        elif k == "Trig":
            snap["waiting"].append({"o": o, "p": p})
        elif k == "TrigDrop":
            snap["waiting"] = [w for w in snap["waiting"] if w["o"] != o]
        elif k == "Life" and p in seats:
            snap["life"][seats.index(p)] = o
        elif k == "Leaves" and p in seats:
            i = seats.index(p)
            seats.pop(i)
            for f in ("life", "poison", "cmdr"):
                snap[f].pop(i)
            if snap["active"] == p:
                snap["active"] = 0
    snap["order"], snap["prio"], snap["passed"] = seats, 0, []
    return snap


def cmd_cut(args):
    """One dispute per class of refusal (rules broken, kind, word): the shortest tail, cut at the
    last step that began before the refused event, with the position the list had reached there.
    Also writes the cuts as lists (OUT.lists.jsonl) so the same module can be run on them: a cut
    that the module no longer refuses lost something and must not go to a judge."""
    lists = {}
    for line in Path(args.lists).read_text(encoding="utf-8").splitlines():
        d = json.loads(line)
        lists[d["id"]] = d
    best = {}
    for line in Path(args.refused).read_text(encoding="utf-8").splitlines():
        r = json.loads(line)
        d = lists[r["id"]]
        ev = d["events"]
        at = next(j for j, e in enumerate(ev) if e[4] == r["row"] and e[:4] == r["event"][:4])
        cut = max([j for j in range(at) if ev[j][0] == "StepBegin"], default=0)
        key = (tuple(r["rules"]), r["event"][0], r["event"][3])
        if key not in best or at - cut < best[key][0]:
            best[key] = (at - cut, d, cut, at, r)
    count = {}
    for line in Path(args.refused).read_text(encoding="utf-8").splitlines():
        r = json.loads(line)
        key = (tuple(r["rules"]), r["event"][0], r["event"][3])
        count[key] = count.get(key, 0) + 1
    with open(args.out, "w", encoding="utf-8") as f, open(args.out + ".lists.jsonl", "w", encoding="utf-8") as g:
        for n, (key, (_, d, cut, at, r)) in enumerate(sorted(best.items()), 1):
            ev = d["events"]
            snap = position(d["snap"], ev[1:cut + 1])
            after = [["Start", 0, 1, ""]] + [e[:4] for e in ev[cut + 1:at]]
            f.write(json.dumps({"id": d["id"], "row": r["row"], "seen": count[key], "snap": snap, "after": after,
                                "event": r["event"][:4], "a_rules": [], "b_rules": r["rules"]}) + "\n")
            g.write(json.dumps({"id": f"cut {n}: {d['id']} row {r['row']}", "harness": "cut", "commit": d.get("commit", ""),
                                "snap": snap, "events": [e + [j] for j, e in enumerate(after + [r["event"][:4]])]}) + "\n")
    print(f"judge\tcut {len(best)} classes from {sum(count.values())} refusals into {args.out}")


def cmd_tally(args):
    out = Path(args.outdir)
    key = json.loads(Path(str(out) + ".key.json").read_text(encoding="utf-8"))
    tally = {"a": 0, "b": 0, "both": 0, "neither": 0, "alphabet": 0}
    rows = []
    for line in Path(out / "verdicts.jsonl").read_text(encoding="utf-8").splitlines():
        if not line.strip():
            continue
        v = json.loads(line)
        verdict = v["verdict"].lower()
        right = key[verdict] if verdict in ("x", "y") else verdict
        wrong = {"a": "b", "b": "a"}.get(right, right)
        tally[wrong] = tally.get(wrong, 0) + 1
        rows.append((v["n"], right, wrong, v.get("rule", ""), v.get("confidence", ""), v.get("why", "")))
    for n, right, wrong, rule, conf, why in rows:
        print(f"{n}\tright={right}\twrong={wrong}\t{rule}\t{conf}\t{why}")
    print(f"judge\t{len(rows)} verdicts\tagainst A ({Path(key['a']).stem}): {tally['a']}\t"
          f"against B ({Path(key['b']).stem}): {tally['b']}\tboth readings stand: {tally['both']}\t"
          f"neither: {tally['neither']}\talphabet: {tally['alphabet']}", file=sys.stderr)


def cmd_against(args):
    """The verdicts that went against one side (and the ones against both), as the file the
    repairer of that side's module reads: the situation, what the module does, what the judge
    found, the deciding rule and reason. Nothing of the other side's text is in it."""
    out = Path(args.outdir)
    key = json.loads(Path(str(out) + ".key.json").read_text(encoding="utf-8"))
    letter = "x" if key["x"] == args.side else "y"
    disputes = [json.loads(line) for line in Path(out / "disputes.jsonl").read_text(encoding="utf-8").splitlines() if line.strip()]
    verdicts = [json.loads(line) for line in Path(out / "verdicts.jsonl").read_text(encoding="utf-8").splitlines() if line.strip()]
    for d, v in zip(disputes, verdicts):
        verdict = v["verdict"].lower()
        if verdict not in ("x", "y", "neither") or verdict == letter:
            continue
        mine = d[letter]
        does = mine["position"] + (" citing " + ", ".join(mine["rules"]) if mine.get("rules") else "")
        if verdict == "neither":
            found = "both sources are wrong here: read the reason; your module's answer or its cited rule is wrong"
        else:
            found = "the rules " + ("refuse" if mine["position"] == "allows" else "allow") + " this event here"
        row = {"n": d["n"], "after": d["after"], "event": d["event"], "your_module": does, "verdict": found,
               "rule": v.get("rule", ""), "why": v.get("why", ""), "confidence": v.get("confidence", "")}
        if d.get("snap"):
            row["snap"] = d["snap"]
        print(json.dumps(row))


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    p = sub.add_parser("pack")
    p.add_argument("outdir")
    p.add_argument("disputes", nargs="+")
    p.add_argument("--a", required=True)
    p.add_argument("--b", required=True)
    p.add_argument("--swap", action="store_true")
    p.set_defaults(fn=cmd_pack)
    p = sub.add_parser("cut")
    p.add_argument("lists")
    p.add_argument("refused")
    p.add_argument("out")
    p.set_defaults(fn=cmd_cut)
    p = sub.add_parser("against")
    p.add_argument("outdir")
    p.add_argument("side", choices=["a", "b"])
    p.set_defaults(fn=cmd_against)
    p = sub.add_parser("tally")
    p.add_argument("outdir")
    p.set_defaults(fn=cmd_tally)
    args = ap.parse_args()
    args.fn(args)


if __name__ == "__main__":
    main()
