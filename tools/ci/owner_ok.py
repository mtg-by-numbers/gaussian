#!/usr/bin/env python3
"""A protected path changes only with the owner's sign-off: the label `owner-ok`.

    GITHUB_EVENT_NAME=pull_request GITHUB_REPOSITORY=o/r GH_TOKEN=... python3 tools/ci/owner_ok.py
    GITHUB_EVENT_NAME=merge_group GITHUB_REPOSITORY=o/r GH_TOKEN=... python3 tools/ci/owner_ok.py --base SHA
    python3 tools/ci/owner_ok.py --pr 1517      # one pull request, by number, from anywhere
    python3 tools/ci/owner_ok.py --list         # the protected paths, one per line

`main` requires only two statuses, the pull request's `pr` and the merge queue's `gate`, so
nothing else stops a protected path from landing: `.mergify.yml` asks for `owner-ok` on
`queue-lab` only, and the ruleset does not ask at all. This is that check. It reads the pull
requests themselves, not the batch diff: on `pull_request` the event's own pull request, and on
`merge_group` every pull request in the group (its commits that the base does not hold yet, each
squashed one per entry, named by the `(#N)` of its subject). A pull request passes when it
changes no protected path, when it carries the label `owner-ok`, or when it is the pins bot's
own branch (`bot/pins`, authored by a bot) changing the derived pins and nothing else (the label
buys nothing there: a file that is not a derived pin fails whichever labels it carries). The
labels are read live, so adding the label and re-running the job passes. One more exemption (owner
12-08, #3486): a pull request whose protected paths are all files under crates/gx-ir/src/ that only
append to the IR (new enum variants, new trailing fields of a struct that derives Default) passes
without the label, and each file says why it was or was not exempt (`ir_exemption`, below; anything
it cannot prove needs the label). Whole [[kind]] blocks added at the end of the event catalogue,
docs/hld/spec/events.toml, are exempt the same way (#5504, `kinds_appended`). Nothing else is exempt.

PROTECTED is the one list. .github/CODEOWNERS and CONTRIBUTING.md section 4 item 3 name exactly its
entries, and test_owner_ok.py fails when either names one it lacks or lacks one it names. The other
places that name protected paths (the list tools/ci/queue.sh reads, CODEOWNERS plus .mergify.yml; the
queue condition in .mergify.yml; AGENTS.md's "Protected paths") may name fewer, never one it lacks.

The gate's own checks are protected (tools/ci/, tools/static/: tracker A3): the policy scripts that
judge a pull request (this one, benched.py, lanes.py, verdict.py, the ratchet and its baselines) must
not change unreviewed in the pull request they judge.

Each failure names every path that needs the sign-off, so the pull request says what to fix.

An API error FAILS the step (`fail closed`): a read that errors, a missing token, or an answer that
cannot be made of ends `owner-ok: FAIL api error: <reason>` and `gate: FAIL owner-ok (api error:
<reason>)`, never a pass. A check that passes whenever GitHub is down is a check anyone can wait out,
and the cost of the other choice is small: the pull request check is per pull request (the merge
queue is off, D29), so an error holds only the pull request it hit, and re-running the job once
GitHub answers clears it. (Before tracker item A2 this step failed open, warned and passed.)

In GitHub Actions (GITHUB_ACTIONS=true) the step needs GH_TOKEN or GITHUB_TOKEN in its environment;
without one it fails before any read. Elsewhere `gh` uses its own login, and a `gh` with none fails
its read, which fails the step the same way.

A run with nothing to check fails too: no base for a merge group, or a group commit that names no
pull request. Those are misconfigurations, not weather, and passing them would switch the check off
in silence (ShapeError, below).

Only `gh api` is called, through one function, so the tests pass in a fake.
"""
import argparse
import base64
import json
import os
import re
import subprocess
import sys
import tomllib

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from pins import ours  # noqa: E402

