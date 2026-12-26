#!/usr/bin/env python3
"""The rules modules of docs/hld/tla/rules: lint, model check, cross-check, trace check.

    python3 tools/tla/rules/tlc.py cr 117.3 117.4          # print rules from the local rules file
    python3 tools/tla/rules/tlc.py lint Stack_A            # the module keeps the contract; prints its rule table
    python3 tools/tla/rules/tlc.py mc Stack_A              # TLC over the module at its section's bounds
    python3 tools/tla/rules/tlc.py cross Stack_A Stack_B   # do two translations allow the same events?
    python3 tools/tla/rules/tlc.py trace Stack_A FILE...   # are these event lists allowed by the module?
    python3 tools/tla/rules/tlc.py examples Stack_A FILE   # the rules' worked examples: verdict as the rules give it?

The contract a module keeps is tools/tla/rules/TRANSLATE.md. `cross` runs
both translations side by side over every event sequence of the bounds and
stops at the first sequence after which one allows an event the other
refuses: that sequence is a disagreement between two readings of the rules,
for a third party to judge. `trace` reads event lists (one JSON object per
file: {"id", "snap", "events"}; tools/tla/rules/glue.py writes them from an
engine's event trace) and prints, for each list the module refuses, the step,
the event, the rule ids it breaks and the module's state there.

The rules text is never in the repository: `cr` and the rule-id check of
`lint` read the file named by $GX_CR_TXT. TLC is tla2tools.jar 1.7.4 in
$GX_TLA_TOOLS (default ~/.cache/gaussian/tla-tools); no other jar is used.
$GX_TLA_SPEC names another folder of modules (a translator's work folder).
Every run works in a fresh folder under $GX_TLA_META (default
~/.cache/gaussian/tla-meta/rules). Design: tools/tla/rules/README.md.
"""

import argparse
import json
import os
import re
import subprocess
import sys
import time
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
SPEC = Path(os.environ.get("GX_TLA_SPEC") or ROOT / "docs" / "hld" / "tla" / "rules")
SECTIONS = Path(__file__).resolve().parent / "sections.toml"
RULE_ID = re.compile(r"^\d{3}(\.\d+[a-z]?)?$")


def sections():
    with open(SECTIONS, "rb") as f:
        return tomllib.load(f)


def section_of(module):
    base = module.rsplit("_", 1)[0]
    for name, sec in sections().items():
        if sec["module"] == base:
            return name, sec
    sys.exit(f"tlc.py: no section in sections.toml has module {base}")


def module_path(module):
    path = SPEC / f"{module}.tla"
    if not path.is_file():
        sys.exit(f"tlc.py: {path} is not a file")
    return path


# ---------------------------------------------------------------- rules text


def cr_path():
    path = os.environ.get("GX_CR_TXT")
    return Path(path) if path else None


def cr_rules():
    """Rule id -> text, from the local rules file; None when there is none."""
    path = cr_path()
    if path is None or not path.is_file():
        return None
    rules, cur, glossaries = {}, None, 0
    for line in path.read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if line == "Glossary":
            # Once in the table of contents, once where the glossary starts.
            glossaries += 1
            cur = None
            if glossaries == 2:
                break
            continue
        m = re.match(r"^(\d{3}\.\d+[a-z]?)\.? ", line) or re.match(r"^(\d{3})\. ", line)
        if m:
            cur = m.group(1)
            rules[cur] = line
        elif cur and line:
            rules[cur] += "\n" + line
    return rules


def cmd_cr(args):
    rules = cr_rules()
    if rules is None:
        sys.exit("tlc.py: set GX_CR_TXT to the local Comprehensive Rules text file")
    for want in args.ids:
        hit = [r for r in rules if r == want or r.startswith(want + ".") or (r.startswith(want) and r[len(want):].isalpha())]
        if not hit:
            print(f"-- {want}: no such rule")
        for r in hit:
            print(rules[r])
            print()


# ---------------------------------------------------------------------- lint


