#!/usr/bin/env python3
"""Files the issues a lane's handoff lists, without filing a junk issue or a duplicate.

    python3 tools/orch/handoff_issues.py [--apply] [--pr LANE=N]... [--repo OWNER/NAME]
                                         [--issues-json FILE] HANDOFF.md...

A seat's handoff lists the rule ids it stopped on and the issues to file, in free markdown. This
reads each handoff, takes the items that read as an issue, drops those an open issue already
covers, and prints what it would file. With --apply it files each one through `gh issue create`:
`ready` when the item names a concrete fix, `needs-spec` when it does not; the body names the
source lane and its PR. Without --apply nothing is written anywhere.

What counts as an issue (the exact format, `ISSUE:` lines, is in the lane brief's "Handoff
format"; the tolerant reading is the fallback for handoffs written without it):
  - Exact: a bullet `ISSUE: <title> | ids: <rule ids> | fix: yes|no`, its indented lines the body.
    A handoff holding any exact item is read for those items only.
  - Tolerant: a bullet or numbered item under a heading (or a plain line) that starts with
    "Stopped", "Issues to file" or "Missing hook", or a bullet that says "issue to file", or a
    paragraph that starts "Issue to file:". An item is skipped when it cites neither a rule id
    nor a source path, is under 50 characters, or only says a thing was not attempted.
Duplicates: an item whose title reads like an open issue's (word overlap), or whose rule ids an
open issue already cites (half of them or more), is dropped, as is one that repeats an item
already taken in this run. Prefer skipping to filing noise: the summary lists every skip and why.
"""
import difflib
import json
import os
import re
import subprocess
import sys

RULE_ID = re.compile(r"(?<![\w./-])[1-9]\d{2}\.\d+[a-z]{0,2}(?![\w])")
BULLET = re.compile(r"^(\s{0,3})(?:[-*]|\d+[.)])\s+(.*)$")
HEADING = re.compile(r"^#+\s*(.*)$")
SECTION = re.compile(r"^(?:stopped\b|issues?\s+to\s+file\b|missing\s+hooks?\b)", re.I)
MENTION = re.compile(r"issues?\s+to\s+file", re.I)
PARA = re.compile(r"^\**issues?\s+to\s+file\**\s*:\s*(.*)$", re.I)
NOT_DONE = re.compile(r"\b(not attempted|not started|not reached|not tried|not covered|no scenario written|left not-impl|n/a)\b", re.I)
FIX_HINT = re.compile(r"\b(fix|suggested|hook|needs? a|should)\b", re.I)
PATH_REF = re.compile(r"`[^`]*\.(?:rs|py|sh|md|toml)\b[^`]*`|\b[\w/-]+\.rs\b")
STOP = set("a an the of to for in on and or is are not no does do with without by as it its be at from this that".split())
MIN_BODY = 50


class Item:
    def __init__(self, lane, title, ids, body, fix, exact):
        self.lane, self.title, self.ids, self.body, self.fix, self.exact = lane, title, ids, body, fix, exact

    @property
    def status(self):
        return "ready" if self.fix else "needs-spec"


def clean(text):
    return re.sub(r"\s+", " ", text.replace("**", "").replace("`", "")).strip()


def rule_ids(text):
    seen = []
    for m in RULE_ID.findall(text):
        if m not in seen:
            seen.append(m)
    return seen


def bullets(lines, start=0, stop=None):
    """[(first line index, text with continuation lines joined by newline)] for the bullet items."""
    out, cur = [], None
    for i in range(start, len(lines) if stop is None else stop):
        line = lines[i]
        m = BULLET.match(line)
        if m:
            cur = [i, [m.group(2)]]
            out.append(cur)
        elif cur and line.strip() and not HEADING.match(line):
            cur[1].append(line.strip())
        else:
            cur = None
    return [(i, "\n".join(t)) for i, t in out]


def sections(lines):
    """(start, stop) line ranges of the sections whose heading or plain line opens one."""
    out, i = [], 0
    while i < len(lines):
        raw = lines[i].strip()
        head = HEADING.match(raw)
        label = clean(head.group(1) if head else raw)
        opens = bool(label) and not BULLET.match(lines[i]) and len(label) < 90 and (SECTION.match(label) or MENTION.search(label))
        if opens:
            j, seen_bullet, blank = i + 1, False, False
            while j < len(lines):
                s = lines[j]
                if HEADING.match(s.strip()):
                    break
                if not s.strip():
                    blank = True
                elif BULLET.match(s):
                    seen_bullet, blank = True, False
                elif blank and seen_bullet and not s.startswith((" ", "\t")):
                    break
                j += 1
            out.append((i + 1, j))
            i = j
        else:
            i += 1
    return out


LEAD_TOKEN = re.compile(r"^(?:[\w.*/-]*\d[\w.*/-]*|and|ids?|[a-z](?:[-/][a-z])*)$", re.I)


