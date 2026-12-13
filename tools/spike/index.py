#!/usr/bin/env python3
"""Build the spike's rule index: every CR rule id at the pin, with the places
gorge, Forge, XMage and phase.rs handle it.

Output: .spike/index.json (gitignored; regenerate, never commit) and
tools/spike/cr-ids.txt (committed: the rule ids at the pin, in order, no text),
which check.py reads so the gate runs where no CR text is present.
Inputs are local checkouts named in tools/spike/pins.toml (paths there are
local config; the shas are the pins every reference in docs/ is written against).
CR text is read for authoring only; no rules text is written into docs/.
"""
import collections, json, os, re, subprocess, tomllib

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
OUT = os.path.join(ROOT, ".spike")
ID_RE = re.compile(r"\b([1-9]\d{2}\.\d+[a-z]?)\b")


def load_pins():
    pins = tomllib.load(open(os.path.join(ROOT, "tools/spike/pins.toml"), "rb"))
    local = os.path.join(ROOT, "tools/spike/pins.local.toml")
    if os.path.exists(local):
        for k, v in tomllib.load(open(local, "rb")).items():
            pins.setdefault(k, {}).update(v)
    for k, v in pins.items():
        if "path" in v:
            v["path"] = os.path.expanduser(v["path"])
    return pins


def rule_line(line):
    """(id, text) of a rule line, or None. The full stop after the number is optional
    for every shape (`606.5 text` as well as `606.5. text` and `606.5a text`)."""
    m = re.match(r"^(\d{3}\.\d+[a-z]?)\.? (.*)$", line)
    return (m.group(1), m.group(2).strip()) if m else None


def parse_cr(path):
    t = open(path, encoding="utf-8-sig").read().replace("\r", "")
    starts = [m.start() for m in re.finditer(r"^1\. Game Concepts", t, re.M)]
    gloss = [m.start() for m in re.finditer(r"^Glossary\s*$", t, re.M)]
    body = t[starts[1]:gloss[1]]
    rules, order = {}, []
    for line in body.split("\n"):
        m = re.match(r"^(\d{3})\. (.+)$", line)
        if m:
            rid = m.group(1)
            rules[rid] = {"id": rid, "kind": "group", "title": m.group(2).strip(), "text": ""}
            order.append(rid)
            continue
        m = rule_line(line)
        if m:
            rid, txt = m
            kind = "subrule" if rid[-1].isalpha() else "rule"
            r = {"id": rid, "kind": kind, "group": rid[:3], "text": txt}
            if kind == "rule" and len(txt) < 60 and not txt.endswith("."):
                r["title"] = txt
            rules[rid] = r
            order.append(rid)
            continue
        if order and line.startswith("Example:"):
            rules[order[-1]]["examples"] = rules[order[-1]].get("examples", 0) + 1
    glossary = t[gloss[1]:].split("\n")
    return rules, order, glossary


def expand(spec, order, pos):
    """gorge row spec -> ids: '601.2a', '100.2-100.3', '702.1a,d', '702.1a, 702.1b'."""
    out = []
    for part in re.split(r",\s*(?=\d{3}\.)", spec.strip()):
        part = part.strip()
        if "-" in part:
            a, b = [x.strip() for x in part.split("-", 1)]
            if b and not b[0].isdigit():
                b = a.rstrip("abcdefghijkmnpqrstuvwxyz") + b
            if a in pos and b in pos:
                out += order[pos[a]:pos[b] + 1]
            continue
        m = re.match(r"^(\d{3}\.\d+)([a-z](?:,[a-z])+)$", part)
        if m:
            out += [m.group(1) + c for c in m.group(2).split(",") if m.group(1) + c in pos]
        elif part in pos:
            out.append(part)
    return out


def gorge_rows(cov_dir, order, pos):
    res = collections.defaultdict(list)
    for fn in sorted(os.listdir(cov_dir)):
        if not fn.endswith(".md") or fn == "README.md":
            continue
        for line in open(os.path.join(cov_dir, fn)):
            if not line.startswith("| ") or line.startswith(("| rule", "|---")):
                continue
            cells = [c.strip() for c in line.strip().strip("|").split(" | ")]
            if len(cells) < 5:
                continue
            row = {"status": cells[1], "code": re.findall(r"`([^`]+)`", cells[2]),
                   "tests": re.findall(r"`([^`]+)`", cells[3]), "notes": " | ".join(cells[4:]),
                   "file": fn, "spec": cells[0]}
            for rid in expand(cells[0], order, pos):
                res[rid].append(row)
    return res


