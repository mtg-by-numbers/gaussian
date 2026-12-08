#!/usr/bin/env python3
"""Spike doc checks. Exit 1 on any failure.

1. Every CR id at the pin appears in exactly one rule-map row under docs/rules/.
   A rule map is a table whose header's first cell is "CR". Its first column
   holds ids, ranges ("601.2a-601.2c" or "601.2a–601.2c") or lists ("601.2a, 601.2c").
2. Every link into a reference engine's GitHub uses the pinned sha.
3. Every hld/ core topic has at least three Mermaid blocks or hand-drawn SVG figures; every rules doc with
   a "## Mechanism" section has at least one (an `![](img/...svg)` figure counts).
4. (removed) The scope-words check read a gitignored local list that CI never had, so it passed
   without checking; a check that finds no input must fail, so it is gone (#3487).
5. docs/hld/spec/ matches 03 and the glossary (spec_check.py).
6. Doc sizes (store, derived, Scratch, fork, S, frames) match the layout TOMLs and the
   size test (numbers_check.py).
6b. Record layouts match docs/hld/spec/layouts.lock (freeze_check.py).
7. Every CR id a comment or test under crates/ cites ("CR 601.2a", "CR 104.2a; 104.4a") is
   an id at the pin. Ids in 713 to 733, the groups the 2026-11-06 pin renumbered, are
   printed for review and never fail, unless CR_REVIEWED_IDS lists them as checked.
   The same holds for a "CR <id>" cite on a page under docs/hld/ or docs/rules/ (#2723); it fails.
8. Walls of text and long open tables (rule 2, prose_check.py): report only, the
   count per page, worst first. `--prose` lists every finding.
9. No open table over five rows outside a closed fold, but the page's main table
   (tools/site/walls.py; its baseline only shrinks). Fails.
10. docs/agents/repo-map.md has a row for every top-level and tools/ directory with tracked files, and
   none for a directory without (repo_map.py, #2685). Fails.
11. A rules page's stated gorge verdict counts, its status figures' alt text and their SVG titles equal the
   counts over its rule map (tools/site/rule_status.py; tools/site/rule-status-allow.txt only shrinks). Fails.
12. A rule-map row's gx tail matches the corpus (tools/spike/gx_claims.py): a row that says gx follows has a
   citing scenario for every id, and a row with an open id has a gx tail. Fails.

  python3 tools/spike/check.py            # all docs
  python3 tools/spike/check.py 613 702    # only report ids of these groups
"""
import glob, os, re, sys, tomllib

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
# Rule ids at the pin (tools/spike/index.py writes them) and the reference pins;
# both are committed, so this runs without the CR text or the local index.
ORDER = [l.strip() for l in open(os.path.join(ROOT, "tools/spike/cr-ids.txt")) if l.strip() and not l.startswith("#")]
P = tomllib.load(open(os.path.join(ROOT, "tools/spike/pins.toml"), "rb"))
POS = {r: i for i, r in enumerate(ORDER)}
TOK = re.compile(r"\d{3}(?:\.\d+[a-z]?)?")


def ids_in(cell):
    cell = cell.replace("`", "").replace("–", "-").replace("—", "-")
    out = []
    for part in re.split(r",\s*", cell):
        part = part.strip()
        m = re.fullmatch(r"(\d{3}(?:\.\d+[a-z]?)?)\s*-\s*(\d{3}(?:\.\d+[a-z]?)?|[a-z])", part)
        if m:
            a, b = m.group(1), m.group(2)
            if len(b) == 1:
                b = re.sub(r"[a-z]$", "", a) + b
            if a in POS and b in POS:
                out += ORDER[POS[a]:POS[b] + 1]
            else:
                out.append(("bad", part))
        elif TOK.fullmatch(part):
            out.append(part if part in POS else ("bad", part))
        elif part:
            out.append(("bad", part))
    return out


