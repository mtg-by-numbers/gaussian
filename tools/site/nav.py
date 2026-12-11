#!/usr/bin/env python3
"""The site's navigation: its six sections, their groups, every page's short nav title, and
the build checks that keep the menus and pages whole. Standard library only, so the unit tests
(tools/site/test_nav.py) run without the site's one third-party package.

A page's nav title is its label in the left menu and the pager. It must fit one
line of the menu, so it is at most NAV_MAX characters, a number label included. The page's own
`# ` title stays the long, descriptive one; where it is too long for the menu, TITLES (keyed by
path under docs/) gives the short one, so a page never needs a body edit to get a nav title.
Rule groups take their CR number from the file name and their subject from RULES.

NAV_MAX: the menu's text box is 215 px wide at 1280 px (site.css: --side 272 px, less the
group indent, the item padding and the scroll gutter); at the menu's 14 px the system sans
averages about 7.3 px a character on mixed-case titles, so 29 characters fill it. NAV_MAX is
26: three characters to spare for wide letters, and the width a two-digit article number or a
CR number column takes is counted in the label (the number plus one space).

  python3 tools/site/nav.py          # every section, group and nav title with its length; exit 1 past NAV_MAX
"""
import os, re

NAV_MAX = 26

# (key, name) in the top bar's order.
SECTIONS = [("design", "Design"), ("compliance", "Compliance"), ("roadmap", "Roadmap"),
            ("articles", "Articles"), ("bench", "Benchmarks"), ("history", "History")]