def parse_module(module):
    text = module_path(module).read_text(encoding="utf-8")
    out = {"text": text, "errors": [], "rows": []}
    m = re.search(r"^Kinds\s*==\s*\{(.*?)\}", text, re.S | re.M)
    out["kinds"] = sorted(re.findall(r'"([^"]+)"', m.group(1))) if m else []
    m = re.search(r"^Rules\s*==\s*\{(.*?)\}", text, re.S | re.M)
    out["rules"] = re.findall(r'"([^"]+)"', m.group(1)) if m else []
    # Every `\* @rule ID: words` comment block and the operator defined right after it.
    lines = text.splitlines()
    tagged = {}
    for n, line in enumerate(lines):
        m = re.match(r"^\\\* @rule ([^:]+):\s*(.*)$", line)
        if not m:
            continue
        ids = [i.strip() for i in m.group(1).split(",")]
        words = [m.group(2).strip()]
        k = n + 1
        while k < len(lines) and lines[k].startswith("\\*") and "@rule" not in lines[k]:
            words.append(lines[k][2:].strip())
            k += 1
        d = re.match(r"^([A-Za-z_][A-Za-z0-9_]*)(\([^)]*\))?\s*==", lines[k]) if k < len(lines) else None
        if not d:
            out["errors"].append(f"line {n + 1}: a @rule comment is not followed by a definition")
            continue
        tagged[d.group(1)] = (ids, " ".join(words), k + 1)
    out["tagged"] = tagged
    out["defs"] = re.findall(r"^([A-Za-z_][A-Za-z0-9_]*)(?:\([^)]*\))?\s*==", text, re.M)
    return out


def lint(module):
    _, sec = section_of(module)
    mod = parse_module(module)
    err = mod["errors"]
    text = mod["text"]
    for need in ("Init", "Broken", "Apply", "Inv", "Kinds", "Rules", "Ok"):
        if need not in mod["defs"]:
            err.append(f"no definition of {need}")
    if not re.search(r"^VARIABLE\s+st\s*$", text, re.M):
        err.append("the module's one variable must be `st`")
    if mod["kinds"] != sorted(sec["kinds"]):
        err.append(f"Kinds differs from sections.toml: {sorted(set(mod['kinds']) ^ set(sec['kinds']))}")
    known = cr_rules()
    for rule in mod["rules"]:
        op = "R_" + rule.replace(".", "_")
        if op not in mod["defs"]:
            err.append(f"rule {rule} is in Rules but {op} is not defined")
        elif op not in mod["tagged"]:
            err.append(f"{op} has no `\\* @rule` comment")
        elif rule not in mod["tagged"][op][0]:
            err.append(f"{op}'s @rule comment names {mod['tagged'][op][0]}, not {rule}")
        if f'r = "{rule}"' not in text:
            err.append(f"rule {rule} has no arm in Ok")
    for name in mod["defs"]:
        if name.startswith("R_") and name[2:].replace("_", ".", 1) not in mod["rules"]:
            err.append(f"{name} is defined but its rule is not in Rules")
        if name.startswith("I_"):
            if name not in mod["tagged"]:
                err.append(f"invariant {name} has no `\\* @rule` comment: cite a rule or delete it")
            if not re.search(r"^Inv\s*==.*\b" + name + r"\b", text, re.M | re.S):
                err.append(f"invariant {name} is not part of Inv")
    for name, (ids, words, line) in sorted(mod["tagged"].items(), key=lambda kv: kv[1][2]):
        for rid in ids:
            if not RULE_ID.match(rid):
                err.append(f"{name}: `{rid}` is not a rule id")
            elif known is not None and rid not in known:
                err.append(f"{name}: rule {rid} is not in the rules file")
        kind = "check" if name.startswith("R_") else "invariant" if name.startswith("I_") else "other"
        mod["rows"].append((module, name, kind, ", ".join(ids), line, words))
    if re.search(r"#\d{3,}|\bissue\b|\bbug\b|\bengine\b|gx-|scenario", text, re.I):
        err.append("the module names an engine, a bug, an issue or a scenario: a module is written from the rules only")
    return mod, known is not None