def grep_citations(root, paths, pos, need_context=True, cap=4):
    """rule id -> [[path, line], ...]: source lines citing a CR id."""
    cmd = ["git", "-C", root, "grep", "-nE", r"[1-9][0-9]{2}\.[0-9]+[a-z]?", "--"] + paths
    out = subprocess.run(cmd, capture_output=True, text=True, check=False).stdout
    res, counts = collections.defaultdict(list), collections.Counter()
    ctx = re.compile(r"(//|/\*|^\s*\*|#|\brule|\bRule|\bCR\b)")
    for ln in out.split("\n"):
        parts = ln.split(":", 2)
        if len(parts) < 3:
            continue
        path, num, text = parts
        if need_context and not ctx.search(text):
            continue
        for rid in set(ID_RE.findall(text)):
            if rid in pos:
                counts[rid] += 1
                if len(res[rid]) < cap:
                    res[rid].append([path, int(num)])
    return res, counts


def key(s):
    return re.sub(r"[^a-z]", "", s.lower())


def forge_enums(root):
    base = os.path.join(root, "forge-game/src/main/java/forge/game")

    def names(rel, pat):
        out = []
        for i, line in enumerate(open(os.path.join(base, rel)), 1):
            m = re.match(pat, line)
            if m:
                out.append([m.group(1), i])
        return out
    enum = r"^\s{4}([A-Z][A-Za-z0-9_]*)\s*[\(,;]"
    kw = []
    for i, line in enumerate(open(os.path.join(base, "keyword/Keyword.java")), 1):
        m = re.match(r'^\s{4}([A-Z_0-9]+)\("([^"]+)"', line)
        if m:
            kw.append([m.group(1), m.group(2), i])
    return {"api": names("ability/ApiType.java", enum),
            "trigger": names("trigger/TriggerType.java", enum),
            "replacement": names("replacement/ReplacementType.java", enum),
            "static": names("staticability/StaticAbilityMode.java", enum),
            "keyword": kw}


def xmage_keywords(root):
    d = os.path.join(root, "Mage/src/main/java/mage/abilities/keyword")
    return sorted(f[:-5] for f in os.listdir(d) if f.endswith(".java"))


IDS = os.path.join(ROOT, "tools/spike/cr-ids.txt")


def write_ids(effective, order):
    with open(IDS, "w") as f:
        f.write(f"# CR rule ids at the pin (effective {effective}), in order; ids only, no rules text.\n")
        f.write("# Written by tools/spike/index.py; read by tools/spike/check.py.\n")
        f.writelines(r + "\n" for r in order)


def main():
    os.makedirs(OUT, exist_ok=True)
    pins = load_pins()
    rules, order, glossary = parse_cr(pins["cr"]["path"])
    pos = {rid: i for i, rid in enumerate(order)}
    g = gorge_rows(os.path.join(pins["gorge"]["path"], "engine/rules/crcoverage"), order, pos)
    forge, fc = grep_citations(pins["forge"]["path"], ["forge-game/src/main/java", "forge-ai/src/main/java"], pos)
    xmage, xc = grep_citations(pins["xmage"]["path"], ["Mage/src/main/java"], pos)
    phase, pc = grep_citations(pins["phase"]["path"], ["crates/engine/src"], pos, need_context=False, cap=6)
    fe, xk = forge_enums(pins["forge"]["path"]), xmage_keywords(pins["xmage"]["path"])
    xk_by = {key(re.sub(r"Ability$", "", n)): n for n in xk}
    fk_by = {key(n[1]): n for n in fe["keyword"]}
    fa_by = {key(n[0]): n for n in fe["api"]}
    for rid in order:
        r = rules[rid]
        t = r.get("title")
        if t and rid.startswith("702."):
            if key(t) in fk_by:
                r["forge_keyword"] = fk_by[key(t)]
            if key(t) in xk_by:
                r["xmage_keyword"] = xk_by[key(t)]
        if t and rid.startswith("701."):
            if key(t) in fa_by:
                r["forge_api"] = fa_by[key(t)]
        r["gorge"], r["forge"], r["xmage"], r["phase"] = g.get(rid, []), forge.get(rid, []), xmage.get(rid, []), phase.get(rid, [])
        r["cites"] = {"forge": fc[rid], "xmage": xc[rid], "phase": pc[rid]}
    json.dump({"pins": {k: {kk: vv for kk, vv in v.items() if kk != "path"} for k, v in pins.items()},
               "order": order, "rules": rules, "forge_enums": fe, "xmage_keywords": xk},
              open(os.path.join(OUT, "index.json"), "w"))
    json.dump(glossary, open(os.path.join(OUT, "glossary.json"), "w"))
    write_ids(pins["cr"]["effective"], order)
    n = len(order)
    have = {k: sum(1 for x in order if rules[x].get(k)) for k in ("gorge", "forge", "xmage", "phase")}
    print(f"rules={n} groups={sum(1 for x in order if rules[x]['kind'] == 'group')} " +
          " ".join(f"{k}={v}" for k, v in have.items()))
    print("forge enums", {k: len(v) for k, v in fe.items()}, "xmage keyword classes", len(xk))
    print("702 named: forge", sum(1 for x in order if rules[x].get("forge_keyword")),
          "xmage", sum(1 for x in order if rules[x].get("xmage_keyword")),
          "| 701 named forge api", sum(1 for x in order if rules[x].get("forge_api")))


if __name__ == "__main__":
    main()
