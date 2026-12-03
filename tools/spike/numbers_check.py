#!/usr/bin/env python3
"""Doc numbers against the layout TOMLs (D8: a number has one home; W4-18).

Every size below is computed from docs/hld/layouts/*.toml, never typed here:

- store, `derived`, `Scratch` totals: the bars of store-map.toml; fork = store + derived;
  the four-seat margin = store-map's target - store;
- S: the store bar's `slots` region / slot.toml's size; the frame stack is 6 x S;
- frame sizes: the 04-frame-*.toml and 05-cast-frame.toml records, the Sba bars of
  09-sba-frame-map.toml, and 07-replace-frame.toml (drawn with k = 1);
- the turn plan: 04-turn-plan.toml.

The TOML totals must equal the size test (crates/gx-state/tests/layout_store.rs), and
04-stack-map.toml's target must be 6 x S. Then every statement a RULES pattern matches in
docs/ (reports and blog posts excepted: they are dated records; docs/bench/ is generated from
the bench JSON and checked by bench-pages) must name the computed
value. A line naming an earlier ledger (v1, "was", "from X to Y") is history and skipped.

  python3 tools/spike/numbers_check.py     # exit 1 on any mismatch; check.py runs it too
"""
import glob, os, re, sys, tomllib

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
LAY = "docs/hld/layouts"
SIZE_TEST = "crates/gx-state/tests/layout_store.rs"
HISTORY = re.compile(r"\bv1\b|ledger v1|[Vv]ersion 1|\bwas\b|\bfrom [\d,]+ (?:B )?to\b|raised from|\(it held|giving|\bv2 at S\b|\d to [\d,]+;|S/\d+ to S/\d+")
NUM = r"(\d{1,3}(?:,\d{3})+|\d+)"


def num(s):
    return int(s.replace(",", "").replace("_", ""))


def load(root, name):
    with open(os.path.join(root, LAY, name + ".toml"), "rb") as f:
        return tomllib.load(f)


def bars(root, name):
    return {b["label"]: b["regions"] for b in load(root, name)["map"]["bars"]}