# Short nav titles, keyed by the path under docs/. A page not listed uses its `# ` title.
TITLES = {
    "README.md": "How the docs work",
    "glossary.md": "Glossary",
    "compliance.md": "Overview",
    "proving.md": "How a rule is proven",
    "roadmap.md": "Where the build is",
    "analytics.md": "Measures over time",
    "analytics/rule-ledger.md": "Rule ledger",
    "analytics/card-reach.md": "Card reach",
    "analytics/bench-reviews.md": "Bench, reviews, merges",
    "coverage.md": "Line coverage",
    "policies.md": "Bots overview",
    "bot-howto.md": "Writing a bot",
    "search-bot.md": "Search bot and nets",
    "seeding.md": "Seeding",
    "agents/README.md": "Agent skills",
    "agents/do-not.md": "Do not",
    "agents/repo-map.md": "Repo map",
    "templates/core-topic.md": "Design doc template",
    "templates/rules-doc.md": "Rules doc template",
    "reports/README.md": "Measurements",
    "history/README.md": "All history",
    "history/merge-queue-what-it-replaced-2026-11-30.md": "What the queue replaced",
    "reports/review-main-870b6c6.md": "Review of main 870b6c6",
    "hld/00-invariants.md": "Invariants",
    "hld/00-decisions.md": "Decisions",
    "hld/00-overview.md": "Overview and modules",
    "hld/01-store-identity-zones.md": "Store and zones",
    "hld/02-ir-program-filters.md": "Program and filters",
    "hld/03-events-journal.md": "Events and journal",
    "hld/04-control-stack.md": "Control stack",
    "hld/05-cast-resolve.md": "Cast and resolve",
    "hld/06-layers.md": "Layers",
    "hld/07-replacement.md": "Replacement",
    "hld/08-triggers.md": "Triggers",
    "hld/09-sba.md": "State-based actions",
    "hld/10-combat.md": "Combat",
    "hld/11-copy-faces.md": "Faces and copies",
    "hld/12-state-blob.md": "State blob",
    "hld/13-multiplayer.md": "Multiplayer",
    "hld/14-speed-alloc.md": "Speed",
    "hld/15-everything-in.md": "Deferred rules",
    "hld/16-scenarios.md": "Scenarios",
    "hld/17-wire-protocol.md": "Wire protocol",
    "hld/18-production-service.md": "Service",
    "hld/19-analytics.md": "Analytics",
    "hld/20-container-image.md": "Container image",
    "hld/21-web-client.md": "Web client",
    "hld/22-encoders.md": "Encoders",
    "hld/23-merge-queue.md": "Landing",
    "hld/25-coverage.md": "Coverage",
    "hld/26-policies.md": "Policies",
    "hld/27-decision-api.md": "Decision API",
    "blog/README.md": "All articles",
    "blog/01-gorge-lessons.md": "Lessons from gorge",
    "blog/04-effects-are-routines.md": "Effects are routines",
    "blog/07-proving-the-rules.md": "Proving the rules",
    "blog/08-building-with-agents.md": "Building with agents",
    "blog/09-search-copy-undo-playout.md": "Copy, undo or play out",
    "blog/10-wire-protocol-and-clients.md": "Intents in, views out",
    "blog/12-from-reference-server-to-service.md": "Server to service",
    "blog/13-search-primer.md": "Search, a primer",
    "blog/14-search-lessons-and-direction.md": "Search lessons, plan",
    "blog/15-search-memory-and-payment.md": "Search memory, payment",
    "blog/17-search-knobs.md": "Search knobs",
    "blog/19-engine-interface-differences.md": "Talking to an engine",
    "blog/23-cheaper-decisions.md": "Cheaper decisions",
    "blog/24-one-interface-for-nets.md": "One interface for nets",
    "blog/25-belief-signals-mixing.md": "Belief, signals, mixing",
    "blog/26-one-turn-ahead.md": "One turn ahead",
    "blog/27-cheaper-decisions-2.md": "Cheaper decisions 2",
    "blog/28-held-worlds.md": "Held worlds",
    "blog/29-where-the-search-loses.md": "Where the search loses",
    "blog/30-cheaper-decisions-3.md": "Cheaper decisions 3",
    "blog/31-talking-to-the-engine.md": "Talking to the engine",
    "blog/32-using-the-engine.md": "Using the engine",
    "blog/33-extending-the-engine.md": "Extending the engine",
    "blog/34-nets-plug-in.md": "Nets that plug in",
    "blog/37-perceiver-and-value-targets.md": "Perceiver nets",
    "blog/38-selfplay-diversity-and-risk.md": "Self-play diversity",
    "blog/39-playout-cap-gating-adaptive-search-and-iter6.md": "Adaptive search budget",
    "blog/35-first-trained-nets.md": "First trained nets",
    "blog/36-commander-nets-results.md": "Commander nets: results",
    "bench/README.md": "How fast is gaussian",
    "bench/methods.md": "Methods and data",
    "eval/README.md": "Evaluation panel",
    "policy-cost.md": "Policy cost",
}

# Design: each core topic's group, by its number.
HLD_GROUPS = [
    ("Start", ["00-invariants", "00-decisions", "00-overview"]),
    ("Engine core", ["01", "02", "03", "04", "05"]),
    ("Rules machinery", ["06", "07", "08", "09", "10", "11", "13", "15"]),
    ("Proof and speed", ["12", "14", "16", "19", "25"]),
    ("Serving", ["17", "18", "20", "21", "22", "27"]),
    ("Bots and policies", ["26", "policies", "bot-howto", "search-bot", "policy-cost", "seeding"]),
    ("Landing", ["23", "24"]),
]
# Groups that start closed unless they hold the page being read.
CLOSED = {"Contributing", "Wave audits", "Reviews of main", "Reviews of PRs"}