LABEL = "owner-ok"
BOT_BRANCH = "bot/pins"  # the pins bot's branch, the one exemption, and only for the derived pins
ANY_REPO = "{owner}/{repo}"  # `gh api` fills it from the checkout, so --pr works anywhere
# The protected paths: a directory ends in `/`, anything else is one file. Kept in this order as
# AGENTS.md groups them (layouts, event kinds, IR, alloc, the gate, the bench).
PROTECTED = (
    "docs/hld/layouts/",
    "crates/gx-state/src/store.rs",
    "crates/gx-state/src/event.rs",
    "crates/gx-state/src/event/emit/header_at.rs",
    "docs/hld/spec/events.toml",
    "docs/glossary.md",
    "crates/gx-ir/src/",
    "alloc/signoffs.toml",
    ".github/",
    ".mergify.yml",
    "tools/gate.sh",
    "tools/ci/",
    "tools/static/",
    "crates/gx-bench/src/",
    "docs/hld/spec/bench-baseline.json",
    "docs/hld/spec/bench-drift-reference.json",
    "docs/hld/spec/widecheck-reference.json",
    "tools/bench/regress.py",
    "tools/bench/run.py",
    "tools/bench/gate-rows.json",
)
PR_OF = re.compile(r"\(#(\d+)\)\s*$")
REF_PR = re.compile(r"^refs/pull/(\d+)/")


class ApiError(Exception):
    """The API did not answer (or answered something no check can be made of): the step fails, closed."""


class ShapeError(Exception):
    """The reads answered and there is no pull request in them to check: the step fails, with its reason."""


def entry(path):
    """The PROTECTED entry a path falls under, else None."""
    for p in PROTECTED:
        if path.startswith(p) if p.endswith("/") else path == p:
            return p
    return None


def hits(paths):
    """The paths of a change that are protected."""
    return [f for f in paths if entry(f)]


def gh_api(path):
    """The JSON documents `gh api --paginate` prints for `path`; raises ApiError with its reason."""
    try:
        p = subprocess.run(["gh", "api", "--paginate", path], capture_output=True, text=True, timeout=30)
    except (OSError, subprocess.TimeoutExpired) as err:
        raise ApiError("gh api %s: %s" % (path, err))
    if p.returncode != 0:
        raise ApiError("gh api %s: %s" % (path, p.stderr.strip()[-200:] or "no answer"))
    docs, at, dec = [], 0, json.JSONDecoder()
    text = p.stdout.strip()
    try:
        while at < len(text):
            doc, at = dec.raw_decode(text, at)
            docs.append(doc)
            while at < len(text) and text[at].isspace():
                at += 1
    except ValueError as err:  # a body that is not the JSON asked for
        raise ApiError("gh api %s: unreadable answer (%s)" % (path, err))
    return docs


def pull(repo, number, api=gh_api):
    """One pull request: its head branch, author, labels and files.

    The files are those of the head against the base branch as it is NOW (#5514): the pull request's
    own file list can be taken from the base it was opened on, and then names every protected file
    that landed on main since and that the branch merged. An answer at the compare API's file cap may
    be cut short: then the pull request's own list counts too, which only asks for more."""
    docs = api("repos/%s/pulls/%d" % (repo, number))
    doc = (docs or [None])[0]
    if not isinstance(doc, dict):
        raise ShapeError("no pull request #%d in the answer" % number)
    try:
        user = doc.get("user") or {}
        listed = [f for page in api("repos/%s/pulls/%d/files?per_page=100" % (repo, number)) or [] for f in page]
        now = current(repo, doc, api)
        merge_base = ""
        if now is not None:
            merge_base, compared = now
            listed = compared if len(compared) < COMPARE_CAP else listed + compared
        files = [f["filename"] for f in listed]
        files += [f["previous_filename"] for f in listed if f.get("previous_filename")]
        labels = [l["name"] for l in doc.get("labels") or []]
        head = (doc.get("head") or {}).get("ref", "")
        if not all(isinstance(x, str) for x in files + labels):
            raise TypeError("a file or label name that is not a string")
        found = {
            "number": number,
            "head": head,
            "author": user.get("login", ""),
            "bot": user.get("type") == "Bot",
            "labels": labels,
            "files": files,
            "status": {f["filename"]: f.get("status", "") for f in listed},
            "base_sha": (doc.get("base") or {}).get("sha", ""),
            "head_sha": (doc.get("head") or {}).get("sha", ""),
        }
        if merge_base:
            found["merge_base"] = merge_base
        return found
    except (KeyError, TypeError, AttributeError) as err:  # an answer of the wrong shape: no check can be made
        raise ApiError("pull request #%d: unreadable answer (%s: %s)" % (number, type(err).__name__, err))