def values(root=ROOT):
    """The computed sizes: name -> int, and frame kind -> (4 seats, 8 seats)."""
    sm = bars(root, "store-map")
    v = {}
    for key, label in [("store", "store"), ("derived", "derived"), ("scratch", "Scratch")]:
        for n in (4, 8):
            v[f"{key}{n}"] = sum(r["bytes"] for r in sm[f"{label}, {n} seats"])
    for n in (4, 8):
        v[f"fork{n}"] = v[f"store{n}"] + v[f"derived{n}"]
        slots = next(r["bytes"] for r in sm[f"store, {n} seats"] if r["name"] == "slots")
        v[f"S{n}"] = slots // load(root, "slot")["record"]["size"]
        v[f"stack{n}"] = 6 * v[f"S{n}"]
    v["margin4"] = load(root, "store-map")["map"]["target"] - v["store4"]
    v["turn_plan"] = load(root, "04-turn-plan")["record"]["size"]
    sba = bars(root, "09-sba-frame-map")
    fr = {}
    for kind, spec in [("Game", "04-frame-game"), ("Turn", "04-frame-turn"), ("Step", "04-frame-step"),
                       ("Priority", "04-frame-priority"), ("Resolve", "04-frame-resolve"),
                       ("Choose", "04-frame-choose"), ("Cast", "05-cast-frame"), ("Activate", "05-cast-frame")]:
        s = load(root, spec)["record"]["size"]
        fr[kind] = (s, s)
    fr["Sba"] = tuple(sum(r["bytes"] for r in sba[f"Sba, {n} seats"]) for n in (4, 8))
    # Replace: drawn at four seats with k = 1; its two E-bit sets (E = S/4) scale.
    rep = load(root, "07-replace-frame")["record"]["size"] - 16
    fr["Replace"] = (rep, rep + 2 * (v["S8"] - v["S4"]) // 32)
    return v, fr


def size_test(root, v):
    """The TOML totals against the size test's asserts."""
    out = []
    path = os.path.join(root, SIZE_TEST)
    if not os.path.exists(path):
        return [f"{SIZE_TEST}: missing"]
    text = open(path).read()
    names = {"Store": "store", "Derived": "derived", "Scratch": "scratch"}
    seen = 0
    for t, n, s, want in re.findall(r"assert_eq!\(size_of::<(Store|Derived|Scratch)<(4|8), (\d+)>>\(\),\s*([\d_]+)\)", text):
        seen += 1
        key = f"{names[t]}{n}"
        if num(want) != v[key]:
            out.append(f"{LAY}/store-map.toml: {t}<{n}> is {v[key]:,} B; {SIZE_TEST} pins {num(want):,}")
        if int(s) != v[f"S{n}"]:
            out.append(f"{LAY}/store-map.toml: S at {n} seats is {v[f'S{n}']:,}; {SIZE_TEST} uses {s}")
    if seen < 6:
        out.append(f"{SIZE_TEST}: found {seen} of the 6 store, derived and Scratch size asserts")
    target = load(root, "04-stack-map")["map"]["target"]
    if target != v["stack4"]:
        out.append(f"{LAY}/04-stack-map.toml: target {target:,}, the four-seat frame stack is 6 x S = {v['stack4']:,}")
    return out


def rules(v, fr):
    """(pattern, allowed values, what) triples; every number the pattern's groups catch must be allowed."""
    S = {v["S4"], v["S8"]}
    big = {v[k] for k in ("store4", "store8", "derived4", "derived8", "fork4", "fork8", "scratch4", "scratch8")}
    r = [
        (r"\bS = " + NUM + r"\b(?! ?x ?N|N)", S, "S"),
        (NUM + r" slots? at (?:four|up to 4) seats", {v["S4"]}, "S at four seats"),
        (r"\b" + NUM + r" at up to 4 seats", {v["S4"]}, "S at four seats"),
        (r"\b" + NUM + r" (?:slots )?at (?:eight seats|5 to 8)\b(?=[^|]*\bslot)", {v["S8"]}, "S at eight seats"),
        (r"\b" + NUM + r" x 64 = ", {v["S4"], v["S8"]}, "S"),
        (r"6 x S`? bytes[^.|]{0,20}?\(" + NUM + r" at four seats(?:, " + NUM + r" at eight)?", {v["stack4"], v["stack8"]}, "frame stack 6 x S"),
        (r"6 x S bytes, " + NUM + r" at four seats(?: and " + NUM + r" at eight)?", {v["stack4"], v["stack8"]}, "frame stack 6 x S"),
        (NUM + r"-byte turn plan", {v["turn_plan"]}, "turn plan"),
        (r"[Tt]urn plan[,:] " + NUM + r" bytes", {v["turn_plan"]}, "turn plan"),
        (r"\bstore(?: total)?(?: is|:)? " + NUM + r" B\b", {v["store4"], v["store8"]}, "store total"),
        (r"\b" + NUM + r" B (?:under|left|free)\b", {v["margin4"]}, "four-seat store margin"),
        (r"(?<!and )(?<!and `)`?derived`?(?: is|:)? " + NUM + r" B\b", {v["derived4"], v["derived8"]}, "derived total"),
        (r"`Scratch`(?: is|:)? " + NUM + r" B\b", {v["scratch4"], v["scratch8"]}, "Scratch total"),
        (r"\b[Ff]ork[^.|]{0,50}?\b(\d{1,3},\d{3}) B\b(?:[^.|]{0,30}?\b(\d{1,3},\d{3}) B\b)?", {v["fork4"], v["fork8"]}, "fork total"),
        (r"\b(?:stores?|buffer) (?:stays )?under (\d+) KB", None, "store under a KB figure"),
        (r"\bstore (?:target )?is (\d+) KB", None, "store KB figure"),
        (r"^\| (?:\*\*)?(?:store|`derived`|`Scratch`|fork \(store \+ `derived`\))(?:\*\*)? \| (?:\*\*)?" + NUM + r"(?:\*\*)? \| (?:\*\*)?" + NUM, big, "ledger total row"),
    ]
    for kind, (a, b) in fr.items():
        r.append((rf"`?{kind}`? frame(?: is |, |: | \(| of | ){NUM} (?:B|bytes)\b(?! per)", {a, b}, f"{kind} frame"))
        r.append((rf"`?{kind}`? frame, {NUM} bytes at four seats and {NUM} at eight", {a, b}, f"{kind} frame"))
    return r


def ledger_totals(root, v):
    """01's three ledger tables: the bold total row of each against the TOMLs."""
    out, sec = [], None
    path = os.path.join(root, "docs/hld/01-store-identity-zones.md")
    want = {"Store": ("store4", "store8"), "derived": ("derived4", "derived8"), "Scratch": ("scratch4", "scratch8")}
    for n, line in enumerate(open(path), 1):
        m = re.match(r"\*\*(Store|derived|Scratch)\*\*", line)
        if m:
            sec = m.group(1)
        m = re.match(r"\| \*\*total\*\* \|.*\*\*" + NUM + r"\*\* \| \*\*" + NUM + r"\*\*", line)
        if m and sec:
            for got, key in zip(m.groups(), want[sec]):
                if num(got) != v[key]:
                    out.append(f"docs/hld/01-store-identity-zones.md:{n}: {sec} total {got}, the layouts give {v[key]:,}")
            sec = None
    return out


def problems(root=ROOT):
    v, fr = values(root)
    out = size_test(root, v) + ledger_totals(root, v)
    rs = [(re.compile(p), ok, what) for p, ok, what in rules(v, fr)]
    files = sorted(glob.glob(os.path.join(root, "docs/**/*.md"), recursive=True))
    # docs/bench/ is written by tools/bench/page.py from the committed bench JSON, which only
    # the pins bot moves (after merge); bench-pages checks it against that JSON instead.
    files = [f for f in files if "/reports/" not in f and "/blog/" not in f and "/docs/bench/" not in f]
    files += sorted(glob.glob(os.path.join(root, LAY, "*.toml")))
    for path in files:
        rel = os.path.relpath(path, root)
        for n, line in enumerate(open(path), 1):
            if HISTORY.search(line):
                continue
            for rx, ok, what in rs:
                for m in rx.finditer(line):
                    for g in m.groups():
                        if g is None:
                            continue
                        x = num(g)
                        if ok is None:
                            bad = x * 1024 < v["store4"]
                            if bad:
                                out.append(f"{rel}:{n}: {what}: {g} KB is below the four-seat store ({v['store4']:,} B)")
                        elif x not in ok:
                            out.append(f"{rel}:{n}: {what}: {g}, the layouts give {', '.join(f'{y:,}' for y in sorted(ok))}")
    return out


def main():
    v, fr = values()
    ps = problems()
    print(f"numbers: store {v['store4']:,}/{v['store8']:,}, derived {v['derived4']:,}/{v['derived8']:,}, "
          f"Scratch {v['scratch4']:,}/{v['scratch8']:,}, S {v['S4']}/{v['S8']}, frames 6 x S; {len(ps)} problems")
    for p in ps:
        print("  " + p)
    sys.exit(1 if ps else 0)


if __name__ == "__main__":
    main()