def strip_leading_ids(t):
    """`t` without a leading run of rule ids, ranges and letter suffixes ("610.3, 610.3a-d: ...")."""
    words = t.split(" ")
    n = 0
    while n < len(words) and LEAD_TOKEN.match(words[n].strip(",;:")):
        n += 1
        if words[n - 1].endswith(":"):
            break
    return " ".join(words[n:]).lstrip(":, ") if n < len(words) else t


def title_of(text, ids, lane=""):
    """A short title from an item's text: its first sentence, rule ids moved to a `CR` prefix."""
    t = clean(text)
    t = re.sub(r"\([^)]*\b[1-9]\d{2}\.\d[^)]*\)", "", t)  # parentheses that only list ids
    t = strip_leading_ids(re.sub(r"\s+", " ", t).strip())
    t = re.sub(r"\s+([,.;:])", r"\1", t).strip()
    topic = re.match(r"^\(([^()]{12,100})\)[:.]?\s*(.*)$", t)  # ids, then the topic in parentheses
    t = re.sub(r"^\([^()]{1,11}\)[:.]?\s*", "", t) if not topic else t
    parts = re.split(r"(?<=[.;])\s+(?=[A-Z`(\"])|:\s", t)
    head = topic.group(1) if topic else parts[0].rstrip(".;: ")
    for nxt in ([] if topic else parts[1:]):
        if len(head) >= 12:
            break
        head += ". " + nxt.rstrip(".;: ")
    if len(head) > 84:
        head = head[:84].rsplit(" ", 1)[0]
        if head.count("(") > head.count(")"):
            head = head[: head.rindex("(")]
        head = head.rstrip(",;:( ") + "..."
    if ids:
        prefix = "CR " + " ".join(ids[:3]) + (f" (+{len(ids) - 3})" if len(ids) > 3 else "") + ": "
    else:
        prefix = f"{lane}: " if lane else ""
    return prefix + head


def junk_title(title):
    """Why a title cannot stand as an issue title, or None."""
    head = title.split(": ", 1)[-1]
    if len(head) < 12:
        return "title too short"
    if head.count("(") != head.count(")") or head.endswith("("):
        return "title cut inside parentheses"
    if re.match(r"^(?:[a-z][/,.]|same\b|and\b|or\b)", head):
        return "title is a fragment"
    return None


def exact_items(lane, lines):
    items = []
    for _, text in bullets(lines):
        m = re.match(r"ISSUE:\s*(.*)", text, re.S)
        if not m:
            continue
        first, _, rest = m.group(1).partition("\n")
        fields = [f.strip() for f in first.split(" | ")]
        title, ids, fix = clean(fields[0]), [], None
        for f in fields[1:]:
            k, _, v = f.partition(":")
            if k.strip().lower() == "ids":
                ids = rule_ids(v)
            elif k.strip().lower() == "fix":
                fix = v.strip().lower().startswith(("y", "t"))
        ids = ids or rule_ids(first)
        body = rest.strip()
        if fix is None:
            fix = bool(FIX_HINT.search(body) and PATH_REF.search(body))
        items.append(Item(lane, title, ids, body, fix, True))
    return items


def tolerant_items(lane, lines):
    cands = []  # (text)
    spans = sections(lines)
    for start, stop in spans:
        cands += [t for _, t in bullets(lines, start, stop)]
        for i in range(start, stop):
            m = PARA.match(lines[i].strip())
            if m and not BULLET.match(lines[i]):
                cands.append(" ".join([m.group(1)] + _continuation(lines, i + 1)))
    for i, t in bullets(lines):
        if MENTION.search(t) and not any(a <= i < b for a, b in spans):
            cands.append(t)
    for i, line in enumerate(lines):
        m = PARA.match(line.strip())
        if m and not BULLET.match(line) and not any(a <= i < b for a, b in spans):
            cands.append(" ".join([m.group(1)] + _continuation(lines, i + 1)))
    items = []
    for text in cands:
        body = re.sub(r"^\s*(?:issues?\s+to\s+file:\s*)", "", text.strip(), flags=re.I)
        flat = clean(body)
        ids = rule_ids(flat)
        if len(flat) < MIN_BODY or not (ids or PATH_REF.search(body)):
            continue
        if NOT_DONE.search(flat) and not (FIX_HINT.search(flat) and PATH_REF.search(body)):
            continue
        fix = bool(re.search(r"\b(fix|suggested)\b", flat, re.I) and PATH_REF.search(body))
        items.append(Item(lane, title_of(body, ids, lane), ids, body, fix, False))
    return items


def _continuation(lines, i):
    out = []
    while i < len(lines) and lines[i].strip() and not BULLET.match(lines[i]) and not HEADING.match(lines[i].strip()):
        out.append(lines[i].strip())
        i += 1
    return out