COMPARE_CAP = 300  # the compare API names at most this many files


def current(repo, doc, api):
    """(merge base, files) of the head against the base branch now; None to keep the pull's list (no
    base or head named, or an answer without a merge base or a file list)."""
    base = (doc.get("base") or {}).get("ref")
    head = (doc.get("head") or {}).get("sha")
    if not base or not head:
        return None
    docs = api("repos/%s/compare/%s...%s" % (repo, base, head))
    first = (docs or [{}])[0]
    merge_base = (first.get("merge_base_commit") or {}).get("sha", "")
    files = first.get("files")
    if not merge_base or files is None:
        return None
    return merge_base, files


def members(repo, base, head, api=gh_api):
    """The pull requests of a merge group, oldest first: its commits the base branch lacks."""
    docs = api("repos/%s/compare/%s...%s" % (repo, base, head))
    out = []
    try:
        commits = [c for page in docs or [] for c in page.get("commits", [])]
        subjects = [((c.get("commit") or {}).get("message", "").splitlines() or [""])[0] for c in commits]
    except (TypeError, AttributeError) as err:
        raise ApiError("compare %s...%s: unreadable answer (%s: %s)" % (base[:9], head[:9], type(err).__name__, err))
    for c, subject in zip(commits, subjects):
        m = PR_OF.search(subject)
        if not m:
            raise ShapeError("commit %s of the group names no pull request: %r"
                             % (c.get("sha", "?")[:9], subject[:80]))
        if int(m.group(1)) not in out:
            out.append(int(m.group(1)))
    if not out:
        raise ShapeError("the group %s...%s holds no commit that names a pull request" % (base[:9], head[:9]))
    return out


def verdict(p):
    """(kind, paths) for one pull request.

    ok        nothing protected changed
    label     it carries the owner's sign-off
    pins      the pins bot's branch, and every file a derived pin
    append    unlabelled, and every protected path an append-only IR file (ir_exemption, in p["ir"])
    protected it changes these protected paths without the label (an exempt IR file not named)
    bot       the pins bot's branch, and these files are not derived pins
    """
    if p["head"] == BOT_BRANCH and p["bot"]:
        off = [f for f in p["files"] if not ours(f)]
        return ("bot" if off else "pins"), off
    if LABEL in p["labels"]:
        return "label", []
    changed = hits(p["files"])
    if not changed:
        return "ok", []
    left = [f for f in changed if not p.get("ir", {}).get(f, (False,))[0]]
    return ("protected", left) if left else ("append", changed)


def report(pulls):
    """(passed, lines): one line per pull request, and the failure that names every path."""
    lines, bad = [], []
    for p in pulls:
        kind, paths = verdict(p)
        who = "#%d (%s)" % (p["number"], p["head"] or "a deleted branch")
        if kind == "ok":
            lines.append("owner-ok: %s changes no protected path" % who)
        elif kind == "label":
            lines.append("owner-ok: %s carries %s" % (who, LABEL))
        elif kind == "append":
            lines.append("owner-ok: %s changes protected paths only by appending to the IR or the event "
                         "catalogue (owner 12-08, #3486; #5504), "
                         "so it needs no %s:" % (who, LABEL))
        elif kind == "pins":
            lines.append("owner-ok: %s is the pins bot's branch (%s) and changes the derived pins only"
                         % (who, p["author"]))
        elif kind == "protected":
            bad.append(p["number"])
            lines.append("owner-ok: %s changes %d protected %s, which need%s the owner's sign-off and the label %s:"
                         % (who, len(paths), "path" if len(paths) == 1 else "paths",
                            "s" if len(paths) == 1 else "", LABEL))
            lines += ["owner-ok:   " + f for f in paths]
        elif kind == "bot":
            bad.append(p["number"])
            lines.append("owner-ok: %s is the pins bot's branch (%s), where only the derived pins may change "
                         "(tools/ci/pins.py); %s also need%s the owner's sign-off and the label %s:"
                         % (who, p["author"], "this file" if len(paths) == 1 else "these files",
                            "s" if len(paths) == 1 else "", LABEL))
            lines += ["owner-ok:   " + f for f in paths]
        for f, (ok, why) in sorted(p.get("ir", {}).items()):
            lines.append("owner-ok:   %s %s: %s" % ("exempt" if ok else "not exempt", f, why))
    if bad:
        lines.append("owner-ok: FAIL %s need%s the owner's sign-off and the label %s: the owner adds it, then "
                     "this job is re-run." % (", ".join("#%d" % n for n in bad),
                                              "s" if len(bad) == 1 else "", LABEL))
    else:
        lines.append("owner-ok: ok, no protected path landed without %s" % LABEL)
    return not bad, lines