# Articles: five sections, numbered in this order. The file names keep their old numbers
# (other pages link them); the menu and the index number them by place.
ARTICLE_GROUPS = [
    ("Why this design", ["01-gorge-lessons", "04-effects-are-routines",
                         "19-engine-interface-differences",
                         "10-wire-protocol-and-clients", "12-from-reference-server-to-service"]),
    ("Bot development", ["13-search-primer", "09-search-copy-undo-playout",
                         "23-cheaper-decisions", "27-cheaper-decisions-2", "30-cheaper-decisions-3"]),
    ("How it is built", ["08-building-with-agents"]),
    ("How it works", ["07-proving-the-rules"]),
    ("Working with the engine", ["31-talking-to-the-engine", "32-using-the-engine",
                                 "33-extending-the-engine"]),
    # Superseded by docs/search-bot.md; each goes when its file is deleted.
    ("Superseded", ["14-search-lessons-and-direction", "15-search-memory-and-payment", "17-search-knobs",
                    "25-belief-signals-mixing", "24-one-interface-for-nets", "26-one-turn-ahead",
                    "28-held-worlds", "29-where-the-search-loses", "34-nets-plug-in",
                    "35-first-trained-nets", "36-commander-nets-results", "37-perceiver-and-value-targets",
                    "38-selfplay-diversity-and-risk", "39-playout-cap-gating-adaptive-search-and-iter6"]),
]

# CR sections (the first digit of a rule id).
CR_SECTIONS = {"1": "Game concepts", "2": "Parts of a card", "3": "Card types", "4": "Zones",
               "5": "Turn structure", "6": "Spells and abilities", "7": "Additional rules",
               "8": "Multiplayer", "9": "Casual variants"}

# Rule groups: the subject beside the CR number, keyed by file stem.
RULES = {
    "100-105-general": "General", "106-mana": "Mana", "107-108-numbers-cards": "Numbers, cards",
    "109-111-objects-permanents-tokens": "Objects and tokens", "112-spells": "Spells",
    "113-abilities": "Abilities", "114-emblems": "Emblems", "115-targets": "Targets",
    "116-117-special-actions-priority": "Priority", "118-costs": "Costs", "119-life": "Life",
    "120-damage": "Damage", "121-drawing": "Drawing", "122-123-counters-stickers": "Counters",
    "200-213-parts-of-a-card": "Parts of a card", "300-310-card-types": "Card types",
    "311-315-nontraditional-card-types": "Nontraditional", "400-408-zones": "Zones",
    "500-505-turn-beginning-main": "Turn, main phase", "506-combat-phase": "Combat phase",
    "507-508-declare-attackers": "Attackers", "509-declare-blockers": "Blockers",
    "510-511-combat-damage": "Combat damage", "512-514-ending-phase": "Ending phase",
    "600-601-casting": "Casting", "602-activating": "Activating", "603-triggered-abilities": "Triggers",
    "604-static-abilities": "Statics", "605-606-mana-loyalty-abilities": "Mana, loyalty",
    "607-linked-abilities": "Linked abilities", "608-resolving": "Resolving", "609-610-effects": "Effects",
    "611-612-continuous-and-text": "Continuous", "613-layers": "Layers",
    "614-616-replacement-prevention": "Replacement",
    "700-general": "General", "701-choices-and-faces": "Choices, faces",
    "701-counters-and-marks": "Counters, marks", "701-information": "Information",
    "701-moving-cards": "Moving cards", "702-a-combat-damage": "Damage keywords",
    "702-a-costs": "Cost keywords", "702-a-evasion": "Evasion", "702-a-replacement": "Replacement",
    "702-a-static": "Static keywords", "702-a-triggered": "Triggered", "702-a-zone-permissions": "Zone permits",
    "702-b-activated": "Activated", "702-b-costs": "Cost keywords", "702-b-faces": "Faces, piles",
    "702-b-multiplayer": "Multiplayer", "702-b-state": "Own state", "702-b-statics": "Statics, combat",
    "702-b-triggers": "Triggered", "702-b-zones": "Other zones",
    "703-704-turn-and-state-based-actions": "SBA", "705-706-coins-and-dice": "Coins, dice",
    "707-copying": "Copying", "708-face-down": "Face-down", "709-711-split-flip-leveler": "Split, flip",
    "712-714-double-faced": "Double-faced", "715-723-card-frames": "Card frames",
    "724-730-control-designations-subgames": "Designations",
    "731-732-merge-day-night": "Merge, day/night", "733-734-shortcuts-illegal-actions": "Illegal actions",
    "800-multiplayer": "General", "800-905-not-implemented": "Not implemented",
    "900-902-casual-variants": "General", "903-commander": "Commander",
}


