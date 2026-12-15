"""lockstep.py: the gaussian-leads lockstep run over a fixed corpus, end to end, in one command.

    python3 -I tools/xengine/parity/lockstep.py run --corpus tools/xengine/parity/corpus/pairs15.toml \
        --decks DIR --gx BIN --gorge BIN [--cards DIR] [--jobs N] [--policy P ...] --out DIR \
        [--commit SHA] [--date ISO] [--publish FILE] [--known TSV]
    python3 -I tools/xengine/parity/lockstep.py digest --decks DIR [--seats 4]

Design: docs/hld/12-state-blob.md, "Cross-engine parity". The record formats are in
crates/gx-oracle/src/trace.rs and canon.rs; the per-game comparison is parity.py's.

A four-seat corpus (`seats = 4`, `corpus/pods4.toml`) names `[[pod]]` tables of four decks the same way
and plays them as one table each: the leader takes `--seats 4` (the pod directory's four `*.txt` files,
in name order, seated by `g % 4`), the follower the pod pair `fdc-common`, and both read the one
`start.jsonl` the leader wrote, whose line per game deals every seat. `games_per_pair` then counts games
per pod, and `pair` in the outputs names a pod.

A corpus file names deck pairs by file name and sha256 (the deck files hold card names, so they live
outside the repository under `--decks`, one directory per pair) and how many games each pair plays.
Pair i, in file order, plays seeds i*G+1 ..= i*G+G. For each pair and policy, gaussian deals and
leads (`--start-out`, `--facts-out`, `--trace`); the sister engine's driver follows the leader's
trace as an answer script (`-script`, `-lslog`) with the canonical-minimum payment (`-pay-min`);
parity.py compares the two traces. A deck whose digest differs from the corpus stops the run
before any game: a changed deck is a different corpus, never the same number.

The headline is identical games over the corpus's games: a game a driver failed to play or that
parity.py excluded counts against it, so the number never rises by playing fewer games. Outputs
under `--out`: `<pair>/<policy>/` (traces, lockstep log, the pair's parity.json, both drivers'
stdout), `parity-<policy>.json` (the policy's sum in parity.py's document shape, plus every first
difference with its pair and the lockstep decision counts), and `summary.json` (summary.py's
counts-only shape; `--publish FILE` writes it there too). The tool is deterministic apart from the
date, never commits a run and never reads a card name.

After the headlines it prints the known-class report (standing.py: unexplained sub-classes first,
then every `--known` row that matched nothing as `stale, remove me`). With `--publish`, the file it
replaces is the previous standing number: the summary carries the corpus name and each stale row's
run count, and the run exits 3 after writing it when a row has been stale for STALE_RUNS runs
(`PARITY STALE`) or a policy lost more than DROP_LIMIT identical games (`PARITY DROP`).
"""
import argparse
import concurrent.futures
import datetime
import hashlib
import json
import os
import subprocess
import sys
import tomllib

_HERE = os.path.dirname(os.path.abspath(__file__))
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)

import classes  # noqa: E402
import parity  # noqa: E402
import standing  # noqa: E402
import summary  # noqa: E402

LEADER, FOLLOWER = "gaussian", "gorge"
POLICIES = ("canon-fixed", "canon-random", "canon-heuristic")
# One driver process stays inside the gate's ten-minute job: a slow pair is split, never waited on.
PROCESS_TIMEOUT_S = 540
SCHEMA = "parity/lockstep/1"
# Seat count to the corpus table that lists its decks, and to the follower's pair name for the table:
# two seats are `pair-common`; four are the Commander pod pair `fdc-common`.
TABLES = {2: "pair", 4: "pod"}
FOLLOWER_PAIR = {2: "pair-common", 4: "fdc-common"}
KNOWN = os.path.join(_HERE, "known-classes.tsv")
# The exit status of a run that published its number and found a drop or an expired stale row.
ALERT = 3


class CorpusError(Exception):
    """A corpus file or deck directory that does not describe the corpus it names."""