# --- The append-only IR exemption (owner 12-08, #3486) ----------------------------------------------
#
# A pull request whose only protected changes are files under IR_DIR, each of which only appends to
# the IR (new enum variants; new fields at the end of a struct that derives Default), passes without
# the label. The proof is on the token streams of the file at the merge base and at the head: put
# every matched enum or struct body of the head back to its base body, after checking the head body is
# the base body plus whole new variants or appended fields, and the head must then BE the base, token
# for token (comments included; whitespace aside). Anything this does not understand, a read that
# fails, a renamed, added or removed file, a reworded or moved variant, a changed match arm or a new
# item, leaves the file needing the label: the exemption fails closed, never open.

IR_DIR = "crates/gx-ir/src/"
EVENTS = "docs/hld/spec/events.toml"
MULTI = ("..=", "...", "->", "=>", "::", "..", "==", "!=", "&&", "||")
TOKEN = re.compile(r"""
    (?P<space>\s+)
  | (?P<line>//[^\n]*)
  | (?P<raw>(?:br|cr|r)(?P<hash>\#*)"(?:.|\n)*?"(?P=hash))
  | (?P<str>[bc]?"(?:\\.|[^"\\])*")
  | (?P<char>b?'(?:\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F]{1,6}\}|.)|[^'\\\n])')
  | (?P<life>'(?:r\#)?[^\W\d]\w*)
  | (?P<ident>(?:r\#)?[^\W\d]\w*)
  | (?P<num>\d[\w]*(?:\.\d[\w]*)?)
  | (?P<punct>\.\.=|\.\.\.|->|=>|::|\.\.|==|!=|&&|\|\||[-+*/%^!&|=<>@.,;:\#$?~(){}\[\]])
""", re.X)


class Unsure(Exception):
    """The file is not provably append-only: it needs the label, for this reason."""


def lex(text):
    """The file's tokens, comments kept, whitespace dropped; Unsure on anything it does not know."""
    out, at = [], 0
    while at < len(text):
        if text.startswith("/*", at):  # block comments nest in Rust
            depth, i = 0, at
            while i < len(text):
                if text.startswith("/*", i):
                    depth, i = depth + 1, i + 2
                elif text.startswith("*/", i):
                    depth, i = depth - 1, i + 2
                    if depth == 0:
                        break
                else:
                    i += 1
            if depth:
                raise Unsure("an unterminated block comment")
            out.append(text[at:i])
            at = i
            continue
        m = TOKEN.match(text, at)
        if not m:
            raise Unsure("a character the reader does not know (%r)" % text[at])
        if m.lastgroup != "space":
            out.append(m.group().rstrip())
        at = m.end()
    return out


def is_comment(tok):
    return tok.startswith("//") or tok.startswith("/*")