class Item:
    """One menu entry: the page (a path under docs/), its nav title and its number label."""

    def __init__(self, rel, title, num=""):
        self.rel, self.title, self.num = rel, title, num

    def label(self):
        return f"{self.num} {self.title}" if self.num else self.title

    def __repr__(self):
        return f"Item({self.rel!r}, {self.label()!r})"


class Group:
    """A titled run of items in one section; `heading` is None for an untitled lead group."""

    def __init__(self, heading, items, closed=False):
        self.heading, self.items, self.closed = heading, items, closed

    def rels(self):
        return [i.rel for i in self.items]


class Section:
    def __init__(self, key, name, groups):
        self.key, self.name, self.groups = key, name, [g for g in groups if g.items]

    def items(self):
        return [i for g in self.groups for i in g.items]

    def first(self):
        return self.items()[0].rel


def page_title(text, rel):
    """A page's `# ` title, without Markdown emphasis or code ticks."""
    m = re.search(r"^# (.+)$", text, re.M)
    return re.sub(r"[`*]", "", m.group(1)).strip() if m else rel


def nav_title(rel, title):
    return TITLES.get(rel, title)


def rule_num(rel):
    """The CR number label of a rules doc: `614-616-...` -> `614–616`, `702-a-...` -> `702a`."""
    stem = os.path.basename(rel)[:-3]
    m = re.match(r"(\d{3})-(\d{3})-", stem)
    if m:
        return f"{m.group(1)}–{m.group(2)}"
    m = re.match(r"(\d{3})-([ab])-", stem)
    return m.group(1) + m.group(2) if m else stem[:3]


def report_title(title):
    """A report's nav title from its `# ` title."""
    pr = re.search(r"PR #(\d+)", title)
    if pr:
        return f"Review of PR #{pr.group(1)}"
    wave = re.search(r"[Ww]ave (\d+)", title)
    if wave:
        part = " part 2" if "second half" in title else " part 1" if "first half" in title else ""
        return f"Wave {wave.group(1)} audit" + ("," + part if part else "")
    at = re.search(r"main at (\w+)", title)
    if at and "performance" in title.lower():
        return f"Speed audit, {at.group(1)}"
    if at:
        return f"Review of main {at.group(1)}"
    return title