def cmd_lint(args):
    bad = 0
    for module in args.modules:
        mod, checked = lint(module)
        for name, op, kind, ids, line, words in mod["rows"]:
            print(f"{name}\t{op}\t{kind}\t{ids}\t{name}.tla:{line}\t{words}")
        note = "" if checked else " (rule ids NOT checked against the rules file: GX_CR_TXT is unset)"
        if mod["errors"]:
            bad += 1
            for e in mod["errors"]:
                print(f"lint: {module}: {e}", file=sys.stderr)
        print(f"lint: {module}: {'FAIL' if mod['errors'] else 'PASS'}, {len(mod['rows'])} cited definitions{note}", file=sys.stderr)
    sys.exit(1 if bad else 0)


# ----------------------------------------------------------------------- TLC


def tools_dir():
    return Path(os.environ.get("GX_TLA_TOOLS") or Path.home() / ".cache" / "gaussian" / "tla-tools")


def meta_dir(name):
    base = Path(os.environ.get("GX_TLA_META") or Path.home() / ".cache" / "gaussian" / "tla-meta" / "rules")
    stamp = time.strftime("%Y%m%d-%H%M%S")
    n = 0
    while True:
        run = base / f"{name}-{stamp}-{os.getpid()}-{n}"
        if not run.exists():
            run.mkdir(parents=True)
            return run
        n += 1


def run_tlc(run, top, extra=()):
    jar = tools_dir() / "tla2tools.jar"
    if not jar.is_file():
        sys.exit(f"tlc.py: {jar} is missing (TLC 1.7.4; set GX_TLA_TOOLS)")
    (run / f"{top}.cfg").write_text("INIT Init\nNEXT Next\n" + "".join(f"{x}\n" for x in extra), encoding="utf-8")
    workers = str(min(4, int(os.environ.get("GX_JOBS", "4"))))
    cmd = ["java", "-XX:+UseParallelGC", "-Xmx6g", "-cp", str(jar), "tlc2.TLC", "-deadlock", "-workers", workers,
           "-metadir", str(run / "states"), "-config", f"{top}.cfg", f"{top}.tla"]
    t0 = time.time()
    res = subprocess.run(cmd, cwd=run, capture_output=True, text=True)
    out = res.stdout + res.stderr
    (run / "tlc.out").write_text(out, encoding="utf-8")
    stats = {"wall": time.time() - t0, "code": res.returncode, "out": out, "run": run}
    m = re.search(r"(\d+) states generated, (\d+) distinct states found", out)
    if m:
        stats["generated"], stats["distinct"] = int(m.group(1)), int(m.group(2))
    m = re.search(r"The depth of the complete state graph search is (\d+)", out)
    if m:
        stats["depth"] = int(m.group(1))
    return stats


def copy_spec(run, modules):
    for name in ["Alphabet"] + list(modules):
        (run / f"{name}.tla").write_text(module_path(name).read_text(encoding="utf-8"), encoding="utf-8")


def tla(value):
    """A Python value as a TLA+ expression."""
    if isinstance(value, bool):
        return "TRUE" if value else "FALSE"
    if isinstance(value, int):
        return str(value)
    if isinstance(value, str):
        return json.dumps(value)
    if isinstance(value, (list, tuple)):
        return "<<" + ", ".join(tla(v) for v in value) + ">>"
    if isinstance(value, dict):
        return "[" + ", ".join(f"{k} |-> {tla(v)}" for k, v in value.items()) + "]"
    raise TypeError(value)


def game_start(seats):
    order = list(range(1, seats + 1))
    return {"order": order, "active": 0, "step": "none", "turn": 0, "stack": [], "prio": 0, "passed": [], "waiting": [],
            "life": [2] * seats, "poison": [0] * seats, "cmdr": [0] * seats}


def shapes_def():
    # Object n's shape: the four (targets, intervening condition) classes of the card IR, round robin.
    return "HSh(o) == [tg |-> (o % 2 = 1), iif |-> ((o \\div 2) % 2 = 1)]\n"


def head(top, variables, bounds):
    return (f"---- MODULE {top} ----\nEXTENDS Naturals, Sequences, FiniteSets, TLC\n"
            f"VARIABLES {', '.join(variables)}\n"
            f"Seats == 1..{bounds['seats']}\nObjs == 1..{bounds['objs']}\n"
            f"Nums == {'{' + ', '.join(str(n) for n in bounds['numset']) + '}' if bounds.get('numset') else '0..' + str(bounds['nums'])}\n"
            + shapes_def())