def chunks(body):
    """A body's top-level comma-separated parts (each without its comma; empty parts dropped)."""
    out, cur, depth, angle = [], [], 0, 0
    for tok in body:
        if tok in ("(", "[", "{"):
            depth += 1
        elif tok in (")", "]", "}"):
            depth -= 1
        elif depth == 0 and tok == "<":
            angle += 1
        elif depth == 0 and tok == ">":
            angle -= 1
        if depth < 0 or angle < 0:
            raise Unsure("a body whose brackets the reader cannot balance")
        if tok == "," and depth == 0 and angle == 0:
            if cur:
                out.append(cur)
            cur = []
        else:
            cur.append(tok)
    if depth or angle:
        raise Unsure("a body whose brackets the reader cannot balance")
    if cur:
        out.append(cur)
    return out


def strip_attrs(part):
    """A variant or field without its leading doc comments, comments and attributes."""
    i = 0
    while i < len(part):
        if is_comment(part[i]):
            i += 1
        elif part[i] == "#" and i + 1 < len(part) and part[i + 1] == "[":
            depth, i = 0, i + 1
            while i < len(part):
                depth += {"[": 1, "]": -1}.get(part[i], 0)
                i += 1
                if depth == 0:
                    break
        else:
            break
    return part[i:]


def name_of(part):
    """The name a variant or field declares: its first identifier after attributes and visibility."""
    rest = strip_attrs(part)
    i = 0
    if rest[:1] == ["pub"]:
        i = 1
        if rest[1:2] == ["("]:
            i = rest.index(")", 1) + 1 if ")" in rest else len(rest)
    return rest[i] if i < len(rest) else "?"


def items(toks):
    """Every braced `enum` or `struct`: (kind, name, n-th of that kind and name, attrs, open, close).

    attrs are the tokens of its outer attributes and doc comments; open and close index its braces."""
    out, seen = [], {}
    for i, tok in enumerate(toks):
        if tok not in ("enum", "struct") or i + 1 >= len(toks):
            continue
        name = toks[i + 1]
        if not re.match(r"^(?:r#)?[^\W\d]\w*$", name):
            continue
        j, angle = i + 2, 0
        while j < len(toks):
            t = toks[j]
            if t == "<":
                angle += 1
            elif t == ">":
                angle -= 1
            elif angle == 0 and t in ("{", "(", ";"):
                break
            j += 1
        if j >= len(toks) or toks[j] != "{":
            continue  # a unit or tuple struct: no body this exemption reads
        depth, k = 0, j
        while k < len(toks):
            depth += {"{": 1, "}": -1}.get(toks[k], 0)
            if depth == 0:
                break
            k += 1
        if depth:
            raise Unsure("the body of %s %s never closes" % (tok, name))
        s = i  # walk back over visibility, attributes and doc comments
        while s > 0 and toks[s - 1] in ("pub", "crate", "super", "self", "in", "(", ")") or (
                s > 0 and is_comment(toks[s - 1])):
            s -= 1
        while s > 0 and toks[s - 1] == "]":
            depth, a = 0, s - 1
            while a >= 0:
                depth += {"]": 1, "[": -1}.get(toks[a], 0)
                if depth == 0:
                    break
                a -= 1
            if a <= 0 or toks[a - 1] != "#":
                break
            s = a - 1
            while s > 0 and is_comment(toks[s - 1]):
                s -= 1
        key = (tok, name)
        seen[key] = seen.get(key, 0) + 1
        out.append((tok, name, seen[key], toks[s:i], j, k))
    return out


def derives_default(attrs):
    """Whether the attributes hold a `#[derive(...)]` that names Default."""
    for i, tok in enumerate(attrs):
        if tok == "derive" and i > 0 and attrs[i - 1] == "[":
            depth, j = 0, i + 1
            while j < len(attrs):
                depth += {"(": 1, ")": -1}.get(attrs[j], 0)
                if attrs[j] == "Default" and depth == 1:
                    return True
                if depth == 0 and j > i + 1:
                    break
                j += 1
    return False