def plan(exists, titles, reports):
    """The five sections. `exists(rel)` says whether docs/rel exists; `titles[rel]` is a page's
    `# ` title; `reports` lists the report pages, newest first. A page no group names lands in an
    "Other" group (of Design, or of Articles for docs/blog/), so none is left out of the site."""
    def item(rel, num=""):
        return Item(rel, nav_title(rel, titles.get(rel, rel)), num)

    pages = sorted(titles)
    hld = [r for r in pages if r.startswith("hld/")]
    placed = set()

    def take(rels):
        out = []
        for r in rels:
            if exists(r) and r not in placed and r not in out:
                out.append(r)
        placed.update(out)
        return out

    design = []
    for heading, keys in HLD_GROUPS:
        rels = [r for k in keys for r in hld if os.path.basename(r)[:-3] == k or
                (len(k) == 2 and os.path.basename(r).startswith(k + "-") and not os.path.basename(r).startswith("00-"))]
        rels += [r for k in keys for r in pages if "/" not in r and r[:-3] == k]  # top-level pages named in the group
        design.append(Group(heading, [item(r) for r in take(rels)]))
    design[0].items += [item(r) for r in take(["glossary.md"])]
    contributing = take(["README.md", "agents/README.md", "agents/do-not.md", "agents/repo-map.md"] + [r for r in pages if r.startswith("templates/")])
    design.append(Group("Contributing", [item(r) for r in contributing], closed=True))
    # Current measurements stay in Design; reports/ holds nothing else.
    measured = [item(r) for r in take(["reports/README.md"] + [r for r in pages if r.startswith("reports/")])]
    design.append(Group("Measurements", measured, closed=True))

    rules = [r for r in pages if r.startswith("rules/")]
    compliance = [Group(None, [item(r) for r in take(["compliance.md", "proving.md", "coverage.md"])])]
    for digit, name in CR_SECTIONS.items():
        rels = take([r for r in rules if os.path.basename(r).startswith(digit)])

        def rule_item(r):
            return Item(r, RULES.get(os.path.basename(r)[:-3], titles.get(r, r)), rule_num(r))

        if digit == "7":
            # 701 keyword actions and 702 keywords are menu groups of their own (a, then b; topics sorted)
            def base(r):
                return os.path.basename(r)
            actions = [r for r in rels if base(r).startswith("701-")]
            words = sorted((r for r in rels if base(r).startswith("702-")), key=lambda r: (base(r)[4], RULES.get(base(r)[:-3], "")))
            rels = [r for r in rels if r not in actions and r not in words]
            compliance.append(Group(name, [rule_item(r) for r in rels], closed=True))
            compliance.append(Group("Keyword actions", [rule_item(r) for r in actions], closed=True))
            compliance.append(Group("Keywords", [rule_item(r) for r in words], closed=True))
            continue
        compliance.append(Group(name, [rule_item(r) for r in rels], closed=True))

    roadmap = [Group(None, [item(r) for r in take([
        "roadmap.md", "analytics.md",
    ])])]
    roadmap.append(Group("Analytics", [item(r) for r in take(
        [f"analytics/{s}.md" for s in ("rule-ledger", "card-reach", "bench-reviews")])]))

    blog = [r for r in pages if r.startswith("blog/")]
    articles = [Group(None, [item(r) for r in take(["blog/README.md"])])]
    n = 0
    for heading, stems in ARTICLE_GROUPS:
        items = []
        for rel in take([f"blog/{s}.md" for s in stems]):
            n += 1
            items.append(item(rel, str(n)))
        articles.append(Group(heading, items))
    rest = [r for r in blog if r not in placed]
    if rest:
        articles.append(Group("Other", [item(r, str(n + i + 1)) for i, r in enumerate(take(rest))]))

    bench = [Group(None, [item(r) for r in take(
        ["bench/README.md"] + [r for r in pages if r.startswith("bench/")] + ["eval/README.md"]
    )])]

    # History: the wave audits and reviews, apart from the live spec.
    hist = [Group(None, [item(r) for r in take(["history/README.md"])])]
    records = [r for r in pages if r.startswith("history/") and "/reports/" not in r and r != "history/README.md"]
    if records:
        hist.append(Group("Records", [item(r) for r in take(records)], closed=True))
    pool = [r for r in reports if r.startswith("history/reports/")]
    kinds = [("Wave audits", lambda t: "audit" in os.path.basename(t)),
             ("Reviews of main", lambda t: "review-main" in os.path.basename(t)),
             ("Reviews of PRs", lambda t: "review-pr" in os.path.basename(t))]
    for heading, pick in kinds:
        hist.append(Group(heading, [Item(r, report_title(titles.get(r, r))) for r in take([r for r in pool if pick(r)])],
                          closed=True))

    other = [r for r in pages if r not in placed]
    if other:
        design.append(Group("Other", [item(r) for r in other]))
    groups = {"design": design, "compliance": compliance, "roadmap": roadmap, "articles": articles, "bench": bench, "history": hist}
    return [Section(key, name, groups[key]) for key, name in SECTIONS if any(g.items for g in groups[key])]


# ---------------------------------------------------------------- checks


def long_titles(sections, limit=NAV_MAX):
    """Menu labels over `limit` characters: each would wrap to a second line in the menu."""
    out = []
    for s in [("top bar", name) for _, name in SECTIONS]:
        if len(s[1]) > limit:
            out.append(f"{s[0]}: {s[1]!r} is {len(s[1])} characters, over {limit}")
    for sec in sections:
        for g in sec.groups:
            if g.heading and len(g.heading) > limit:
                out.append(f"{sec.name}: group {g.heading!r} is {len(g.heading)} characters, over {limit}")
            for i in g.items:
                if len(i.label()) > limit:
                    out.append(f"docs/{i.rel}: nav title {i.label()!r} is {len(i.label())} characters, over {limit}: "
                               "give it a short one in tools/site/nav.py TITLES")
    return out