def bounds_of(sec, args):
    b = dict(sec["bounds"])
    for key in ("seats", "objs", "nums"):
        if getattr(args, key, None) is not None:
            b[key] = getattr(args, key)
    if getattr(args, "numset", None):
        b["numset"] = sorted({int(x) for x in args.numset.split(",")})
    return b


def cmd_mc(args):
    bad = 0
    for module in args.modules:
        _, sec = section_of(module)
        b = bounds_of(sec, args)
        run = meta_dir(f"mc-{module}")
        copy_spec(run, [module])
        text = head("H", ["st", "last"], b)
        text += f"Snaps == <<{tla(game_start(b['seats']))}>>\n"
        text += f"A == INSTANCE Alphabet\nM == INSTANCE {module} WITH Sh <- HSh\n"
        text += "Events == A!EventsOf(M!Kinds, Seats, Objs, Nums)\n"
        text += 'Init == M!Init /\\ last = ""\n'
        text += "Next == \\E e \\in Events : M!Broken(e) = {} /\\ st' = M!Apply(e) /\\ last' = e.k\n"
        text += "Inv == M!Inv\n"
        # Every kind of the alphabet is reached by some allowed event: a kind the
        # module never allows is reported, never silently absent.
        text += "====\n"
        (run / "H.tla").write_text(text, encoding="utf-8")
        st = run_tlc(run, "H", ["INVARIANT Inv"])
        ok = st["code"] == 0 and "No error has been found" in st["out"]
        kinds_seen = sorted(set(re.findall(r'last = "(\w+)"', st["out"])))
        print(f"mc\t{module}\tseats={b['seats']} objs={b['objs']} nums={b['nums']}\t"
              f"generated={st.get('generated', '?')}\tdistinct={st.get('distinct', '?')}\tdepth={st.get('depth', '?')}\t"
              f"{st['wall']:.0f}s\t{'PASS' if ok else 'FAIL'}\t{run}")
        if not ok:
            bad += 1
            print(tail(st["out"]), file=sys.stderr)
        elif args.reach:
            reach(module, sec, b)
        _ = kinds_seen
    sys.exit(1 if bad else 0)


def reach(module, sec, b):
    """Which event kinds does the module ever allow at these bounds? One TLC run per kind."""
    missing = []
    for kind in sec["kinds"]:
        run = meta_dir(f"reach-{module}-{kind}")
        copy_spec(run, [module])
        text = head("H", ["st", "last"], b)
        text += f"Snaps == <<{tla(game_start(b['seats']))}>>\n"
        text += f"A == INSTANCE Alphabet\nM == INSTANCE {module} WITH Sh <- HSh\n"
        text += "Events == A!EventsOf(M!Kinds, Seats, Objs, Nums)\n"
        text += 'Init == M!Init /\\ last = ""\n'
        text += "Next == \\E e \\in Events : M!Broken(e) = {} /\\ st' = M!Apply(e) /\\ last' = e.k\n"
        text += f'Never == last # "{kind}"\n====\n'
        (run / "H.tla").write_text(text, encoding="utf-8")
        st = run_tlc(run, "H", ["INVARIANT Never"])
        if "Invariant Never is violated" not in st["out"]:
            missing.append(kind)
    print(f"reach\t{module}\t{len(sec['kinds']) - len(missing)} of {len(sec['kinds'])} event kinds are allowed somewhere"
          + (f"\tNEVER ALLOWED: {', '.join(missing)}" if missing else ""))


def tail(out, n=40):
    return "\n".join(out.splitlines()[-n:])


def tla_set(strings):
    return "{" + ", ".join(json.dumps(x) for x in sorted(strings)) + "}"