def appended(kind, name, attrs, old, new):
    """The names a head body adds to its base body; Unsure unless it only appends."""
    was, now = chunks(old), chunks(new)
    if kind == "struct":
        if now[:len(was)] != was:
            raise Unsure("struct %s changes, reorders or removes a field (only new fields at its end are "
                         "append-only)" % name)
        added = now[len(was):]
        if added and not derives_default(attrs):
            raise Unsure("struct %s gains a field but does not derive Default, so the field is not defaulted"
                         % name)
        return [name_of(p) for p in added]
    if now[:len(was)] != was:
        at = next((i for i, (x, y) in enumerate(zip(was, now)) if x != y), min(len(was), len(now)))
        if at < len(was) and was[at:] == now[at + 1:][:len(was) - at]:
            raise Unsure("enum %s gains %s before %s (a variant goes at the end: a variant in the middle "
                         "shifts the derived order, hash and index encodings of those after it)"
                         % (name, name_of(now[at]), name_of(was[at])))
        raise Unsure("enum %s changes, reorders or removes variant %s" % (name, name_of(was[min(at, len(was) - 1)])))
    added = now[len(was):]
    if any("$" in p for p in added):
        raise Unsure("enum %s is a macro template" % name)
    return [name_of(p) for p in added]


def append_only(old_text, new_text):
    """What the head appends, as ["enum E: A, B", "struct S: f"]; raises Unsure when it does more."""
    old, new = lex(old_text), lex(new_text)
    old_items = {(k, n, c): (a, o, e) for k, n, c, a, o, e in items(old)}
    out, rebuilt, at = [], [], 0
    for kind, name, nth, attrs, open_, close in items(new):
        base = old_items.get((kind, name, nth))
        if base is None or open_ < at:
            continue  # a new item: left in, so the comparison below refuses it
        _, bo, be = base
        names = appended(kind, name, attrs, old[bo + 1:be], new[open_ + 1:close])
        if names:
            out.append("%s %s: %s" % (kind, name, ", ".join(names)))
            rebuilt += new[at:open_ + 1] + old[bo + 1:be]
            at = close
    rebuilt += new[at:]
    if rebuilt != old:
        raise Unsure("it changes more than new variants and fields (a new item, a changed line of code, "
                     "a moved or edited comment, or a rename)")
    if not out:
        raise Unsure("it appends no variant or field (an edit, not an append)")
    return out


def appendable(path):
    """Whether a protected file may be exempt when it only appends: the IR and the event catalogue."""
    return path.startswith(IR_DIR) or path == EVENTS


def kinds_appended(old_text, new_text):
    """What the head appends to the event catalogue; raises Unsure when it does more (#5504).

    The head's text begins with the base's, byte for byte, and what it parses to differs only by new
    entries at the end of the [[kind]] list: a new line inside the last block parses as a changed kind."""
    if not new_text.startswith(old_text):
        raise Unsure("it changes text before the end of the file (only whole [[kind]] blocks at the end are "
                     "appended)")
    try:
        old, new = tomllib.loads(old_text), tomllib.loads(new_text)
    except tomllib.TOMLDecodeError as err:
        raise Unsure("it is not TOML (%s)" % err)
    was, now = old.pop("kind", []), new.pop("kind", [])
    if old != new:
        raise Unsure("it changes something other than the [[kind]] list")
    if now[:len(was)] != was:
        raise Unsure("it changes, reorders or removes a kind, or adds one before the last")
    added = now[len(was):]
    if not added:
        raise Unsure("it appends no kind (an edit, not an append)")
    return ["kind: " + ", ".join(str(k.get("name", "?")) for k in added)]


def ir_exemption(repo, p, api):
    """{path: (True, what it appends) or (False, why not)} for the appendable files of a pull request."""
    found = {}
    for f, status in p.get("status", {}).items():
        if not appendable(f) or not entry(f):
            continue
        if status != "modified":
            found[f] = (False, "it is %s, not modified in place" % status)
            continue
        try:
            if "merge_base" not in p:
                docs = api("repos/%s/compare/%s...%s" % (repo, p["base_sha"], p["head_sha"]))
                p["merge_base"] = ((docs or [{}])[0].get("merge_base_commit") or {}).get("sha", "")
                if not p["merge_base"]:
                    raise ApiError("the compare of #%d names no merge base" % p["number"])
            check = kinds_appended if f == EVENTS else append_only
            found[f] = (True, "; ".join(check(content(repo, f, p["merge_base"], api),
                                                    content(repo, f, p["head_sha"], api))))
        except Unsure as why:
            found[f] = (False, str(why))
        except (ApiError, KeyError, ValueError, TypeError) as err:
            found[f] = (False, "its text could not be read (%s): re-run to retry" % err)
    return found