def parse(text, lane):
    """The issue items of one handoff."""
    lines = text.splitlines()
    exact = exact_items(lane, lines)
    return exact if exact else tolerant_items(lane, lines)


def words(title):
    t = RULE_ID.sub(" ", re.sub(r"^CR\b", " ", title))
    return {w for w in re.findall(r"[a-z][a-z0-9_]+", t.lower()) if w not in STOP and len(w) > 1}


def similar(a, b):
    """Whether two titles read as the same issue."""
    wa, wb = words(a), words(b)
    jac = len(wa & wb) / len(wa | wb) if wa | wb else 0
    return jac >= 0.6 or difflib.SequenceMatcher(None, clean(a).lower(), clean(b).lower()).ratio() >= 0.85


def duplicate_of(item, known):
    """(number or label, reason) of the known issue that covers `item`, else None. `known` is
    [{number, title, body}]; items taken earlier in the run have a string number."""
    ids = set(item.ids)
    for k in known:
        if similar(item.title, k["title"]):
            return k["number"], "title reads alike"
        cited = set(rule_ids(k["title"] + "\n" + (k.get("body") or "")))
        if ids and len(ids & cited) * 2 >= len(ids):
            return k["number"], f"cites {len(ids & cited)} of its {len(ids)} rule ids"
    return None


def body_of(item, pr):
    pr_line = f"PR: #{pr}" if pr else "PR: not numbered yet (see the lane's pull request)"
    ids = f"Rule ids: {' '.join(item.ids)}\n" if item.ids else ""
    return f"{item.body.strip()}\n\n{ids}Source lane: {item.lane}\n{pr_line}\nFiled from the lane's handoff."


def plan(items, known):
    """(to file, [(item, skipped for)]) with `known` extended by what is taken."""
    take, skip, known = [], [], list(known)
    for it in items:
        why = junk_title(it.title)
        if why:
            skip.append((it, why))
            continue
        d = duplicate_of(it, known)
        if d:
            skip.append((it, f"duplicate of {('#' if isinstance(d[0], int) else '')}{d[0]} ({d[1]})"))
            continue
        take.append(it)
        known.append({"number": f"{it.lane} item {len(take)}", "title": it.title, "body": " ".join(it.ids)})
    return take, skip


def open_issues(repo, path):
    if path:
        with open(path) as f:
            return json.load(f)
    cmd = ["gh", "issue", "list", "--state", "open", "--limit", "1000", "--json", "number,title,body"]
    if repo:
        cmd += ["--repo", repo]
    return json.loads(subprocess.run(cmd, check=True, capture_output=True, text=True).stdout)


def file_issue(repo, item, pr):
    cmd = ["gh", "issue", "create", "--title", item.title, "--body", body_of(item, pr), "--label", item.status]
    if repo:
        cmd += ["--repo", repo]
    return subprocess.run(cmd, check=True, capture_output=True, text=True).stdout.strip()


def main(argv):
    apply_, repo, issues_json, prs, files, i = False, None, None, {}, [], 0
    while i < len(argv):
        a = argv[i]
        if a == "--apply":
            apply_ = True
        elif a in ("--repo", "--issues-json", "--pr") and i + 1 < len(argv):
            i += 1
            if a == "--repo":
                repo = argv[i]
            elif a == "--issues-json":
                issues_json = argv[i]
            else:
                lane, _, n = argv[i].partition("=")
                prs[lane] = n.lstrip("#")
        elif a.startswith("-"):
            print(__doc__)
            return 2
        else:
            files.append(a)
        i += 1
    if not files:
        print(__doc__)
        return 2
    known = open_issues(repo, issues_json)
    total = {"ready": 0, "needs-spec": 0, "dup": 0, "empty": 0}
    for path in files:
        lane = os.path.splitext(os.path.basename(path))[0]
        with open(path) as f:
            items = parse(f.read(), lane)
        take, skip = plan(items, known)
        known += [{"number": f"{lane}", "title": t.title, "body": " ".join(t.ids)} for t in take]
        print(f"== {lane}: {len(items)} parsed, {len(take)} to file, {len(skip)} skipped")
        if not items:
            total["empty"] += 1
        for t in take:
            total[t.status] += 1
            line = f"  {'FILE' if apply_ else 'would file'} [{t.status}] {t.title}"
            if apply_:
                line += f" -> {file_issue(repo, t, prs.get(lane))}"
            print(line)
        for t, why in skip:
            total["dup"] += 1
            print(f"  skip {t.title}: {why}")
    n = total["ready"] + total["needs-spec"]
    print(f"== total: {n} {'filed' if apply_ else 'to file'} ({total['ready']} ready, {total['needs-spec']} needs-spec), "
          f"{total['dup']} duplicates skipped, {total['empty']} handoffs with no issue items")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