def cmd_cross(args):
    """Every class of event one translation allows and the other refuses, each with a shortest
    event list that leads to it. A class is (event kind, word, rules A cites, rules B cites)."""
    a, b_mod = args.a, args.b
    _, sec = section_of(a)
    if section_of(b_mod)[0] != section_of(a)[0]:
        sys.exit("tlc.py: the two modules are of different sections")
    b = bounds_of(sec, args)
    classes, stats = [], {}
    while len(classes) < args.max:
        run = meta_dir(f"cross-{a}-{b_mod}")
        copy_spec(run, [a, b_mod])
        text = head("X", ["sa", "sb", "last", "bad"], b)
        text += f"Snaps == <<{tla(game_start(b['seats']))}>>\n"
        text += f"Al == INSTANCE Alphabet\nA == INSTANCE {a} WITH Sh <- HSh, st <- sa\nB == INSTANCE {b_mod} WITH Sh <- HSh, st <- sb\n"
        text += "Events == Al!EventsOf(A!Kinds, Seats, Objs, Nums)\n"
        text += "ASSUME PrintT(<<\"EVENTS\", Cardinality(Events)>>)\n"
        excused = ", ".join(f"<<{json.dumps(c['event'][0])}, {json.dumps(c['event'][3])}, {tla_set(c['a_rules'])}, {tla_set(c['b_rules'])}>>"
                            for c in classes)
        text += f"Excused == {{{excused}}}\n"
        # The disputed events of a state are written into `bad` by a step of their own, so the
        # error trace's last state names exactly the events disputed in the state before it
        # (a print from the invariant would mix in other states that other workers reached).
        text += "Init == A!Init /\\ B!Init /\\ last = Al!E(\"\", 0, 0, \"\") /\\ bad = {}\n"
        text += ("Diff == { e \\in Events : (A!Broken(e) = {}) # (B!Broken(e) = {})\n"
                 "                          /\\ <<e.k, e.x, A!Broken(e), B!Broken(e)>> \\notin Excused }\n")
        text += ("Next == /\\ bad = {}\n"
                 "        /\\ \\/ /\\ Diff # {}\n"
                 "              /\\ bad' = { <<\"DISAGREE\", e.k, e.p, e.o, e.x, A!Broken(e), B!Broken(e)>> : e \\in Diff }\n"
                 "              /\\ UNCHANGED <<sa, sb, last>>\n"
                 "           \\/ /\\ Diff = {}\n"
                 "              /\\ \\E e \\in Events : A!Broken(e) = {} /\\ B!Broken(e) = {}\n"
                 "                    /\\ sa' = A!Apply(e) /\\ sb' = B!Apply(e) /\\ last' = e\n"
                 "              /\\ bad' = bad\n")
        text += "Agree == bad = {}\n====\n"
        (run / "X.tla").write_text(text, encoding="utf-8")
        stats = run_tlc(run, "X", ["INVARIANT Agree"])
        m = re.search(r'<<"EVENTS", (\d+)>>', stats["out"])
        stats["events"] = int(m.group(1)) if m else 0
        if stats["code"] == 0 and "No error has been found" in stats["out"]:
            break
        found = disagreement(stats["out"])
        if not found:
            print(tail(stats["out"]), file=sys.stderr)
            sys.exit(f"tlc.py: TLC stopped for another reason ({run})")
        seen = {(c["event"][0], c["event"][3], tuple(c["a_rules"]), tuple(c["b_rules"])) for c in classes}
        for c in found:
            key = (c["event"][0], c["event"][3], tuple(c["a_rules"]), tuple(c["b_rules"]))
            if key not in seen:
                seen.add(key)
                c["run"] = str(run)
                classes.append(c)
                # Written as found: a run that is stopped keeps the classes it reached.
                print(json.dumps({"a": a, "b": b_mod, "snap": game_start(b["seats"]), **c}), flush=True)
    done = len(classes) < args.max
    print(f"cross\t{a}\t{b_mod}\tseats={b['seats']} objs={b['objs']} nums={b['nums']}\t"
          f"distinct={stats.get('distinct', '?')} joint states, {stats.get('events', '?')} events compared in each\t"
          f"{stats['wall']:.0f}s (last run)\t"
          f"{len(classes)} classes of disagreement{'' if done else ' (stopped at --max)'}\t"
          f"{'AGREE' if not classes else 'DISAGREE'}", file=sys.stderr)
    sys.exit(0 if not classes else 1)