def content(repo, path, ref, api):
    """The text of one file at one commit, through the contents API."""
    docs = api("repos/%s/contents/%s?ref=%s" % (repo, path, ref))
    doc = (docs or [None])[0]
    if not isinstance(doc, dict) or doc.get("encoding") != "base64":
        raise ApiError("no base64 content for %s at %s" % (path, ref[:9]))
    return base64.b64decode(doc.get("content", "")).decode("utf-8")


def pr_number(env):
    """The pull request of this run, from --pr or the run's ref."""
    m = REF_PR.match(env.get("GITHUB_REF", ""))
    if not m:
        raise ShapeError("not a pull request run (GITHUB_REF is %r): pass --pr N" % env.get("GITHUB_REF", ""))
    return int(m.group(1))


def head_sha():
    p = subprocess.run(["git", "rev-parse", "HEAD"], capture_output=True, text=True)
    if p.returncode != 0:
        raise ApiError("cannot read HEAD: %s" % (p.stderr.strip()[-200:] or "git failed"))
    return p.stdout.strip()


def main(argv=None, env=None, api=gh_api):
    env = os.environ if env is None else env
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--base", default="", help="the commit the group or the pull request builds on")
    ap.add_argument("--pr", type=int, help="the pull request to check (default: the event's own)")
    ap.add_argument("--event", help="pull_request or merge_group (default: GITHUB_EVENT_NAME)")
    ap.add_argument("--head", help="the merge group's head commit (default: HEAD)")
    ap.add_argument("--list", action="store_true", help="print the protected paths and exit")
    a = ap.parse_args(argv)
    if a.list:
        print("\n".join(PROTECTED))
        return 0
    event = a.event or env.get("GITHUB_EVENT_NAME", "")
    repo = env.get("GITHUB_REPOSITORY") or ANY_REPO
    group = event == "merge_group" and not a.pr
    if not group and not (a.pr or event == "pull_request"):
        print("owner-ok: SKIP no pull request here (set GITHUB_EVENT_NAME or --pr N)")
        return 0
    try:
        if env.get("GITHUB_ACTIONS") == "true" and not (env.get("GH_TOKEN") or env.get("GITHUB_TOKEN")):
            raise ApiError("no GH_TOKEN or GITHUB_TOKEN in the step's environment")
        if group:
            if not a.base:
                raise ShapeError("a merge group needs --base: the commit the group builds on")
            numbers = members(repo, a.base, a.head or head_sha(), api)
            print("owner-ok: the group %s...%s holds %s" % (
                a.base[:9], (a.head or "HEAD")[:9], ", ".join("#%d" % n for n in numbers)))
        else:
            numbers = [a.pr or pr_number(env)]
        pulls = [pull(repo, n, api) for n in numbers]
    except ApiError as err:
        # Fail closed (tracker A2): a check that passes when GitHub errors is one anyone can wait out.
        print("::error title=owner-ok::api error: %s" % err)
        print("owner-ok: FAIL api error: %s" % err)
        print("owner-ok: a GitHub error never passes this check; re-run the job once GitHub answers")
        print("gate: FAIL owner-ok (api error: %s)" % err)
        return 1
    except ShapeError as err:
        print("::error title=owner-ok::%s" % err)
        print("owner-ok: FAIL %s" % err)
        return 1
    for p in pulls:
        if verdict(p)[0] == "protected" and all(appendable(f) for f in hits(p["files"])):
            p["ir"] = ir_exemption(repo, p, api)
    passed, lines = report(pulls)
    if passed:
        print("\n".join(lines))
        return 0
    print("\n".join(lines[:-1]))
    print("::error title=owner-ok::%s" % lines[-1].removeprefix("owner-ok: FAIL "))
    print(lines[-1])
    return 1


if __name__ == "__main__":
    sys.exit(main())