def sha256_file(path):
    with open(path, "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()


def load_corpus(path):
    """The corpus file as {"name", "seats", "games_per_pair", "policies", "pairs": [{"id", "decks"}]}.

    A two-seat corpus lists `[[pair]]` tables of two decks, a four-seat one `[[pod]]` tables of four;
    either way each table is one entry of "pairs".
    """
    with open(path, "rb") as f:
        doc = tomllib.load(f)
    seats = doc.get("seats")
    if seats not in TABLES:
        raise CorpusError(f"{path}: seats must be 2 or 4")
    table = TABLES[seats]
    pairs = doc.get(table) or []
    games = doc.get("games_per_pair")
    if type(games) is not int or games < 1:
        raise CorpusError(f"{path}: games_per_pair must be a positive integer")
    if not pairs or len({p.get("id") for p in pairs}) != len(pairs):
        raise CorpusError(f"{path}: needs [[{table}]] tables with distinct ids")
    for p in pairs:
        decks = p.get("decks")
        if not isinstance(decks, dict) or len(decks) != seats:
            raise CorpusError(f"{path}: {table} {p.get('id')} needs {seats} decks")
    policies = doc.get("policies") or list(POLICIES)
    if any(pol not in POLICIES for pol in policies):
        raise CorpusError(f"{path}: policies must be among {', '.join(POLICIES)}")
    return {"name": doc.get("name", ""), "seats": seats, "games_per_pair": games, "policies": policies,
            "pairs": [{"id": p["id"], "decks": dict(p["decks"])} for p in pairs]}


def check_decks(corpus, decks_dir):
    """Raises CorpusError naming every deck that is missing or whose sha256 is not the corpus's."""
    bad = []
    for p in corpus["pairs"]:
        for name, want in sorted(p["decks"].items()):
            path = os.path.join(decks_dir, p["id"], name)
            got = sha256_file(path) if os.path.isfile(path) else "missing"
            if got != want:
                bad.append(f"{p['id']}/{name}: {got[:12]}, corpus {want[:12]}")
    if bad:
        raise CorpusError("decks differ from the corpus: " + "; ".join(bad))


def seeds(corpus, index):
    g = corpus["games_per_pair"]
    return list(range(index * g + 1, index * g + g + 1))


def leader_cmd(gx, deck_dir, n, policy, seats=2):
    return [gx, "--seats", str(seats), "--decks", deck_dir, "--games", str(n), "--seed-list", "seeds.txt",
            "--policy", policy, "--start-out", "start.jsonl", "--facts-out", "facts.tsv",
            "--trace", f"{LEADER}.trace", "--trace-verbose"]


def follower_cmd(gorge, cards, deck_dir, n, policy, seats=2):
    return [gorge, "-row", "canon", "-pair", FOLLOWER_PAIR[seats], "-decks", deck_dir, "-cards", cards,
            "-start", "start.jsonl", "-facts", "facts.tsv", "-policy", policy, "-games", str(n),
            "-seed-list", "seeds.txt", "-trace", f"{FOLLOWER}.trace", "-trace-verbose",
            "-script", f"{LEADER}.trace", "-lslog", f"ls-{FOLLOWER}.tsv", "-pay-min"]


def _run(cmd, cwd, log):
    with open(os.path.join(cwd, log), "w", encoding="utf-8") as out:
        try:
            return subprocess.run(cmd, cwd=cwd, stdout=out, stderr=subprocess.STDOUT,
                                  timeout=PROCESS_TIMEOUT_S).returncode
        except subprocess.TimeoutExpired:
            return "timeout"
        except OSError as err:
            out.write(f"lockstep: cannot start {cmd[0]}: {err}\n")
            return "no-start"


def lockstep_counts(path):
    """{status: rows} from a lockstep log's `C` footers; {} when the log is absent."""
    got = {}
    if os.path.isfile(path):
        with open(path, encoding="utf-8") as f:
            for line in f:
                w = line.rstrip("\n").split("\t")
                if len(w) == 3 and w[0] == "C" and w[2].isdigit():
                    got[w[1]] = got.get(w[1], 0) + int(w[2])
    return got


def run_job(job):
    """Plays one pair under one policy and compares it: {"pair", "policy", "games", "doc", "failed", "lockstep"}."""
    work = os.path.join(job["out"], job["pair"], job["policy"])
    os.makedirs(work, exist_ok=True)
    with open(os.path.join(work, "seeds.txt"), "w", encoding="utf-8") as f:
        f.write("".join(f"{s}\n" for s in job["seeds"]))
    n, deck_dir = len(job["seeds"]), os.path.join(job["decks"], job["pair"])
    res = {"pair": job["pair"], "policy": job["policy"], "games": n, "doc": None, "failed": None, "lockstep": {}}
    rc = _run(leader_cmd(job["gx"], deck_dir, n, job["policy"], job["seats"]), work, f"{LEADER}.out")
    if rc == 0:
        rc = _run(follower_cmd(job["gorge"], job["cards"], deck_dir, n, job["policy"], job["seats"]), work, f"{FOLLOWER}.out")
        who = FOLLOWER
    else:
        who = LEADER
    if rc != 0:
        res["failed"] = f"{who} {rc}"
        return res
    try:
        traces = {e: parity.parse_trace(os.path.join(work, f"{e}.trace")) for e in (LEADER, FOLLOWER)}
    except (OSError, parity.ParseError) as err:
        res["failed"] = f"trace {err}"
        return res
    res["doc"] = parity.compare(traces)
    res["lockstep"] = lockstep_counts(os.path.join(work, f"ls-{FOLLOWER}.tsv"))
    with open(os.path.join(work, "parity.json"), "w", encoding="utf-8") as f:
        f.write(json.dumps(res["doc"], indent=1, sort_keys=True) + "\n")
    return res


def _add(into, counts):
    for k, v in counts.items():
        into[k] = into.get(k, 0) + v


def merge(policy, corpus_name, results):
    """One policy's results, in pair order, summed into parity.py's document shape."""
    total = {"games_compared": 0, "identical": 0, "games_excluded": 0, "excluded_by_reason": {},
             "excluded_by_detail": {}, "class_histogram": {}}
    firsts, failed, decisions, games = [], [], {}, 0
    for r in results:
        games += r["games"]
        if r["doc"] is None:
            failed.append({"pair": r["pair"], "why": r["failed"]})
            total["games_excluded"] += r["games"]
            _add(total["excluded_by_reason"], {"driver-failed": r["games"]})
            _add(total["excluded_by_detail"].setdefault("driver-failed", {}), {r["failed"]: r["games"]})
            continue
        a = r["doc"]["all"]
        for k in ("games_compared", "identical", "games_excluded"):
            total[k] += a[k]
        _add(total["excluded_by_reason"], a["excluded_by_reason"])
        for reason, by in a.get("excluded_by_detail", {}).items():
            _add(total["excluded_by_detail"].setdefault(reason, {}), by)
        _add(total["class_histogram"], a["class_histogram"])
        for rows in a["first_divergences"].values():
            firsts += [dict(row, pair=r["pair"]) for row in rows]
        _add(decisions, r["lockstep"])
    n = total["games_compared"]
    total["identical_rate"] = round(total["identical"] / n, 6) if n else None
    total["excluded_by_reason"] = dict(sorted(total["excluded_by_reason"].items()))
    total["excluded_by_detail"] = {k: dict(sorted(v.items()))
                                   for k, v in sorted(total["excluded_by_detail"].items())}
    total["class_histogram"] = dict(sorted(total["class_histogram"].items()))
    return {"schema": SCHEMA, "corpus": corpus_name, "policy": policy, "engines": [LEADER, FOLLOWER],
            "games": games, "all": total, "first_differences": firsts, "failed": failed,
            "lockstep_decisions": dict(sorted(decisions.items()))}


def headline(doc):
    """One line: identical games over the corpus's games, then what kept the rest out."""
    a, games = doc["all"], doc["games"]
    pct = f"{100.0 * a['identical'] / games:.1f}%" if games else "n/a"
    parts = [f"{doc['policy']}: {a['identical']} of {games} games identical ({pct})",
             f"compared {a['games_compared']}"]
    if a["excluded_by_reason"]:
        parts.append("excluded " + ", ".join(f"{k} {v}" for k, v in a["excluded_by_reason"].items()))
    if a["class_histogram"]:
        parts.append("first differences " + ", ".join(f"{k} {v}" for k, v in a["class_histogram"].items()))
    d = doc["lockstep_decisions"]
    posed = sum(v for k, v in d.items() if k != "elided")
    if posed:
        parts.append(f"decisions matched {d.get('match', 0)} of {posed}")
    return "; ".join(parts)


def read_previous(path):
    """The summary a publish replaces, or None when there is none or it does not parse."""
    try:
        with open(path, encoding="utf-8") as f:
            doc = json.load(f)
    except (OSError, ValueError):
        return None
    return doc if isinstance(doc, dict) else None


def cmd_run(a):
    corpus = load_corpus(a.corpus)
    check_decks(corpus, a.decks)
    known = standing.for_corpus(classes.read_known(a.known), corpus["name"])
    # Every first difference, not parity.py's first KEEP per class: the known-class report counts them.
    parity.KEEP = classes.UNCAPPED
    cards = a.cards or os.environ.get("GORGE_CARDS", "")
    if not cards:
        raise CorpusError("--cards (or GORGE_CARDS) names the sister engine's card corpus")
    policies = a.policy or corpus["policies"]
    jobs = [{"out": os.path.abspath(a.out), "decks": os.path.abspath(a.decks), "gx": os.path.abspath(a.gx),
             "gorge": os.path.abspath(a.gorge), "cards": cards, "seats": corpus["seats"], "pair": p["id"], "policy": pol,
             "seeds": seeds(corpus, i)}
            for pol in policies for i, p in enumerate(corpus["pairs"])]
    with concurrent.futures.ThreadPoolExecutor(max_workers=max(1, a.jobs)) as pool:
        results = list(pool.map(run_job, jobs))
    docs = []
    for pol in policies:
        doc = merge(pol, corpus["name"], [r for r in results if r["policy"] == pol])
        with open(os.path.join(a.out, f"parity-{pol}.json"), "w", encoding="utf-8") as f:
            f.write(json.dumps(doc, indent=1, sort_keys=True) + "\n")
        print(headline(doc))
        docs.append((pol, doc))
    prev = read_previous(a.publish) if a.publish else None
    done = standing.complete(docs)
    rep = standing.known_report(known, standing.subclasses(docs), (prev or {}).get("stale_runs"), done)
    date = a.date or datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    doc = summary.summarize(docs, a.commit, date)
    doc.update(corpus=corpus["name"], stale_runs=rep["stale_runs"])
    lines, stale = standing.format_report(rep, done)
    print("\n".join(lines))
    alerts = standing.drops(prev, doc) + stale
    text = json.dumps(doc, indent=1, sort_keys=True) + "\n"
    for path in [os.path.join(a.out, "summary.json")] + ([a.publish] if a.publish else []):
        with open(path, "w", encoding="utf-8") as f:
            f.write(text)
    for line in alerts:
        print(line)
    return ALERT if alerts else 0


def cmd_digest(a):
    """Prints the [[pair]] (or, with --seats 4, [[pod]]) tables of a corpus file for the directories under --decks."""
    for pair in sorted(os.listdir(a.decks)):
        d = os.path.join(a.decks, pair)
        if not os.path.isdir(d):
            continue
        names = sorted(n for n in os.listdir(d) if n.endswith(".txt"))
        decks = ", ".join(f'"{n}" = "{sha256_file(os.path.join(d, n))}"' for n in names)
        print(f'[[{TABLES[a.seats]}]]\nid = "{pair}"\ndecks = {{ {decks} }}\n')
    return 0


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    r = sub.add_parser("run")
    r.add_argument("--corpus", required=True)
    r.add_argument("--decks", required=True, help="directory with one subdirectory of deck files per pair")
    r.add_argument("--gx", required=True, help="gaussian's xengine driver")
    r.add_argument("--gorge", required=True, help="the sister engine's enginebench driver")
    r.add_argument("--cards", default="", help="the sister engine's card corpus (default GORGE_CARDS)")
    r.add_argument("--policy", action="append", choices=POLICIES, help="default: the corpus's policies")
    r.add_argument("--jobs", type=int, default=4)
    r.add_argument("--out", required=True)
    r.add_argument("--commit", default="unknown", help="gaussian commit the driver was built from")
    r.add_argument("--date", default="")
    r.add_argument("--publish", default="", help="also write summary.json here; the file it replaces is the previous number")
    r.add_argument("--known", default=KNOWN, help="the known-classes table (default known-classes.tsv)")
    d = sub.add_parser("digest")
    d.add_argument("--decks", required=True)
    d.add_argument("--seats", type=int, choices=sorted(TABLES), default=2)
    a = ap.parse_args(argv)
    try:
        if a.cmd == "digest":
            return cmd_digest(a)
        os.makedirs(a.out, exist_ok=True)
        return cmd_run(a)
    except (CorpusError, OSError, ValueError, tomllib.TOMLDecodeError) as err:
        print(f"lockstep: {err}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
