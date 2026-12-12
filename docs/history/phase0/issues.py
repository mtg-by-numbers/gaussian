#!/usr/bin/env python3
"""Plan (and later file) the GitHub epics and stories from the design docs.

  python3 tools/spike/issues.py plan                 # write .spike/issues/plan.json and plan.md
  python3 tools/spike/issues.py file OWNER/REPO      # create labels and issues with gh (throttled)

Nothing in the tree or the gate calls this script. It reads each core topic's
"## Epics and stories" table (docs/hld/NN-*.md), and no design doc has that section now
(a story is a GitHub issue, an open question is an issue with the `question` label), so
`plan` finds no topic epics or stories: it plans only the one rules epic, with one story
per rules doc (its scenarios and ledger rows).
Labels: kind/epic or kind/story, the row's area/* label, and deferred for rules
docs whose rows are all deferred.
"""
import glob, json, os, re, subprocess, sys, time

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
OUT = os.path.join(ROOT, ".spike/issues")
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import check  # noqa: E402

COLORS = {"kind/epic": "5319e7", "kind/story": "1d76db", "deferred": "c5def5"}

# One label per functional area (a crate, or the pipeline, rules or docs).
AREA = {
    "store": "state", "zone": "state", "journal": "state", "state": "state", "speed": "bench", "bench": "bench",
    "alloc": "alloc", "front": "front", "ir": "ir", "compile": "compile", "prog": "prog",
    "core": "core", "control": "core", "turn": "core", "cast": "core", "resolve": "core", "cost": "core",
    "mana": "core", "replace": "core", "trigger": "core", "sba": "core", "combat": "core", "multiplayer": "core",
    "commander": "core", "verify": "core", "faces": "core",
    "view": "view", "layers": "view",
    "blob": "blob", "oracle": "oracle", "log": "log", "search": "search", "encode": "encode",
    "server": "server", "client": "client", "scenario": "scenario", "rules": "rules", "docs": "docs",
    "pipeline": "pipeline", "infer": "infer",
}


def area_of(label):
    name = label.split("/", 1)[1] if label.startswith("area/") else label
    return "area/" + AREA.get(name, name)


def table_after(text, heading):
    a = text.find(heading)
    if a < 0:
        return []
    rows = []
    for line in text[a:].split("\n")[1:]:
        if line.startswith("## "):
            break
        if line.startswith("|") and not re.match(r"^\|\s*-", line):
            rows.append([c.strip() for c in line.strip().strip("|").split("|")])
    return rows[1:] if rows else []


def lead(text):
    paras = [p.strip() for p in text.split("\n\n") if p.strip() and not p.lstrip().startswith(("#", "```", "|", "!", "<"))]
    return paras[0] if paras else ""


