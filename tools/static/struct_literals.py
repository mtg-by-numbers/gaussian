"""Full literals of shared structs (#3291, Dec 8 audit guard 2).

A full `Body { targets, effects, divided }` names every field, so a new field
breaks every literal at once (#2127 step 2 edits 82 of them). A literal of a
guarded struct must end in `..Default::default()` (or another `..base`): a new
field then lands with its default and no literal changes. Called from
tools/static/ratchet.py's text checks; the baseline holds today's literals and
only shrinks.

Not literals, and not counted: the struct's own definition, `impl`/`for` heads,
`-> Body {` return types, and patterns (a `..` rest, a `let`/`match` position,
`=>`, `|`, `=` or `if` after the closing brace).
"""
import re

# Shared structs whose literals must carry a `..` base. Each derives Default.
GUARDED = ("Body",)

HEAD = re.compile(r"\b(" + "|".join(GUARDED) + r")\s*\{")
CLOSE = {"(": ")", "[": "]", "{": "}"}
BEFORE_DEF = re.compile(r"(?:\b(?:struct|enum|trait|impl|for|mod|use|dyn)|->|\bwhere)\s*(?:[\w:<>]+\s*)?$")


def group_end(code, i):
    """Index of the bracket closing the one that opens at i (len(code) if none)."""
    stack, j = [CLOSE[code[i]]], i + 1
    while j < len(code) and stack:
        if code[j] in CLOSE:
            stack.append(CLOSE[code[j]])
        elif code[j] == stack[-1]:
            stack.pop()
        j += 1
    return j


def literals(code):
    """(line, name) of each full literal of a guarded struct in comment/string-stripped code."""
    found = []
    for m in HEAD.finditer(code):
        before = code[: m.start()]
        if BEFORE_DEF.search(before[-80:]):
            continue
        end = group_end(code, m.end() - 1)
        inner = code[m.end() : end - 1]
        if re.search(r"\.\.\s*[^\s,]", inner) or re.search(r"\.\.\s*$", inner.rstrip()):
            continue  # a `..base` update, or a pattern's `..` rest
        tail = code[end:].lstrip()
        if re.match(r"(=>|\||=(?!=)|if\b)", tail):
            continue  # a pattern
        if re.search(r"\blet\s+(?:(?:Some|Ok|Err)\()?$", before.rstrip() + " "):
            continue
        found.append((code.count("\n", 0, m.start()) + 1, m.group(1)))
    return found