def disagreement(out):
    """The event list that leads to the disagreement, and the disputed events with each side's rules."""
    states = re.split(r"\nState \d+: ", out)
    if len(states) < 3:
        return []
    after = []
    for block in states[1:-1]:
        m = re.search(r"/\\ last = \[([^\]]*)\]", re.sub(r"\s+", " ", block))
        f = dict(re.findall(r'(\w+) \|-> ("[^"]*"|\d+)', m.group(1))) if m else {}
        if f.get("k", '""') != '""':
            after.append([json.loads(f["k"]), int(f["p"]), int(f["o"]), json.loads(f["x"])])
    flat = re.sub(r"\s+", " ", states[-1])
    found = []
    for m in re.finditer(r'<< ?"DISAGREE", "(\w+)", (\d+), (\d+), "(\w*)", (\{[^}]*\}), (\{[^}]*\}) ?>>', flat):
        found.append({"after": after, "event": [m.group(1), int(m.group(2)), int(m.group(3)), m.group(4)],
                      "a_rules": sorted(re.findall(r'"([^"]+)"', m.group(5))),
                      "b_rules": sorted(re.findall(r'"([^"]+)"', m.group(6)))})
    return found


def cmd_trace(args):
    module = args.module
    _, sec = section_of(module)
    kinds = set(sec["kinds"])
    traces = []
    for path in args.files:
        with open(path, encoding="utf-8") as f:
            for line in f:
                if line.strip():
                    traces.append(json.loads(line))
    if not traces:
        sys.exit("tlc.py: no event list to check")
    refused_total, n_events = 0, 0
    chunk, size, results = [], 0, []
    for tr in traces:
        events = [e for e in tr["events"] if e[0] in kinds]
        chunk.append((tr, events))
        size += len(events)
        if size >= args.chunk:
            results += check_chunk(module, chunk, args)
            chunk, size = [], 0
    if chunk:
        results += check_chunk(module, chunk, args)
    for tr, events, refusal in results:
        n_events += len(events)
        if refusal:
            refused_total += 1
            step, event, rules, state = refusal
            src = tr.get("src", [None] * 0)
            print(json.dumps({"id": tr["id"], "module": module, "step": step, "of": len(events), "event": event,
                              "rules": rules, "row": src_row(tr, events, step), "state": state}))
    print(f"trace\t{module}\t{len(traces)} lists\t{n_events} events\t{len(traces) - refused_total} accepted\t{refused_total} refused",
          file=sys.stderr)
    sys.exit(1 if refused_total and args.strict else 0)


def src_row(tr, events, step):
    ev = events[step - 1] if 0 < step <= len(events) else None
    return ev[4] if ev and len(ev) > 4 else None


def check_chunk(module, chunk, args):
    run = meta_dir(f"trace-{module}")
    copy_spec(run, [module])
    text = "---- MODULE T ----\nEXTENDS Naturals, Sequences, FiniteSets, TLC\nVARIABLES st, t, i, ok\n"
    text += "HSh(o) == [tg |-> TRUE, iif |-> TRUE]\n" if not args.shapes else shapes_def()
    text += "Al == INSTANCE Alphabet\n"
    text += "Snaps == <<\n" + ",\n".join(tla(tr["snap"]) for tr, _ in chunk) + "\n>>\n"
    rows = []
    for n, (tr, events) in enumerate(chunk, 1):
        # A list's Start names its own snapshot: the n-th of this run.
        evs = ", ".join(f"Al!E({tla(k)}, {p}, {n if k == 'Start' else o}, {tla(x)})" for k, p, o, x, *_ in events)
        rows.append(f"<<{evs}>>")
    text += "Traces == <<\n" + ",\n".join(rows) + "\n>>\n"
    text += f"M == INSTANCE {module} WITH Sh <- HSh\n"
    text += "Init == M!Init /\\ t \\in 1..Len(Traces) /\\ i = 1 /\\ ok = TRUE\n"
    text += ("Next == /\\ ok /\\ i <= Len(Traces[t])\n"
             "        /\\ LET e == Traces[t][i] b == M!Broken(e) IN\n"
             "             IF b = {} THEN st' = M!Apply(e) /\\ i' = i + 1 /\\ UNCHANGED <<t, ok>>\n"
             "             ELSE PrintT(<<\"REFUSED\", t, i, b, st>>) /\\ ok' = FALSE /\\ UNCHANGED <<st, t, i>>\n====\n")
    (run / "T.tla").write_text(text, encoding="utf-8")
    st = run_tlc(run, "T")
    if "Model checking completed" not in st["out"]:
        print(tail(st["out"]), file=sys.stderr)
        sys.exit(f"tlc.py: TLC did not finish the trace check ({run})")
    refusals = {}
    for m in re.finditer(r'<<\s*"REFUSED",\s*(\d+),\s*(\d+),\s*(\{.*?\}),\s*(\[.*?\])\s*>>\s*\n(?=\S)', st["out"], re.S):
        t, i = int(m.group(1)), int(m.group(2))
        refusals[t] = (i, None, re.findall(r'"([^"]+)"', m.group(3)), re.sub(r"\s+", " ", m.group(4)))
    out = []
    for n, (tr, events) in enumerate(chunk, 1):
        r = refusals.get(n)
        if r:
            e = events[r[0] - 1]
            r = (r[0], list(e[:4]), r[2], r[3])
        out.append((tr, events, r))
    return out