def plan():
    epics, stories = [], []
    for path in sorted(glob.glob(os.path.join(ROOT, "docs/hld/[01][0-9]-*.md"))):
        rel = os.path.relpath(path, ROOT)
        text = open(path).read()
        title = re.search(r"^# (.+)$", text, re.M).group(1).replace(" (HLD to LLD)", "")
        rows = table_after(text, "## Epics and stories")
        if not rows:
            continue
        epic = None
        for r in rows:
            if len(r) < 4:
                continue
            item, kind, label, done = r[0], r[1].lower(), r[2].strip("`"), r[3]
            if kind == "epic" and epic is None:
                epic = {"key": rel, "title": f"Epic: {item}", "labels": ["kind/epic", label],
                        "doc": rel, "brief": lead(text), "done": done, "stories": []}
                epics.append(epic)
            else:
                st = {"title": item.replace("`", ""), "labels": ["kind/story", label], "doc": rel,
                      "done": done, "epic": rel}
                stories.append(st)
                if epic is not None:
                    epic["stories"].append(st["title"])
        if epic is None:
            epics.append({"key": rel, "title": f"Epic: {title}", "labels": ["kind/epic", "area/rules"],
                          "doc": rel, "brief": lead(text), "done": "", "stories": []})
    rules_epic = {"key": "rules", "title": "Epic: every CR rule proven by scenarios", "labels": ["kind/epic", "area/rules"],
                  "doc": "docs/rules/", "brief": "One story per rules doc: write the scenarios that prove each rule id in its rule map, so the ledger marks it follows. Deferred rows land through docs/hld/15-everything-in.md.",
                  "done": "every non-deferred CR id has a passing scenario", "stories": []}
    epics.append(rules_epic)
    for path in sorted(glob.glob(os.path.join(ROOT, "docs/rules/*.md"))):
        rel = os.path.relpath(path, ROOT)
        text = open(path).read()
        title = re.search(r"^# (.+)$", text, re.M).group(1)
        ids, mech, crates = 0, {}, {}
        for n, cell in check.rule_maps(path):
            pass
        for line in text.split("\n"):
            if line.startswith("| ") and re.match(r"\| *`?\d{3}", line):
                cells = [c.strip() for c in line.strip().strip("|").split("|")]
                got = [i for i in check.ids_in(cells[0]) if not isinstance(i, tuple)]
                ids += len(got)
                m = re.search(r"`(frame|op|event|view|filter|check|index|table|compile|front|decision|definition|deferred)`", line)
                if m:
                    mech[m.group(1)] = mech.get(m.group(1), 0) + len(got)
                for c in re.findall(r"(gx-[a-z]+)::", line):
                    crates[c] = crates.get(c, 0) + 1
        area = "area/" + (max(crates, key=crates.get).replace("gx-", "") if crates else "rules")
        labels = ["kind/story", "area/rules", area]
        live = ids - mech.get("deferred", 0) - mech.get("definition", 0)
        if live == 0 and mech.get("deferred"):
            labels.append("deferred")
        st = {"title": f"Scenarios: {title}", "labels": labels, "doc": rel, "epic": "rules",
              "done": f"{live} CR ids proven by scenarios ({ids} homed; {mech.get('deferred', 0)} deferred, {mech.get('definition', 0)} definitions)",
              "mechanisms": mech}
        stories.append(st)
        rules_epic["stories"].append(st["title"])
    for x in epics + stories:
        x["labels"] = sorted({area_of(l) if l.startswith("area/") else l for l in x["labels"]})
    labels = sorted({l for x in epics + stories for l in x["labels"]})
    os.makedirs(OUT, exist_ok=True)
    json.dump({"epics": epics, "stories": stories, "labels": labels}, open(os.path.join(OUT, "plan.json"), "w"), indent=1)
    with open(os.path.join(OUT, "plan.md"), "w") as f:
        f.write(f"# Issue plan: {len(epics)} epics, {len(stories)} stories, {len(labels)} labels\n\n")
        for e in epics:
            f.write(f"## {e['title']}  `{' '.join(e['labels'])}`\n{e['brief'][:300]}\n\nDone when: {e['done']}\n\n")
            for s in [s for s in stories if s["epic"] == e["key"]]:
                f.write(f"- {s['title']}  `{' '.join(s['labels'])}` - {s['done']}\n")
            f.write("\n")
    by = {}
    for x in epics + stories:
        for l in x["labels"]:
            by[l] = by.get(l, 0) + 1
    print(f"{len(epics)} epics, {len(stories)} stories; labels: " + ", ".join(f"{k} {v}" for k, v in sorted(by.items())))


def gh(*args, **kw):
    r = subprocess.run(["gh", *args], capture_output=True, text=True, **kw)
    if r.returncode:
        raise SystemExit(f"gh {' '.join(args[:3])}: {r.stderr.strip()}")
    return r.stdout.strip()


def file(repo):
    p = json.load(open(os.path.join(OUT, "plan.json")))
    for l in p["labels"]:
        subprocess.run(["gh", "label", "create", l, "--repo", repo, "--force",
                        "--color", COLORS.get(l, "ededed")], capture_output=True)
    base = f"https://github.com/{repo}/blob/main/"
    numbers = {}
    for e in p["epics"]:
        body = f"{e['brief']}\n\nDesign: [{e['doc']}]({base}{e['doc']})\n\nDone when: {e['done']}\n"
        url = gh("issue", "create", "--repo", repo, "--title", e["title"], "--body", body,
                 *sum((["--label", l] for l in e["labels"]), []))
        numbers[e["key"]] = url.rsplit("/", 1)[-1]
        time.sleep(1.2)
    tasks = {}
    for s in p["stories"]:
        body = f"Epic: #{numbers.get(s['epic'], '?')}\n\nDesign: [{s['doc']}]({base}{s['doc']})\n\nDone when: {s['done']}\n"
        url = gh("issue", "create", "--repo", repo, "--title", s["title"], "--body", body,
                 *sum((["--label", l] for l in s["labels"]), []))
        tasks.setdefault(s["epic"], []).append(url.rsplit("/", 1)[-1])
        time.sleep(1.2)
    for key, nums in tasks.items():
        if key in numbers:
            gh("issue", "comment", numbers[key], "--repo", repo, "--body",
               "Stories:\n" + "\n".join(f"- [ ] #{n}" for n in nums))
            time.sleep(1.2)
    print(f"filed {len(numbers)} epics and {sum(len(v) for v in tasks.values())} stories in {repo}")


if __name__ == "__main__":
    if len(sys.argv) > 1 and sys.argv[1] == "file":
        file(sys.argv[2])
    else:
        plan()
