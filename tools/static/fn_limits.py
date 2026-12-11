"""Function-level length, nesting depth and cognitive complexity checks (#3876).

Called by tools/static/ratchet.py over non-test production Rust files (src/ and bin/,
skipping #[cfg(test)] items). Thresholds follow the workspace's p99 across 13k+ prod fns:

  fn-length      body code lines (non-blank, non-comment) > MAX_LINES (80; p99 = 80)
  fn-nesting     max control-flow nesting depth > MAX_NESTING (4; p99 = 4)
  fn-complexity  Sonar-style cognitive complexity > MAX_COMPLEXITY (25; p99 = 28)
"""
from collections import namedtuple
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import diffbudget  # noqa: E402

MAX_LINES = 80
MAX_NESTING = 4
MAX_COMPLEXITY = 25

IDENT_RE = re.compile(r"^(?:r#)?[A-Za-z_][A-Za-z0-9_]*$")
CONTROL_KW = frozenset(("if", "for", "while", "loop", "match"))
AFTER_STRUCT_TOK = frozenset(("=", "==", "!=", "&&", "||", ".", ")", ",", ";", "|", "in"))
FnMetrics = namedtuple("FnMetrics", ("name", "line", "lines", "nesting", "complexity"))


def _skip_braces(toks, open_idx, end):
    """Index of the matching `}` for `{` at `open_idx`, or -1 if unbalanced."""
    depth, k = 1, open_idx + 1
    while k < end and depth > 0:
        depth += 1 if toks[k][0] == "{" else (-1 if toks[k][0] == "}" else 0)
        k += 1
    return k - 1 if depth == 0 else -1


def _find_fn_body(toks, i, end):
    """Given toks[i] == 'fn', return (name, line, body_open, body_close) or None."""
    if i + 1 >= end or not IDENT_RE.match(toks[i + 1][0]):
        return None
    name, start_ln = toks[i + 1][0], toks[i][1]
    j, paren, brack, angle = i + 2, 0, 0, 0
    while j < end:
        tj = toks[j][0]
        if tj in ("(", ")"):
            paren = max(0, paren + (1 if tj == "(" else -1))
        elif tj in ("[", "]"):
            brack = max(0, brack + (1 if tj == "[" else -1))
        elif tj in ("<", "<<") and paren == 0 and brack == 0:
            angle += len(tj)
        elif tj in (">", ">>") and paren == 0 and brack == 0 and angle > 0:
            angle = max(0, angle - len(tj))
        elif tj in ("{", ";") and paren == 0 and brack == 0 and angle == 0:
            break
        j += 1
    if j >= end or toks[j][0] != "{":
        return None
    close = _skip_braces(toks, j, end)
    return (name, start_ln, j, close) if close >= 0 else None


def _is_struct_brace(toks, p, body_end):
    """True when `{` at p is a struct pattern/literal inside a control header, not the body."""
    prev_tok = toks[p - 1][0]
    if not ((prev_tok and prev_tok[0].isupper()) or prev_tok in (">", ">>")):
        return False
    close = _skip_braces(toks, p, body_end)
    return 0 <= close + 1 < body_end and toks[close + 1][0] in AFTER_STRUCT_TOK


def _analyze_body(toks, body_start, body_end):
    """Return (code_lines, max_nesting, cognitive_complexity) for tokens inside `{ ... }`."""
    code_lines = len({toks[idx][1] for idx in range(body_start + 1, body_end)})
    # Stack entries: (is_ctrl_block, saved_paren, saved_brack, saved_pending_ctrl)
    stack, cur_nest, max_nest, cog = [], 0, 0, 0
    pending, paren, brack, prev_bool = None, 0, 0, None
    p = body_start + 1
    while p < body_end:
        tp = toks[p][0]
        if tp == "fn" and paren == 0 and brack == 0:
            sub = _find_fn_body(toks, p, body_end)
            if sub is not None:
                p, prev_bool = sub[3] + 1, None
                continue
        if tp in ("(", ")"):
            paren, prev_bool = max(0, paren + (1 if tp == "(" else -1)), None
        elif tp in ("[", "]"):
            brack, prev_bool = max(0, brack + (1 if tp == "[" else -1)), None
        elif tp == "=>":
            pending, prev_bool = (None if pending == "if" else pending), None
        elif tp in (";", ","):
            pending, prev_bool = (None if tp == ";" else pending), None
        elif tp in ("&&", "||"):
            if tp != prev_bool:
                cog, prev_bool = cog + 1, tp
        elif tp in ("break", "continue"):
            if p + 1 < body_end and toks[p + 1][0].startswith("'") and not toks[p + 1][0].endswith("'"):
                cog += 1
            prev_bool = None
        elif tp in CONTROL_KW:
            prev_bool = None
            if tp == "if" and pending == "else":
                pending, cog = "else_if", cog + 1
            else:
                pending, cog = tp, cog + 1 + cur_nest
        elif tp == "else":
            prev_bool, pending = None, "else"
        elif tp == "{":
            prev_bool = None
            struct_brace = (
                pending in ("if", "else_if", "while", "for")
                and p > body_start + 1
                and _is_struct_brace(toks, p, body_end)
            )
            if pending is not None and not struct_brace and paren == 0 and brack == 0:
                cog += 1 if pending == "else" else 0
                stack.append((True, paren, brack, None))
                cur_nest += 1
                max_nest = max(max_nest, cur_nest)
            else:
                stack.append((False, paren, brack, pending))
            pending, paren, brack = None, 0, 0
        elif tp == "}":
            prev_bool = None
            if stack:
                is_ctrl, paren, brack, pending = stack.pop()
                cur_nest -= 1 if is_ctrl else 0
        p += 1
    return code_lines, max_nest, cog


def analyze(src):
    """Return FnMetrics for every non-#[cfg(test)] function definition with a body in `src`."""
    cfg_lines = diffbudget.cfg_test_lines(src)
    toks = list(diffbudget.lex_rust(src))
    out, n = [], len(toks)
    for i, (tok, ln) in enumerate(toks):
        if tok == "fn" and ln not in cfg_lines:
            res = _find_fn_body(toks, i, n)
            if res is not None:
                name, start_ln, bs, be = res
                out.append(FnMetrics(name, start_ln, *_analyze_body(toks, bs, be)))
    return out


def violations(src, max_lines=MAX_LINES, max_nesting=MAX_NESTING, max_complexity=MAX_COMPLEXITY):
    """Return [(check, name, line, value, limit)] for functions exceeding any limit."""
    out = []
    for m in analyze(src):
        for check, val, lim in (
            ("fn-length", m.lines, max_lines),
            ("fn-nesting", m.nesting, max_nesting),
            ("fn-complexity", m.complexity, max_complexity),
        ):
            if val > lim:
                out.append((check, m.name, m.line, val, lim))
    return out