def glob_files(pattern, root=None):
    """(sorted paths, failures) for a glob under root. A glob that matches nothing is a failure:
    the check over it would pass on no input (slip rule R9)."""
    root = ROOT if root is None else root
    paths = sorted(glob.glob(os.path.join(root, pattern), recursive=True))
    return paths, ([] if paths else [f"{pattern}: matches no files, so the check over it ran on nothing"])


def rule_maps(path):
    rows, in_map = [], False
    for n, line in enumerate(open(path), 1):
        if line.startswith("|"):
            cells = [c.strip() for c in line.strip().strip("|").split("|")]
            if cells and cells[0] == "CR":
                in_map = True
                continue
            if in_map and set(cells[0]) <= set("-: "):
                continue
            if in_map:
                rows.append((n, cells[0]))
        else:
            in_map = False
    return rows


def module_map():
    """crate::first-segment pairs listed in the overview's module map."""
    text = open(os.path.join(ROOT, "docs/hld/00-overview.md")).read()
    a = text.find("## Module map")
    b = text.find("\n## ", a + 5)
    mods, crate = set(), None
    for line in text[a:b].split("\n"):
        if not line.startswith("|"):
            continue
        cells = [c.strip() for c in line.strip().strip("|").split("|")]
        if len(cells) < 2:
            continue
        m = re.search(r"`(gx-[a-z]+)`", cells[0])
        if m:
            crate = m.group(1)
        if crate:
            for tok in re.findall(r"`([a-z_]+(?:::[a-z_]+)*)", cells[1]):
                mods.add(f"{crate}::{tok.split('::')[0]}")
        for tok in re.findall(r"(gx-[a-z]+)::([a-z_]+)", line):
            mods.add(f"{tok[0]}::{tok[1]}")
    return mods


CID = r"\d{3}(?:\.\d+[a-z]?)?"
CR_CITE = re.compile(r"\bCR\s+(" + CID + r"(?:(?:,\s*|\s+and\s+|\s+to\s+|;\s*|\s+or\s+|/)" + CID + r")*)")
# Cites known not to be ids at the pin, waiting on a renumbering of their crate (W4-19).
# Only shrinks: a listed cite that is fixed, or a new one, fails.
CR_KNOWN_MISSING = set()
# Ids in the renumbered groups 713 to 733 that a cite under crates/ was checked against
# the 2026-11-06 pin and found to name the rule it means. A cite of any other id in those
# groups (an old number such as the former illegal-action or subgame rule) is printed.
CR_REVIEWED_IDS = {"718", "724.5", "725.1a", "726", "727", "728", "728.6", "730", "733"}


def cr_cites():
    """(failures, renumbered-group cites) for CR ids cited in crates/**/*.rs."""
    old, seen = [], set()
    paths, fails = glob_files("crates/**/*.rs")
    for path in paths:
        rel = os.path.relpath(path, ROOT)
        for n, line in enumerate(open(path, encoding="utf-8"), 1):
            for m in CR_CITE.finditer(line):
                for rid in re.findall(CID, m.group(1)):
                    if rid not in POS:
                        seen.add((rel, rid))
                        if (rel, rid) not in CR_KNOWN_MISSING:
                            fails.append(f"{rel}:{n}: CR {rid} is not an id at the pin")
                    if 713 <= int(rid[:3]) <= 733 and rid not in CR_REVIEWED_IDS:
                        old.append(f"{rel}:{n}: {rid}")
    for rel, rid in sorted(CR_KNOWN_MISSING - seen):
        fails.append(f"{rel}: CR {rid} is fixed; remove it from CR_KNOWN_MISSING in check.py")
    return fails, old


def doc_cite_problems(texts):
    """Failures for "CR <id>" cites in docs pages ({rel: text}) whose id is not at the pin."""
    fails = []
    for rel, text in sorted(texts.items()):
        for n, line in enumerate(text.splitlines(), 1):
            for m in CR_CITE.finditer(line):
                for rid in re.findall(CID, m.group(1)):
                    if rid not in POS:
                        fails.append(f"{rel}:{n}: CR {rid} is not an id at the pin")
    return fails