def code_blanked(text):
    """The text with fenced code blocks blanked (lines kept), so an example in a fence is no fold."""
    return re.sub(r"^```.*?^```", lambda m: re.sub(r"[^\n]", " ", m.group(0)), text, flags=re.S | re.M)


def one_line_folds(rel, text):
    """A `<details>` and its `<summary>` written on one line. The renderer (tools/spike/site.py)
    makes a fold only of `<details>` alone on its line with `<summary>` on the next; one line of
    both is raw HTML that swallows the rest of the page."""
    out = []
    for n, line in enumerate(code_blanked(text).split("\n"), 1):
        if re.search(r"<details\b[^>]*>\s*<summary\b", line):
            out.append(f"docs/{rel}:{n}: <details> and <summary> on one line; put <summary> on the next line "
                       "(docs/README.md \"Folds\")")
    return out


def gh_slug(value):
    """GitHub's heading anchors, as tools/site/build.py makes them."""
    return re.sub(r"[^\w\- ]", "", value.strip().lower()).replace(" ", "-")


def heading_text(line):
    """A `## ` heading's text as the anchor sees it: links to their labels, code ticks and `*` dropped."""
    t = re.sub(r"\[([^\]]*)\]\([^)]*\)", r"\1", line[3:])
    return re.sub(r"[`*]", "", t).strip()


def missing_h2(rel, text, body):
    """Each `## ` heading of the source whose `<h2 id>` is not in the built body: a page cut short
    (an unclosed fold, a raw HTML block) loses its later sections without a broken link to show it."""
    heads = [heading_text(l) for l in code_blanked(text).split("\n") if l.startswith("## ")]
    ids = re.findall(r'<h2 id="([^"]*)"', body)
    out = []
    if len(ids) < len(heads):
        out.append(f"docs/{rel}: {len(heads)} `## ` headings in the source, {len(ids)} in the built page")
    have = set(ids)
    for h in heads:
        if gh_slug(h) not in have:
            out.append(f"docs/{rel}: heading {h!r} has no <h2 id=\"{gh_slug(h)}\"> in the built page")
    return out


def pages(docs):
    """The site's pages: every .md file in docs/ and one directory down (deeper files, such as the
    agent skills under docs/agents/skills/, are linked as repository files, not built)."""
    out = []
    for name in sorted(os.listdir(docs)):
        path = os.path.join(docs, name)
        if name.endswith(".md") and os.path.isfile(path):
            out.append(name)
        elif os.path.isdir(path):
            out += [f"{name}/{f}" for f in sorted(os.listdir(path)) if f.endswith(".md") and os.path.isfile(os.path.join(path, f))]
            sub = os.path.join(path, "reports")
            if name == "history" and os.path.isdir(sub):  # the one directory below that is built, not linked
                out += [f"{name}/reports/{f}" for f in sorted(os.listdir(sub)) if f.endswith(".md")]
    return out


def main():
    root = os.path.join(os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))), "docs")
    titles = {}
    for rel in pages(root):
        with open(os.path.join(root, rel), encoding="utf-8") as fh:
            titles[rel] = page_title(fh.read(), rel)
    reports = sorted((r for r in titles if r.startswith("history/reports/")), reverse=True)
    sections = plan(lambda r: r in titles, titles, reports)
    for s in sections:
        print(s.name)
        for g in s.groups:
            print(f"  {g.heading or '-'}{' (closed)' if g.closed else ''}")
            for i in g.items:
                print(f"    {len(i.label()):2d}  {i.label()}")
    bad = long_titles(sections)
    for b in bad:
        print("nav: " + b)
    return 1 if bad else 0


if __name__ == "__main__":
    raise SystemExit(main())
