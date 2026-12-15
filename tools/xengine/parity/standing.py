"""standing.py: what the standing lockstep run adds to one run's numbers: the known-class report,
stale known rows, and the drop alert. lockstep.py calls it; it runs no engine.

Design: docs/hld/12-state-blob.md, "Cross-engine parity", decisions X3 (the headline) and X7 (the
known classes). The previous standing number is the committed docs/hld/spec/parity-latest.json,
which carries the state this module keeps between runs.

Known classes (X7). Every first difference of the run, summed over its policies, has a sub-class
(class and differing field set). A sub-class that a row of known-classes.tsv matches is *known*;
any other is *unexplained*, and unexplained ones are printed first. A known row that matched
nothing in the run is *stale* ("stale, remove me"). The labels never touch the counts: the
published compared, identical and excluded numbers are computed before this module sees the run,
so a known row can never take a game out of the denominator.

Rows are scoped by corpus (the table's `corpus` column). The run reads only the rows of the corpus
it plays: those alone label a difference known and those alone can go stale. A row seen on another
corpus (the twelve 12-04 rows, `results-1204c`) keeps its evidence in the table for `classes.py m2`
over those runs, but never explains a difference here (a row the run cannot check would be a
suppression that never expires) and never counts stale here, so changing or adding a corpus never
fails a run.

A row's corpus may be a family glob such as `fuzz-partnerb-*` (the partner B fuzz corpora, whose rows live
in the private summary and are never committed with third-party content): it scopes the row to each corpus
of the family and none outside it.

Stale rows expire. The published summary carries `stale_runs`, for each stale row the number of
consecutive standing runs it has matched nothing in; a row that matches again drops out. A row
stale for STALE_RUNS runs fails the run. The counting borrows the sister farm's cordon release
(a cordon is lifted after three clean probes *where the card appeared*): only a run that could
have matched the row counts. A run in which a driver failed on any pair cannot show a row is gone
(its games were never compared), so it neither advances a count nor clears one.

STALE_RUNS is 3. The corpus and its seeds are fixed and both engines are deterministic, so a row
whose difference was fixed is stale in every run from that commit on; the count does not need to
wait out chance. The first stale run warns; the row's fixer then has two more runs, about four
hours of the two-hourly schedule (counting runs whose summary reached main), to drop the row in a
follow-up before the run goes red, and one bad driver build cannot fail the run by itself.

Drop alert. When the previous summary is of the same corpus and a policy's identical games fell
by more than DROP_LIMIT (2) from it, the run prints a `PARITY DROP` line and fails, the way the
backstop reports a red result: the scheduled run goes red with the line in its log and summary.
The number is still published, so the next run compares against it and goes green again.
"""
import fnmatch

import classes

STALE_RUNS = 3
DROP_LIMIT = 2


def row_key(row):
    """A known row's key in `stale_runs`: class (which holds no space) and fields pattern."""
    return f"{row['class']} {row['fields']}"


def subclasses(docs):
    """{(class, fields): games} over every policy's merged lockstep document: each first difference
    by class and field set, and each excluded game by reason and X detail (#3437), so an exclusion
    is known or unexplained too (X7) and stays excluded either way."""
    got = {}
    for _, doc in docs:
        for d in doc.get("first_differences") or []:
            key = (d.get("class", "?"), d.get("field", "?"))
            got[key] = got.get(key, 0) + 1
        for reason, by in ((doc.get("all") or {}).get("excluded_by_detail") or {}).items():
            for detail, n in by.items():
                got[(reason, detail)] = got.get((reason, detail), 0) + n
    return got


def complete(docs):
    """True when every pair of every policy was played: no driver failed."""
    return all(not doc.get("failed") for _, doc in docs)


def for_corpus(rows, corpus):
    """The known rows of one corpus: the only rows a standing run over it matches or judges stale.

    A row's corpus may be a family glob (`fuzz-partnerb-*`, fnmatch): it scopes the row to every corpus of the family."""
    return [r for r in rows if r.get("corpus") == corpus or ("*" in r.get("corpus", "") and fnmatch.fnmatchcase(corpus, r["corpus"]))]


def known_report(rows, counts, prev_stale, run_complete):
    """The known-class report of one run.

    rows: the run's corpus's known-classes.tsv rows (for_corpus); counts: subclasses(); prev_stale: the
    previous summary's `stale_runs`. Returns {"unexplained": [((cls, fields), n)], "known": n,
    "matched": {row key: n}, "stale_runs": {row key: runs}, "expired": [row key]}.
    """
    unexplained, known, matched = {}, 0, {}
    for (cls, fields), n in counts.items():
        hits = [r for r in rows if classes._explained([r], cls, fields)]
        if not hits:
            unexplained[(cls, fields)] = n
            continue
        known += n
        for r in hits:
            matched[row_key(r)] = matched.get(row_key(r), 0) + n
    stale = {}
    for r in rows:
        key = row_key(r)
        if key in matched:
            continue
        before = int((prev_stale or {}).get(key, 0))
        stale[key] = before + 1 if run_complete else before
    return {"unexplained": sorted(unexplained.items(), key=lambda kv: (-kv[1], kv[0])), "known": known,
            "matched": matched, "stale_runs": {k: v for k, v in sorted(stale.items()) if v > 0},
            "expired": sorted(k for k, v in stale.items() if v >= STALE_RUNS)}


def format_report(rep, run_complete):
    """(report lines, alert lines): the totals, unexplained sub-classes, then stale rows; the alerts
    name each row stale for STALE_RUNS runs."""
    stale = rep["stale_runs"]
    lines = [f"classes: {sum(n for _, n in rep['unexplained'])} unexplained first differences, "
             f"{rep['known']} known, {len(stale)} known rows stale"
             + ("" if run_complete else " (a driver failed: stale counts held)")]
    lines += [f"   unexplained {cls}:{fields} {n}" for (cls, fields), n in rep["unexplained"]]
    lines += [f"   stale, remove me: {key} (matched nothing for {runs} of {STALE_RUNS} runs)"
              for key, runs in stale.items()]
    alerts = [f"PARITY STALE {key}: matched nothing for {stale[key]} standing runs; "
              f"remove its row from known-classes.tsv" for key in rep["expired"]]
    return lines, alerts


def drops(prev, cur):
    """`PARITY DROP` lines: policies whose identical games fell by more than DROP_LIMIT since `prev`."""
    if not prev or prev.get("corpus") != cur.get("corpus"):
        return []
    lines = []
    for pol, now in sorted(cur["policies"].items()):
        was = (prev.get("policies") or {}).get(pol)
        if not isinstance(was, dict):
            continue
        games = now["compared"] + now["excluded"]
        if was.get("compared", 0) + was.get("excluded", 0) != games:
            continue
        fell = was.get("identical", 0) - now["identical"]
        if fell > DROP_LIMIT:
            lines.append(f"PARITY DROP {pol}: {was['identical']} -> {now['identical']} of {games} games "
                         f"identical (-{fell}, limit {DROP_LIMIT}) since {prev.get('commit', '?')}")
    return lines
