#!/usr/bin/env python3
"""Print what the reference engines do for a CR rule group or rule, with pinned links.

  python3 tools/spike/refs.py 613            # every id in group 613
  python3 tools/spike/refs.py 702.19         # one rule and its subrules
  python3 tools/spike/refs.py 613 --brief    # no CR text
  python3 tools/spike/refs.py --enums forge  # Forge ApiType/TriggerType/... with links
  python3 tools/spike/refs.py --stats 6      # per-group counts for chapter 6 (for charts)

CR text is printed for reading only. Never paste it into docs/.
"""
import json, os, sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
IDX = json.load(open(os.path.join(ROOT, ".spike/index.json")))
P = IDX["pins"]
R = IDX["rules"]
ORDER = IDX["order"]


def link(engine, path, line=None):
    base = f"{P[engine]['url']}/blob/{P[engine]['sha']}/{path}"
    return base + (f"#L{line}" if line else "")


def md(engine, path, line=None, label=None):
    label = label or (os.path.basename(path) + (f":{line}" if line else ""))
    return f"[{engine} `{label}`]({link(engine, path, line)})"


def gorge_ref(ref):
    path, _, sym = ref.partition("#")
    return f"[gorge `{os.path.basename(path)}{'#' + sym if sym else ''}`]({link('gorge', path)})"


FORGE_GAME = "forge-game/src/main/java/forge/game/"
XMAGE_KW = "Mage/src/main/java/mage/abilities/keyword/"


def show(rid, brief):
    r = R[rid]
    head = f"### {rid}" + (f" {r['title']}" if r.get("title") else "") + f"  ({r['kind']})"
    out = [head]
    if not brief and r.get("text"):
        out.append(f"CR (read only): {r['text']}")
    for g in r.get("gorge", []):
        refs = " ".join(gorge_ref(c) for c in g["code"][:6])
        tests = ", ".join(f"`{t}`" for t in g["tests"][:4])
        out.append(f"- gorge **{g['status']}** (row `{g['spec']}` in {g['file']}): {refs}" +
                   (f"; tests {tests}" if tests else "") + (f"; note: {g['notes']}" if g["notes"] not in ("", "-") else ""))
    if r.get("forge_keyword"):
        n, name, line = r["forge_keyword"]
        out.append(f"- Forge keyword `{n}`: {md('forge', FORGE_GAME + 'keyword/Keyword.java', line)}")
    if r.get("forge_api"):
        n, line = r["forge_api"]
        out.append(f"- Forge ApiType `{n}`: {md('forge', FORGE_GAME + 'ability/ApiType.java', line)}")
    if r.get("xmage_keyword"):
        cls = r["xmage_keyword"]
        out.append(f"- XMage class `{cls}`: {md('xmage', XMAGE_KW + cls + '.java')}")
    for eng in ("forge", "xmage", "phase"):
        cites = r.get(eng, [])
        if cites:
            n = r["cites"][eng]
            out.append(f"- {eng} cites it {n}x: " + ", ".join(md(eng, p, l) for p, l in cites))
    return "\n".join(out)


def stats(prefix):
    print("| group | title | ids | gorge rows | gorge follows | gorge partial | gorge deviates | gorge not-impl | gorge unknown | Forge cites | XMage cites | phase cites |")
    print("|---|---|---|---|---|---|---|---|---|---|---|---|")
    for gid in [x for x in ORDER if R[x]["kind"] == "group" and x.startswith(prefix)]:
        ids = [x for x in ORDER if x == gid or x.startswith(gid + ".")]
        st = [g["status"] for x in ids for g in R[x].get("gorge", [])[:1]]
        c = lambda s: sum(1 for v in st if v == s)
        cites = lambda e: sum(1 for x in ids if R[x].get(e))
        print(f"| {gid} | {R[gid]['title']} | {len(ids)} | {len(st)} | {c('follows')} | {c('partial')} | {c('deviates')} | {c('not-impl')} | {c('unknown')} | {cites('forge')} | {cites('xmage')} | {cites('phase')} |")


def enums(engine):
    if engine != "forge":
        sys.exit("only forge enums are indexed; XMage keyword classes: --enums xmage-keywords")
    files = {"api": "ability/ApiType.java", "trigger": "trigger/TriggerType.java",
             "replacement": "replacement/ReplacementType.java", "static": "staticability/StaticAbilityMode.java",
             "keyword": "keyword/Keyword.java"}
    for k, rel in files.items():
        print(f"## Forge {k} ({len(IDX['forge_enums'][k])})")
        for e in IDX["forge_enums"][k]:
            print(f"- `{e[0]}`" + (f" ({e[1]})" if k == "keyword" else "") + f" {link('forge', FORGE_GAME + rel, e[-1])}")


def main():
    a = sys.argv[1:]
    if not a:
        sys.exit(__doc__)
    if a[0] == "--stats":
        return stats(a[1] if len(a) > 1 else "")
    if a[0] == "--enums":
        if len(a) > 1 and a[1] == "xmage-keywords":
            for c in IDX["xmage_keywords"]:
                print(f"- `{c}` {link('xmage', XMAGE_KW + c + '.java')}")
            return
        return enums(a[1] if len(a) > 1 else "forge")
    brief = "--brief" in a
    q = a[0]
    ids = [x for x in ORDER if x == q or x.startswith(q + ".") or (len(q) > 3 and x.startswith(q) and not x[len(q):len(q) + 1].isdigit())]
    if not ids:
        sys.exit(f"no CR id {q} at the pin")
    print(f"<!-- refs for {q}: {len(ids)} ids; pins: CR {P['cr']['effective']}, gorge {P['gorge']['sha'][:10]}, "
          f"forge {P['forge']['sha'][:10]}, xmage {P['xmage']['sha'][:10]}, phase {P['phase']['sha'][:10]} -->")
    for rid in ids:
        print(show(rid, brief))
        print()


if __name__ == "__main__":
    main()