def doc_cites():
    """doc_cite_problems over docs/hld/**/*.md and docs/rules/**/*.md."""
    texts, fails = {}, []
    for sub in ("hld", "rules"):
        paths, empty = glob_files(f"docs/{sub}/**/*.md")
        fails += empty
        for path in paths:
            texts[os.path.relpath(path, ROOT)] = open(path, encoding="utf-8").read()
    return fails + doc_cite_problems(texts)


def main():
    only = [a for a in sys.argv[1:] if not a.startswith("--")]
    fails, warns = [], []
    seen = {}
    mods = module_map()
    rule_pages, empty = glob_files("docs/rules/*.md")
    fails += empty
    for path in rule_pages:
        rel = os.path.relpath(path, ROOT)
        for line_no, line in enumerate(open(path), 1):
            if line.startswith("| ") and re.match(r"\| *`?\d{3}", line):
                for crate, mod in re.findall(r"(gx-[a-z]+)::([a-z_]+)", line):
                    if f"{crate}::{mod}" not in mods:
                        warns.append(f"{rel}:{line_no}: home {crate}::{mod} is not in the module map")
        for n, cell in rule_maps(path):
            for rid in ids_in(cell):
                if isinstance(rid, tuple):
                    fails.append(f"{rel}:{n}: not a CR id at the pin: {rid[1]!r}")
                    continue
                if rid in seen:
                    fails.append(f"{rel}:{n}: {rid} already homed at {seen[rid]}")
                else:
                    seen[rid] = f"{rel}:{n}"
    missing = [r for r in ORDER if r not in seen and (not only or any(r == g or r.startswith(g + ".") for g in only))]
    groups = {}
    for r in missing:
        groups.setdefault(r[:3], []).append(r)
    for g, rs in groups.items():
        fails.append(f"group {g}: {len(rs)} ids without a home (first: {', '.join(rs[:6])})")
    pinned = {P[k]["url"].split("github.com/")[1]: P[k]["sha"] for k in P if "url" in P[k] and "github.com" in P[k]["url"]}
    doc_pages, empty = glob_files("docs/**/*.md")
    fails += empty
    for path in doc_pages:
        rel = os.path.relpath(path, ROOT)
        text = open(path).read()
        for m in re.finditer(r"https://github\.com/([^/\s]+/[^/\s]+)/blob/([0-9a-f]+)/", text):
            repo, sha = m.group(1), m.group(2)
            if repo in pinned and not pinned[repo].startswith(sha) and not sha.startswith(pinned[repo][:10]):
                fails.append(f"{rel}: link to {repo} at {sha[:10]}, pin is {pinned[repo][:10]}")
        # a hand-drawn figure (an `![..](img/NN-name.svg)` link) counts as a diagram, like a Mermaid block
        mer = text.count("```mermaid") + len(re.findall(r"!\[[^\]]*\]\(img/[\w.-]+\.svg\)", text))
        if "/hld/" in path and not os.path.basename(path).startswith("00-") and mer < 3:
            fails.append(f"{rel}: {mer} Mermaid blocks; a core topic needs at least 3")
        if "/rules/" in path and "## Mechanism" in text and mer < 1:
            fails.append(f"{rel}: a Mechanism section without a diagram")
        for blk in re.findall(r"```mermaid\n(.*?)```", text, re.S):
            if blk.lstrip().startswith("xychart"):
                continue
            seq = blk.lstrip().startswith("sequenceDiagram")
            for line in blk.split("\n"):
                labels = re.findall(r"\|\"?([^|]+?)\"?\|", line)
                if seq and re.search(r"->>|-->>|-\)|--\)", line) and ":" in line:
                    labels.append(line.split(":", 1)[1])
                for lab in labels:
                    words = len(re.sub(r"<br/>", " ", lab).split())
                    if words > 6:
                        warns.append(f"{rel}: diagram label of {words} words (rule 2): {lab.strip()[:60]!r}")
    total = len(ORDER)
    for path in rule_pages:
        for line_no, line in enumerate(open(path), 1):
            if line.startswith("| ") and "`out-of-scope`" in line:
                fails.append(f"{os.path.relpath(path, ROOT)}:{line_no}: `out-of-scope` is gone (D23): use `deferred` with a landing in hld/15")
    # 5. The machine-readable specs (docs/hld/spec/) match 03 and the glossary.
    import spec_check
    fails += spec_check.problems(ROOT)
    # 6. Doc numbers match the layout TOMLs (D8, W4-18).
    import numbers_check
    fails += numbers_check.problems(ROOT)
    # 6b. Layout freeze (D12, #123).
    import freeze_check
    fails += freeze_check.problems(ROOT)
    # 7. CR ids cited under crates/ exist at the pin (W4-19).
    cr_fails, cr_old = cr_cites()
    fails += cr_fails
    # 7b. CR ids cited in docs/hld and docs/rules exist at the pin (#2723).
    fails += doc_cites()
    nlab = sum(1 for w in warns if "diagram label" in w)
    nhome = len(warns) - nlab
    print(f"homed {len(seen)}/{total} CR ids; {len(fails)} problems; {nlab} long diagram labels; {nhome} homes not in the module map")
    for f in fails[:200]:
        print("  " + f)
    if cr_old:
        print(f"{len(cr_old)} CR cites under crates/ in the renumbered groups 713 to 733 (review, not a failure):")
        for c in cr_old:
            print("  cr: " + c)
    # 8. Walls of text and long open tables (rule 2): report tier, never a failure.
    import prose_check
    prose = prose_check.ranked(prose_check.report(ROOT))
    print(f"prose: {sum(len(f) for _, f in prose)} findings on {len(prose)} pages (report only, rule 2; "
          "tools/spike/prose_check.py lists them)")
    for rel, fs in prose[:15]:
        print(f"  prose: {len(fs):3d}  {rel}  ({prose_check.kinds(fs)})")
        if "--prose" in sys.argv:
            for line, kind, msg in fs:
                print(f"    {rel}:{line}: {kind}: {msg}")
    # 9. Open tables over five rows (the fold rule): a failure unless tools/site/walls-baseline.txt
    #    still lists the table; that baseline only shrinks (tools/site/walls.py).
    sys.path.insert(0, os.path.join(ROOT, "tools", "site"))
    import walls
    found = {k for ts in walls.scan().values() for _, _, k in ts}
    for k in sorted(found - walls.baseline()):
        fails.append(f"open table over {prose_check.ROWS} rows; fold it (docs/README.md \"Folds\"): {k}")
        print("  " + fails[-1])
    for k in sorted(walls.baseline() - found):
        print(f"  walls: stale line in tools/site/walls-baseline.txt, delete it: {k}")
    # 10. The repo map (docs/agents/repo-map.md) names every tracked top-level and tools/ directory.
    sys.path.insert(0, os.path.join(ROOT, "tools", "spike"))
    import repo_map
    for f in repo_map.check(ROOT):
        fails.append(f)
        print("  " + f)
    # 11. A rules page's stated verdict counts equal its rule map's (tools/site/rule_status.py).
    import rule_status
    for f in rule_status.check(ROOT):
        fails.append(f)
        print("  " + f)
    # 12. Each rule-map row's gx claim is backed by a citing scenario (tools/spike/gx_claims.py).
    import gx_claims
    for f in gx_claims.check(ROOT):
        fails.append(f)
        print("  " + f)
    if "--labels" in sys.argv:
        for w in warns:
            if "diagram label" in w:
                print("  label: " + w)
    if "--homes" in sys.argv:
        for w in warns:
            if "module map" in w:
                print("  home: " + w)
    sys.exit(1 if fails else 0)


if __name__ == "__main__":
    main()