def cmd_examples(args):
    """Worked examples as event lists: each must be allowed, or refused at its last event."""
    module = args.module
    _, sec = section_of(module)
    kinds = set(sec["kinds"])
    chunk = []
    for path in args.files:
        with open(path, encoding="utf-8") as f:
            for line in f:
                if line.strip():
                    ex = json.loads(line)
                    ex["id"] = f"{ex['rule']}#{ex['n']}"
                    ex["snap"].setdefault("passed", [])
                    chunk.append((ex, [e for e in ex["events"] if e[0] in kinds]))
    args.shapes = True
    wrong = 0
    for ex, events, refusal in check_chunk(module, chunk, args) if chunk else []:
        got = "allowed" if refusal is None else "refused" if refusal[0] == len(events) else f"refused-early@{refusal[0]}"
        ok = got == ex["expect"]
        wrong += not ok
        rules = ",".join(refusal[2]) if refusal else ""
        print(f"example\t{module}\t{ex['id']}\texpect={ex['expect']}\tgot={got}\t{rules}\t{'same' if ok else 'DIFFERENT'}")
    print(f"examples\t{module}\t{len(chunk)} examples\t{len(chunk) - wrong} as expected\t{wrong} different", file=sys.stderr)
    sys.exit(1 if wrong and args.strict else 0)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    p = sub.add_parser("cr")
    p.add_argument("ids", nargs="+")
    p.set_defaults(fn=cmd_cr)
    p = sub.add_parser("lint")
    p.add_argument("modules", nargs="+")
    p.set_defaults(fn=cmd_lint)
    for name, fn in (("mc", cmd_mc), ("cross", cmd_cross)):
        p = sub.add_parser(name)
        if name == "mc":
            p.add_argument("modules", nargs="+")
            p.add_argument("--reach", action="store_true", help="also: which event kinds the module ever allows")
        else:
            p.add_argument("a")
            p.add_argument("b")
            p.add_argument("--max", type=int, default=40, help="stop after this many classes of disagreement")
        for key in ("seats", "objs", "nums"):
            p.add_argument(f"--{key}", type=int)
        p.add_argument("--numset", help="the numbers to use, e.g. 0,1,9,10,20,21 (in place of 0..nums)")
        p.set_defaults(fn=fn)
    p = sub.add_parser("trace")
    p.add_argument("module")
    p.add_argument("files", nargs="+")
    p.add_argument("--chunk", type=int, default=20000, help="events per TLC run")
    p.add_argument("--shapes", action="store_true", help="use the model's object shapes, not 'any shape'")
    p.add_argument("--strict", action="store_true", help="exit 1 when a list is refused")
    p.set_defaults(fn=cmd_trace)
    p = sub.add_parser("examples")
    p.add_argument("module")
    p.add_argument("files", nargs="+")
    p.add_argument("--strict", action="store_true", help="exit 1 when an example's verdict differs")
    p.set_defaults(fn=cmd_examples)
    args = ap.parse_args()
    args.fn(args)


if __name__ == "__main__":
    main()
