"""Tests for the parity phase, chance filter, and trace_hash validity in perf-compare-run.py.

    python3 -I -m unittest tools/xengine/parity/test_parity_run.py
"""
import contextlib
import hashlib
import importlib.util
import io
import json
import os
import stat
import subprocess
import sys
import tempfile
import types
import unittest
from unittest import mock
import warnings

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, "..", "..", ".."))
RUN_PY = os.path.join(REPO, "tools", "xengine", "gorge-side", "files", "scripts", "perf-compare-run.py")
PARITY_PY = os.path.join(HERE, "parity.py")

MOCK_ENGINE = r'''#!/usr/bin/env python3
import hashlib, json, os, struct, sys

FNV_OFF = 0xCBF29CE484222325
FNV_PRI = 0x00000100000001B3
MASK64 = 0xFFFFFFFFFFFFFFFF

def fnv(h, b):
    for x in b:
        h = ((h ^ x) * FNV_PRI) & MASK64
    return h

def roll_line(h, ln):
    return fnv(h, ln.encode("utf-8") + b"\n")

def parse_deck(p):
    cards = []
    for raw in open(p):
        ln = raw.strip()
        if not ln or ln.startswith("#") or ln.lower() in ("commander", "deck"):
            continue
        sp = ln.find(" ")
        if sp > 0 and ln[:sp].isdigit():
            cards.extend([ln[sp + 1:].strip()] * int(ln[:sp]))
        else:
            cards.append(ln)
    return cards

name = os.environ["MOCK_NAME"]
cfg = json.loads(os.environ.get("MOCK_CFG", "{}"))

def bump(path):
    n = 0
    if path:
        if os.path.exists(path):
            try:
                n = int(open(path).read().strip() or "0")
            except ValueError:
                n = 0
        with open(path, "w") as fh:
            fh.write(str(n + 1))
    return n

invocation = bump(cfg.get("state"))

args = sys.argv[1:]
under_perf = os.environ.get("MOCK_PERF_ACTIVE") == "1"
if cfg.get("argv_log"):
    with open(cfg["argv_log"], "a") as fh:
        fh.write(json.dumps({"name": name, "argv": args, "under_perf": under_perf}) + "\n")
if cfg.get("fail_if_run"):
    print(f"mock {name}: must not run", file=sys.stderr)
    sys.exit(99)
opts = {}
i = 0
while i < len(args):
    k = args[i].lstrip("-")
    if k in ("check", "trace-verbose", "pay-trace"):
        opts[k] = True
        i += 1
    else:
        opts[k] = args[i + 1]
        i += 2

seats = int(opts.get("seats", "4"))
decks_dir = opts.get("decks", "")
deck_files = sorted(f for f in os.listdir(decks_dir) if f.endswith(".txt")) if decks_dir and os.path.isdir(decks_dir) else []

if cfg.get("deck_log"):
    h = hashlib.sha256()
    for fn in deck_files:
        h.update(fn.encode("utf-8"))
        with open(os.path.join(decks_dir, fn), "rb") as fh:
            h.update(fh.read())
    with open(cfg["deck_log"], "a") as fh:
        fh.write(h.hexdigest() + "\n")

if opts.get("census"):
    c_out = opts["census-out"]
    os.makedirs(c_out, exist_ok=True)
    rows = ["deck_id\tcard\tcopies\tcommander\tstatus\tclass\tclasses\treason"]
    in_dir = opts["census"]
    for fn in sorted(os.listdir(in_dir)):
        if not fn.endswith(".json"):
            continue
        stem = os.path.splitext(fn)[0]
        d = json.load(open(os.path.join(in_dir, fn)))
        for entry in d.get("cards", []):
            if entry["name"] in cfg.get("census_refuse", []):
                rows.append(f"{stem}\t{entry['name']}\t{entry['count']}\t0\tnot_lowered\tmock\tmock\tmock census refusal")
    with open(os.path.join(c_out, "blockers.tsv"), "w") as fh:
        fh.write("\n".join(rows) + "\n")
    sys.exit(0)

if opts.get("write"):
    w_out = opts["write"]
    os.makedirs(w_out, exist_ok=True)
    rows = ["deck\tcard\tcopies\treplacement\twhy"]
    in_dir = opts["decks"]
    for fn in sorted(os.listdir(in_dir)):
        if not fn.endswith(".json"):
            continue
        stem = os.path.splitext(fn)[0]
        d = json.load(open(os.path.join(in_dir, fn)))
        for entry in d.get("cards", []):
            if entry["name"] in cfg.get("subst_refuse", []):
                rows.append(f"{stem}\t{entry['name']}\t{entry['count']}\tPlains\tmock pod substitution")
    with open(os.path.join(w_out, "substitutions.tsv"), "w") as fh:
        fh.write("\n".join(rows) + "\n")
    sys.exit(0)

if opts.get("check"):
    for f in deck_files:
        stem = os.path.splitext(f)[0]
        for card in sorted(set(parse_deck(os.path.join(decks_dir, f)))):
            if card in cfg.get("check_chance", []):
                print(f"{stem}\t{card}\tchance: shuffles library")
            if card in cfg.get("check_refuse", []):
                print(f"{stem}\t{card}\tunsupported mock card")
    sys.exit(0)

games = int(opts.get("games", "0"))
policy = opts.get("policy", "canon-fixed")

if seats in cfg.get("exit2_seats", []):
    print(f"mock {name}: canonical driver does not take {seats} seats", file=sys.stderr)
    sys.exit(2)

trace_path = opts.get("trace", "")
start_out = opts.get("start-out", "")
facts_out = opts.get("facts-out", "")
facts_in = opts.get("facts", "")
start_in = opts.get("start", "")

has_heuristic = policy == "canon-heuristic"
skip_heuristic = has_heuristic and name in ("third-party", "third-party-lto")
if skip_heuristic and not cfg.get("accept_heuristic"):
    print(f"mock {name}: canon-heuristic unsupported", file=sys.stderr)
    sys.exit(2)
if has_heuristic:
    if not facts_in or not os.path.isfile(facts_in):
        print(f"mock {name}: canon-heuristic needs facts file", file=sys.stderr)
        sys.exit(2)

if facts_out:
    flines = ["# facts/1 engine=gaussian commit=mock"]
    for df in deck_files[:seats]:
        cards = parse_deck(os.path.join(decks_dir, df))
        for idx in range(len(cards)):
            flines.append(f"{df}\t{idx}\t2\t02")
    with open(facts_out, "w") as fh:
        fh.write("\n".join(flines) + "\n")

if start_out:
    lines = []
    decks_loaded = [parse_deck(os.path.join(decks_dir, f)) for f in deck_files[:seats]]
    for g in range(games):
        st_seats = []
        for s in range(seats):
            df = deck_files[(s + g) % seats]
            n_cards = len(decks_loaded[(s + g) % seats])
            st_seats.append({
                "deck": df,
                "commanders": [0] if seats == 4 else [],
                "hand": list(range(1 if seats == 4 else 0, (8 if seats == 4 else 7))),
                "library": list(range(8 if seats == 4 else 7, n_cards)),
            })
        lines.append(json.dumps({"schema": 1, "game": g, "seed": g + 1, "first": g % seats,
                                 "life": 40 if seats == 4 else 20, "seats": st_seats}, separators=(",", ":")))
    with open(start_out, "w") as fh:
        fh.write("\n".join(lines) + ("\n" if lines else ""))
    start_sha = hashlib.sha256(open(start_out, "rb").read()).hexdigest()
    start_games = [json.loads(l) for l in lines]
elif start_in:
    raw = open(start_in, "rb").read()
    start_sha = hashlib.sha256(raw).hexdigest()
    start_games = [json.loads(l) for l in raw.decode().splitlines() if l.strip()]
    if games >= 0:
        start_games = start_games[:games]
    games = len(start_games)
else:
    start_sha = "0" * 64
    start_games = []

def mock_view_bytes(mulligans):
    # Minimal valid BotView v1 bytes: 0-seat empty projection (turn,step,active,prio + 6 u16 counts)
    # + version=1, seat=0, mulligans, 4 empty lists.
    proj = struct.pack("<HBBBHHHHHH", 1, 0, 0, 0, 0, 0, 0, 0, 0, 0)
    return proj + struct.pack("<BBBHHHH", 1, 0, mulligans, 0, 0, 0, 0)

decks_map = {os.path.splitext(f)[0]: parse_deck(os.path.join(decks_dir, f)) for f in deck_files}
out_lines = [f"# engine={name} commit=mock policy={policy} view=masked start={start_sha} seats={seats}"]
fold = FNV_OFF
for g in range(games):
    roll = FNV_OFF
    s0 = f"S\t{g}\t0\t0000000000000001"
    roll = roll_line(roll, s0)
    out_lines.append(s0)
    if policy == "canon-heuristic":
        mull = 1 if (cfg.get("diverge_botview") and g == 0) else 0
        vb = mock_view_bytes(mull)
        vh = fnv(FNV_OFF, vb)
        out_lines.append(f"B\t{g}\t0\t{vh:016x}")
        if opts.get("trace-verbose"):
            out_lines.append(f"U\t{g}\t0\t{vb.hex()}")
    # Cast the card at this invocation's deck position: a test that wants a new chance card
    # on every parity round gives a fresh position per invocation.
    positions = cfg.get("cast_positions") or [1]
    ref = 16 + int(positions[invocation % len(positions)])
    act = (0x30 << 56) | (ref << 40) | 1
    chosen = 1 if (cfg.get("diverge_policy") and policy == "canon-random" and g == 0) else 0
    if cfg.get("corrupt_perf") and not trace_path and policy == cfg["corrupt_perf"]:
        act ^= 1
    d0 = f"D\t{g}\t0\t0\t0\t0000000000000000\t2\t00000000000000aa\t{chosen}\t{act:016x}"
    roll = roll_line(roll, d0)
    out_lines.append(d0)
    # Emit X chance if the cast card is in runtime_chance list.
    if g < len(start_games):
        sd = start_games[g]["seats"][0]
        order = sd["commanders"] + sd["hand"] + sd["library"]
        stem = os.path.splitext(os.path.basename(sd["deck"]))[0]
        cast_card = decks_map[stem][order[1]]
        if cast_card in cfg.get("runtime_chance", []) or cfg.get("chance_always"):
            out_lines.append(f"X\t{g}\t1\tchance\trandom result after the deal")
    e0 = f"E\t{g}\t0\t5\t1\t2\t0"
    roll = roll_line(roll, e0)
    out_lines.append(e0)
    fold = fnv(fold, struct.pack("<Q", roll))

if trace_path:
    with open(trace_path, "w") as fh:
        fh.write("\n".join(out_lines) + "\n")
    # XPAY5: a follower writes the windows whose leader offered a different source set
    # beside its trace, one `g k seat leader-only follower-only` line each.
    if "--pay-follow" in args or "-pay-follow" in args:
        with open(trace_path + ".offer.tsv", "w") as fh:
            fh.write("#\tg\tk\tseat\tref-only-leader\tref-only-follower\n")
            fh.write("0\t0\t0\t0114:U\t-\n")
if opts.get("digest"):
    with open(opts["digest"], "w") as fh:
        for g in range(games):
            fh.write(f"{g+1}\t5\t2\t1\t1\t40,40,40,40\t0\n")

secs = cfg["perf_secs"] if (under_perf and "perf_secs" in cfg) else 0.001 * max(games, 1)
summary = {
    "engine": name, "policy": policy, "games": games, "turns": games * 5,
    "decisions": games, "secs": secs, "stalls": 0,
    "trace_hash": f"{fold:016x}",
}
# The two ways a follower counts the payments it did not choose itself: gaussian's
# top-level key and gorge's `detail` struct (canon_payfollow.go).
if "--pay-follow" in args:
    # one shape per driver: gaussian's top-level key, gorge's `detail` struct
    summary["pay_policy_diff"] = 1
    summary["pay_offer_diff"] = 1
elif "-pay-follow" in args:
    summary["detail"] = {"PayPolicyDiff": 2, "PayOfferDiff": 1, "Follow": 0}
print(json.dumps(summary))
'''


MOCK_PERF = r'''#!/usr/bin/env bash
# Minimal `perf stat` stand-in: marks wrapped commands with MOCK_PERF_ACTIVE=1, runs
# the command, then reports fixed instruction and cycle counts.
out=""
cmd=()
while [[ $# -gt 0 ]]; do
	case "$1" in
		-o) out=$2; shift 2 ;;
		--) shift; cmd=("$@"); break ;;
		*) shift ;;
	esac
done
rc=0
if [[ ${#cmd[@]} -gt 0 ]]; then
	MOCK_PERF_ACTIVE=1 "${cmd[@]}" || rc=$?
fi
line_i="${MOCK_PERF_INSTRUCTIONS:-123456789}"
line_c="${MOCK_PERF_CYCLES:-987654321}"
if [[ -n "$out" ]]; then
	printf '%s,,instructions:u,0,100.00,\n%s,,cycles:u,0,100.00,\n' "$line_i" "$line_c" >"$out"
else
	printf '%s,,instructions:u,0,100.00,\n%s,,cycles:u,0,100.00,\n' "$line_i" "$line_c" >&2
fi
exit "$rc"
'''


def dir_digest(path):
    """Digest of a deck directory, hashed the way the mock engine's `deck_log` hashes it."""
    h = hashlib.sha256()
    for fn in sorted(f for f in os.listdir(path) if f.endswith(".txt")):
        h.update(fn.encode("utf-8"))
        with open(os.path.join(path, fn), "rb") as fh:
            h.update(fh.read())
    return h.hexdigest()


def write_mock_perf(dirpath):
    path = os.path.join(dirpath, "perf")
    with open(path, "w") as fh:
        fh.write(MOCK_PERF)
    os.chmod(path, os.stat(path).st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)
    return path


def make_wrapper(dirpath, name, cfg):
    path = os.path.join(dirpath, f"mock-{name}")
    body = (
        "#!/usr/bin/env bash\n"
        f"export MOCK_NAME={name}\n"
        f"export MOCK_CFG='{json.dumps(cfg)}'\n"
        f"exec {sys.executable} -I '{os.path.join(dirpath, 'mock_engine.py')}' \"$@\"\n"
    )
    with open(path, "w") as fh:
        fh.write(body)
    os.chmod(path, os.stat(path).st_mode | stat.S_IXUSR)
    return path


def write_standin_decks(decks_dir, extra_cards=None, seats=4):
    os.makedirs(decks_dir, exist_ok=True)
    basics = ["Plains", "Island", "Swamp", "Mountain"]
    for i in range(seats):
        b = basics[i % len(basics)]
        lines = []
        if seats == 4:
            lines += ["Commander", f"1 Standin Leader {i + 1}", "Deck"]
        cards = list(extra_cards or [])
        while len(cards) < 10:
            cards.append(f"Standin Relic {i + 1}-{len(cards)}")
        for c in cards:
            lines.append(f"1 {c}")
        lines.append(f"10 {b}")
        with open(os.path.join(decks_dir, f"deck-{i + 1}.txt"), "w") as fh:
            fh.write("\n".join(lines) + "\n")


def write_sub_decks_and_corpus(decks_dir, cards_dir, stems=("001", "002", "004", "005"), extra_cards=None):
    os.makedirs(decks_dir, exist_ok=True)
    cf = os.path.join(cards_dir, "cardsfolder")
    os.makedirs(cf, exist_ok=True)
    basics = ["Plains", "Island", "Swamp", "Mountain"]
    all_cards = set()
    for i, stem in enumerate(stems):
        b = basics[i % len(basics)]
        cmd = f"Standin Leader {i + 1}"
        cards = list(extra_cards or [])
        while len(cards) < 10:
            cards.append(f"Standin Relic {i + 1}-{len(cards)}")
        txt_lines = ["Commander", f"1 {cmd}", "", "Deck"]
        json_cards = [{"count": 1, "name": cmd}]
        all_cards.add((cmd, False))
        for c in cards:
            txt_lines.append(f"1 {c}")
            json_cards.append({"count": 1, "name": c})
            all_cards.add((c, False))
        txt_lines.append(f"10 {b}")
        json_cards.append({"count": 10, "name": b})
        all_cards.add((b, True))
        with open(os.path.join(decks_dir, f"{stem}-sub.txt"), "w") as fh:
            fh.write("\n".join(txt_lines) + "\n")
        doc = {"name": f"{stem}-sub", "format": "commander", "commander": cmd, "cards": json_cards}
        with open(os.path.join(decks_dir, f"{stem}-sub.json"), "w") as fh:
            json.dump(doc, fh, indent=2)
            fh.write("\n")
    for name, is_land in all_cards:
        slug = "".join(ch if ch.isalnum() or ch in " -" else "" for ch in name.lower()).strip()
        slug = "_".join(slug.replace("-", " ").split())
        ldir = os.path.join(cf, slug[0])
        os.makedirs(ldir, exist_ok=True)
        with open(os.path.join(ldir, slug + ".txt"), "w") as fh:
            fh.write(f"Name:{name}\nTypes:{'Basic Land' if is_land else 'Creature'}\n")


class ParityRunTests(unittest.TestCase):
    def setUp(self):
        spike = os.path.join(REPO, ".spike")
        os.makedirs(spike, exist_ok=True)
        self.tmp = tempfile.TemporaryDirectory(dir=spike, prefix="test-parity-run-")
        self.root = self.tmp.name
        with open(os.path.join(self.root, "mock_engine.py"), "w") as fh:
            fh.write(MOCK_ENGINE)

    def tearDown(self):
        self.tmp.cleanup()

    def run_pcr(self, *args, env=None):
        return subprocess.run(
            [sys.executable, "-I", RUN_PY, *args],
            capture_output=True, text=True, env=env,
        )

    def test_parity_and_perf_valid_rows(self):
        decks = os.path.join(self.root, "decks")
        out = os.path.join(self.root, "out")
        write_standin_decks(decks, seats=4)
        gx = make_wrapper(self.root, "gaussian", {})
        go = make_wrapper(self.root, "gorge", {})
        di = make_wrapper(self.root, "dirac", {"diverge_policy": True})
        tp = make_wrapper(self.root, "third-party", {})

        r = self.run_pcr(
            "--parity", "--out", out, "--decks", decks,
            "--parity-py", PARITY_PY, "--games", "2", "--parity-games", "6",
            "--rounds", "2", "--sweep", "1", "--instructions", "none",
            f"gaussian={gx}", f"gorge={go}", f"dirac={di}", f"third-party={tp}",
        )
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("skipping third-party", r.stdout)

        # Verify expected parity artefacts.
        for rel in ("start.jsonl", "facts.tsv", "excluded.tsv",
                    "parity-fixed.json", "parity-random.json", "parity-heuristic.json", "results.json"):
            self.assertTrue(os.path.isfile(os.path.join(out, rel)), f"missing {rel}")
        for eng in ("gaussian", "gorge", "dirac"):
            for tag in ("fixed", "random", "heuristic"):
                self.assertTrue(os.path.isfile(os.path.join(out, "parity", f"{eng}.{tag}.trace")))

        with open(os.path.join(out, "results.json"), encoding="utf-8") as fh:
            doc = json.load(fh)
        self.assertIn("parity", doc)
        self.assertEqual(doc["parity"]["canon-fixed"]["all"]["identical_rate"], 1.0)
        self.assertEqual(doc["parity"]["canon-random"]["all"]["class_histogram"], {"policy": 1})
        self.assertEqual(doc["parity"]["canon-heuristic"]["all"]["identical_rate"], 1.0)
        self.assertIn("third-party", doc["parity"]["skipped_engines"])
        self.assertIn("third-party", doc["parity"]["canon-heuristic"]["skipped_engines"])
        self.assertEqual(sorted(doc["summary_by_policy"].keys()), ["canon-fixed", "canon-random"])
        for pol in ("canon-fixed", "canon-random"):
            for eng in ("gaussian", "gorge", "dirac"):
                row = doc["summary_by_policy"][pol][eng]
                self.assertTrue(row["valid"])
                self.assertEqual(row["status"], "valid")
                self.assertEqual(len(row["trace_hash"]), 16)
                self.assertIsNotNone(row["wall_ns_per_game"])

        rep = self.run_pcr("report", "--out", out)
        self.assertEqual(rep.returncode, 0, rep.stderr)
        self.assertIn("## Parity", rep.stdout)
        self.assertIn("canon-fixed", rep.stdout)
        self.assertIn("canon-random", rep.stdout)
        self.assertIn("canon-heuristic", rep.stdout)

    def test_mismatched_trace_hash_marked_different_game(self):
        decks = os.path.join(self.root, "decks")
        out = os.path.join(self.root, "out")
        write_standin_decks(decks, seats=4)
        gx = make_wrapper(self.root, "gaussian", {})
        go = make_wrapper(self.root, "gorge", {"corrupt_perf": "canon-fixed"})
        di = make_wrapper(self.root, "dirac", {})

        r = self.run_pcr(
            "--parity", "--out", out, "--decks", decks,
            "--parity-py", PARITY_PY, "--games", "2", "--parity-games", "6",
            "--rounds", "1", "--sweep", "1", "--instructions", "none",
            "--perf-policies", "canon-fixed",
            f"gaussian={gx}", f"gorge={go}", f"dirac={di}",
        )
        self.assertEqual(r.returncode, 0, r.stderr)
        with open(os.path.join(out, "results.json"), encoding="utf-8") as fh:
            doc = json.load(fh)
        go_row = doc["summary"]["gorge"]
        self.assertFalse(go_row["valid"])
        self.assertEqual(go_row["status"], "different game")
        self.assertIsNone(go_row["wall_ns_per_game"])
        # parity.py --perf must leave out the invalid gorge row.
        p_go = doc["parity"]["canon-fixed"]["per_engine"]["gorge"]
        self.assertIsNone(p_go.get("us_per_canonical_decision"))
        p_gx = doc["parity"]["canon-fixed"]["per_engine"]["gaussian"]
        self.assertIsNotNone(p_gx.get("us_per_canonical_decision"))

        rep = self.run_pcr("report", "--out", out)
        self.assertEqual(rep.returncode, 0, rep.stderr)
        self.assertIn("**different game**", rep.stdout)

    def test_dynamic_chance_filter_drops_and_reruns(self):
        decks = os.path.join(self.root, "decks")
        out = os.path.join(self.root, "out")
        write_standin_decks(decks, extra_cards=["Chance Charm"], seats=4)
        gx = make_wrapper(self.root, "gaussian", {"runtime_chance": ["Chance Charm"]})
        go = make_wrapper(self.root, "gorge", {})
        di = make_wrapper(self.root, "dirac", {})

        r = self.run_pcr(
            "--parity-only", "--out", out, "--decks", decks,
            "--parity-py", PARITY_PY, "--parity-games", "4",
            f"gaussian={gx}", f"gorge={go}", f"dirac={di}",
        )
        self.assertEqual(r.returncode, 0, r.stderr)
        with open(os.path.join(out, "excluded.tsv"), encoding="utf-8") as fh:
            excl = fh.read()
        self.assertIn("Chance Charm", excl)
        with open(os.path.join(out, "results.json"), encoding="utf-8") as fh:
            doc = json.load(fh)
        cf = doc["parity"]["chance_filter"]
        self.assertTrue(cf["passed_60pct"])
        self.assertGreaterEqual(cf["excluded_count"], 1)
        self.assertEqual(doc["parity"]["canon-fixed"]["all"]["identical_rate"], 1.0)
        self.assertEqual(doc["parity"]["canon-fixed"]["all"]["games_excluded"], 0)

    def test_chance_filter_stops_below_60_percent_nonland(self):
        decks = os.path.join(self.root, "decks")
        out = os.path.join(self.root, "out")
        # 6 of 11 nonlands (including commander) flagged via --check => 5/11 = 45.5% < 60%.
        flagged = [f"Chance Card {k}" for k in range(6)]
        write_standin_decks(decks, extra_cards=flagged, seats=4)
        gx = make_wrapper(self.root, "gaussian", {"check_chance": flagged})
        go = make_wrapper(self.root, "gorge", {})

        r = self.run_pcr(
            "--parity-only", "--out", out, "--decks", decks,
            "--parity-py", PARITY_PY, "--parity-games", "2",
            f"gaussian={gx}", f"gorge={go}",
        )
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("60.0%", r.stderr)
        self.assertIn("Tape", r.stderr)
        self.assertTrue(os.path.isfile(os.path.join(out, "excluded.tsv")))

    def test_sub_decks_pass_check_skip_chance_filter_and_report_chance(self):
        decks = os.path.join(self.root, "sub-decks")
        cards_dir = os.path.join(self.root, "cards")
        out = os.path.join(self.root, "out")
        write_sub_decks_and_corpus(decks, cards_dir, extra_cards=["Standin Spark"])
        gx = make_wrapper(self.root, "gaussian", {"runtime_chance": ["Standin Spark"]})
        go = make_wrapper(self.root, "gorge", {})
        di = make_wrapper(self.root, "dirac", {})

        r = self.run_pcr(
            "--parity-only", "--seats", "4", "--out", out, "--decks", decks,
            "--cards", cards_dir, "--parity-py", PARITY_PY, "--parity-games", "4",
            f"gaussian={gx}", f"gorge={go}", f"dirac={di}",
        )
        self.assertEqual(r.returncode, 0, r.stderr + "\n" + r.stdout)
        self.assertFalse(os.path.exists(os.path.join(out, "parity", "decks")))
        with open(os.path.join(out, "results.json"), encoding="utf-8") as fh:
            doc = json.load(fh)
        par = doc["parity"]
        self.assertTrue(par["deck_check"]["passed"])
        self.assertTrue(par["chance_filter"]["skipped"])
        self.assertEqual(par["chance_excluded_by_engine"]["canon-fixed"]["gaussian"], 4)
        self.assertEqual(par["chance_excluded_by_engine"]["canon-fixed"]["gorge"], 0)
        self.assertEqual(par["chance_excluded_by_engine"]["canon-fixed"]["dirac"], 0)
        self.assertEqual(par["canon-fixed"]["all"]["excluded_by_reason"].get("chance"), 4)

    def test_sub_decks_refusal_exits_3_and_prints_subs_command(self):
        decks = os.path.join(self.root, "sub-decks")
        cards_dir = os.path.join(self.root, "cards")
        out = os.path.join(self.root, "out")
        write_sub_decks_and_corpus(decks, cards_dir, extra_cards=["Standin Blocker"])
        gx = make_wrapper(self.root, "gaussian", {"check_refuse": ["Standin Blocker"]})
        go = make_wrapper(self.root, "gorge", {})
        di = make_wrapper(self.root, "dirac", {})

        r = self.run_pcr(
            "--parity-only", "--seats", "4", "--out", out, "--decks", decks,
            "--cards", cards_dir, "--parity-py", PARITY_PY, "--parity-games", "4",
            f"gaussian={gx}", f"gorge={go}", f"dirac={di}",
        )
        self.assertEqual(r.returncode, 3, r.stderr + "\n" + r.stdout)
        self.assertIn("refused gorge: 0 cards", r.stdout)
        self.assertIn("refused dirac: 0 cards", r.stdout)
        self.assertIn("refused gaussian: 1 cards", r.stdout)
        self.assertIn("python3 -I tools/decks/subs.py --lists <precon ids dir> --stems 001,002,004,005", r.stdout)
        self.assertIn("--exclude " + os.path.join(out, "deck-check", "work", "refusals", "gaussian.tsv"), r.stdout)
        self.assertFalse(os.path.exists(os.path.join(out, "start.jsonl")))
        self.assertFalse(os.path.exists(os.path.join(out, "parity")))

    def test_sub_decks_dpod_substitutions_tsv_exits_3(self):
        decks = os.path.join(self.root, "sub-decks")
        cards_dir = os.path.join(self.root, "cards")
        out = os.path.join(self.root, "out")
        write_sub_decks_and_corpus(decks, cards_dir, extra_cards=["Standin Subbed"])
        gx = make_wrapper(self.root, "gaussian", {})
        go = make_wrapper(self.root, "gorge", {})
        # Census reports 0 blockers; only dpod -write substitutions.tsv has a data row.
        di = make_wrapper(self.root, "dirac", {"subst_refuse": ["Standin Subbed"]})

        r = self.run_pcr(
            "--parity-only", "--seats", "4", "--out", out, "--decks", decks,
            "--cards", cards_dir, "--parity-py", PARITY_PY, "--parity-games", "4",
            f"gaussian={gx}", f"gorge={go}", f"dirac={di}",
        )
        self.assertEqual(r.returncode, 3, r.stderr + "\n" + r.stdout)
        self.assertIn("refused dirac: 1 cards", r.stdout)
        self.assertIn("--exclude " + os.path.join(out, "deck-check", "work", "refusals", "dirac.tsv"), r.stdout)
        self.assertFalse(os.path.exists(os.path.join(out, "start.jsonl")))

    def test_heuristic_invocations_facts_verbose_and_botview(self):
        decks = os.path.join(self.root, "decks")
        out = os.path.join(self.root, "out-plain")
        out_v = os.path.join(self.root, "out-verbose")
        argv_log = os.path.join(self.root, "argv.jsonl")
        write_standin_decks(decks, seats=4)
        gx = make_wrapper(self.root, "gaussian", {"argv_log": argv_log})
        go = make_wrapper(self.root, "gorge", {"argv_log": argv_log})
        di = make_wrapper(self.root, "dirac", {"argv_log": argv_log, "diverge_botview": True})

        r = self.run_pcr(
            "--parity-only", "--seats", "4", "--out", out, "--decks", decks,
            "--parity-py", PARITY_PY, "--parity-games", "4",
            f"gaussian={gx}", f"gorge={go}", f"dirac={di}",
        )
        self.assertEqual(r.returncode, 0, r.stderr + "\n" + r.stdout)
        skip_line = "third-party: canon-heuristic skipped (two-seat driver, no bot view yet; owner question D-XB2)"
        self.assertIn(skip_line, r.stdout)

        # Verify invocation order and flags.
        with open(argv_log, encoding="utf-8") as fh:
            calls = [json.loads(ln) for ln in fh if ln.strip()]
        parity_calls = [c for c in calls if "--policy" in c["argv"]]
        self.assertEqual(
            [(c["name"], c["argv"][c["argv"].index("--policy") + 1]) for c in parity_calls],
            [
                ("gaussian", "canon-fixed"), ("gorge", "canon-fixed"), ("dirac", "canon-fixed"),
                ("gaussian", "canon-random"), ("gorge", "canon-random"), ("dirac", "canon-random"),
                ("gaussian", "canon-heuristic"), ("gorge", "canon-heuristic"), ("dirac", "canon-heuristic"),
            ],
        )
        # Dealing step emits both start.jsonl and facts.tsv.
        deal_argv = parity_calls[0]["argv"]
        self.assertIn("--start-out", deal_argv)
        self.assertEqual(deal_argv[deal_argv.index("--start-out") + 1], os.path.join(out, "start.jsonl"))
        self.assertIn("--facts-out", deal_argv)
        self.assertEqual(deal_argv[deal_argv.index("--facts-out") + 1], os.path.join(out, "facts.tsv"))

        # Heuristic step passes --facts to gaussian and -facts to gorge/dirac.
        h_calls = {c["name"]: c["argv"] for c in parity_calls[6:9]}
        facts_tsv = os.path.join(out, "facts.tsv")
        self.assertEqual(h_calls["gaussian"][h_calls["gaussian"].index("--facts") + 1], facts_tsv)
        self.assertEqual(h_calls["gorge"][h_calls["gorge"].index("-facts") + 1], facts_tsv)
        self.assertEqual(h_calls["dirac"][h_calls["dirac"].index("-facts") + 1], facts_tsv)
        for eng in ("gaussian", "gorge", "dirac"):
            self.assertEqual(
                h_calls[eng][h_calls[eng].index("--trace") + 1],
                os.path.join(out, "parity", f"{eng}.heuristic.trace"),
            )
            self.assertNotIn("--trace-verbose", h_calls[eng])

        # Plain run writes B records and no U records.
        with open(os.path.join(out, "parity", "gaussian.heuristic.trace"), encoding="utf-8") as fh:
            gx_trace = fh.read()
        self.assertIn("\nB\t0\t0\t", gx_trace)
        self.assertNotIn("\nU\t", gx_trace)

        # parity-heuristic.json records botview divergence and third-party skip.
        with open(os.path.join(out, "parity-heuristic.json"), encoding="utf-8") as fh:
            ph = json.load(fh)
        self.assertEqual(ph["all"]["class_histogram"], {"botview": 1})
        self.assertEqual(
            ph["skipped_engines"].get("third-party"),
            "two-seat driver, no bot view yet; owner question D-XB2",
        )

        # Verbose run writes U records so parity.py names the differing botview field.
        rv = self.run_pcr(
            "--parity-only", "--seats", "4", "--trace-verbose", "--out", out_v, "--decks", decks,
            "--parity-py", PARITY_PY, "--parity-games", "4",
            f"gaussian={gx}", f"gorge={go}", f"dirac={di}",
        )
        self.assertEqual(rv.returncode, 0, rv.stderr + "\n" + rv.stdout)
        with open(os.path.join(out_v, "parity", "gaussian.heuristic.trace"), encoding="utf-8") as fh:
            gx_vtrace = fh.read()
        self.assertIn("\nU\t0\t0\t", gx_vtrace)
        with open(os.path.join(out_v, "results.json"), encoding="utf-8") as fh:
            vdoc = json.load(fh)
        bv_first = vdoc["parity"]["canon-heuristic"]["all"]["first_divergences"]["botview"][0]
        self.assertEqual(bv_first["field"], "mulligans")

    def test_two_seat_third_party_skipped_only_for_heuristic(self):
        decks = os.path.join(self.root, "decks2")
        out = os.path.join(self.root, "out2")
        write_standin_decks(decks, seats=2)
        gx = make_wrapper(self.root, "gaussian", {})
        go = make_wrapper(self.root, "gorge", {})
        di = make_wrapper(self.root, "dirac", {})
        tp = make_wrapper(self.root, "third-party", {})

        r = self.run_pcr(
            "--parity-only", "--seats", "2", "--out", out, "--decks", decks,
            "--parity-py", PARITY_PY, "--parity-games", "4",
            f"gaussian={gx}", f"gorge={go}", f"dirac={di}", f"third-party={tp}",
        )
        self.assertEqual(r.returncode, 0, r.stderr + "\n" + r.stdout)
        self.assertIn(
            "third-party: canon-heuristic skipped (two-seat driver, no bot view yet; owner question D-XB2)",
            r.stdout,
        )
        with open(os.path.join(out, "results.json"), encoding="utf-8") as fh:
            doc = json.load(fh)
        self.assertIn("third-party", doc["parity"]["canon-fixed"]["engines"])
        self.assertIn("third-party", doc["parity"]["canon-random"]["engines"])
        self.assertNotIn("third-party", doc["parity"]["canon-heuristic"]["engines"])
        self.assertIn("third-party", doc["parity"]["canon-heuristic"]["skipped_engines"])
        self.assertFalse(os.path.exists(os.path.join(out, "parity", "third-party.heuristic.trace")))

    def test_dry_run_prints_invocations_without_running_engines(self):
        decks = os.path.join(self.root, "decks")
        out = os.path.join(self.root, "out-dry")
        seeds = os.path.join(self.root, "seeds.txt")
        write_standin_decks(decks, seats=4)
        with open(seeds, "w", encoding="utf-8") as fh:
            fh.write("1\n2\n3\n4\n")
        gx = make_wrapper(self.root, "gaussian", {"fail_if_run": True})
        go = make_wrapper(self.root, "gorge", {"fail_if_run": True})
        di = make_wrapper(self.root, "dirac", {"fail_if_run": True})

        r = self.run_pcr(
            "--parity", "--dry-run", "--seats", "4", "--seed-list", seeds,
            "--out", out, "--decks", decks, "--parity-py", PARITY_PY,
            f"gaussian={gx}", f"gorge={go}", f"dirac={di}",
        )
        self.assertEqual(r.returncode, 0, r.stderr + "\n" + r.stdout)
        txt = r.stdout
        self.assertIn(f"--start-out {os.path.join(out, 'start.jsonl')}", txt)
        self.assertIn(f"--facts-out {os.path.join(out, 'facts.tsv')}", txt)
        self.assertIn(f"--policy canon-heuristic --seed-list", txt)
        self.assertIn(f"--facts {os.path.join(out, 'facts.tsv')}", txt)
        self.assertIn(f"-facts {os.path.join(out, 'facts.tsv')}", txt)
        self.assertIn(
            "third-party: canon-heuristic skipped (two-seat driver, no bot view yet; owner question D-XB2)",
            txt,
        )
        self.assertIn(f"--trace gaussian={os.path.join(out, 'parity', 'gaussian.heuristic.trace')}", txt)
        self.assertIn(f"--trace gorge={os.path.join(out, 'parity', 'gorge.heuristic.trace')}", txt)
        self.assertIn(f"--trace dirac={os.path.join(out, 'parity', 'dirac.heuristic.trace')}", txt)
        self.assertIn(f"--out {os.path.join(out, 'parity-heuristic.json')}", txt)
        self.assertFalse(os.path.exists(os.path.join(out, "start.jsonl")))
        # The default is `--payment own`: no payment flag on any leader.
        self.assertNotIn("--pay-trace", txt)
        self.assertNotIn("-pay-follow", txt)

    def test_dry_run_payment_follow_lists_five_runs_per_batch(self):
        decks = os.path.join(self.root, "decks")
        out = os.path.join(self.root, "out-dry-pay")
        seeds = os.path.join(self.root, "seeds.txt")
        write_standin_decks(decks, seats=4)
        with open(seeds, "w", encoding="utf-8") as fh:
            fh.write("1\n2\n")
        gx = make_wrapper(self.root, "gaussian", {"fail_if_run": True})
        go = make_wrapper(self.root, "gorge", {"fail_if_run": True})
        di = make_wrapper(self.root, "dirac", {"fail_if_run": True})

        r = self.run_pcr(
            "--parity", "--dry-run", "--payment", "follow", "--seats", "4",
            "--seed-list", seeds, "--out", out, "--decks", decks, "--parity-py", PARITY_PY,
            f"gaussian={gx}", f"gorge={go}", f"dirac={di}",
        )
        self.assertEqual(r.returncode, 0, r.stderr + "\n" + r.stdout)
        runs = [ln for ln in r.stdout.splitlines() if "--policy canon-fixed" in ln]
        self.assertEqual(len(runs), 5, r.stdout)
        # Leaders first, then each leader's follower; gaussian deals the start.
        self.assertTrue(runs[0].startswith(gx + " "), runs)
        self.assertIn("--pay-trace", runs[0])
        self.assertTrue(runs[1].startswith(go + " "), runs)
        self.assertIn("-pay-trace", runs[1])
        self.assertTrue(runs[2].startswith(di + " "), runs)
        # The flags only: the checkout's own path may hold "pay-".
        self.assertEqual([a for a in runs[2].split() if a.startswith("-") and "pay-" in a], [], runs[2])
        gorge_trace = os.path.join(out, "parity", "gorge.fixed.trace")
        gaussian_trace = os.path.join(out, "parity", "gaussian.fixed.trace")
        self.assertTrue(runs[3].startswith(gx + " "), runs)
        self.assertIn(f"--pay-follow {gorge_trace}", runs[3])
        self.assertIn(os.path.join(out, "parity", "gaussian-f.fixed.trace"), runs[3])
        self.assertTrue(runs[4].startswith(go + " "), runs)
        self.assertIn(f"-pay-follow {gaussian_trace}", runs[4])
        self.assertIn(os.path.join(out, "parity", "gorge-f.fixed.trace"), runs[4])
        # Each direction is one comparison; the merged document carries both.
        gorge_lead = [ln for ln in r.stdout.splitlines() if "dir-gorge-lead-fixed" in ln]
        gaussian_lead = [ln for ln in r.stdout.splitlines() if "dir-gaussian-lead-fixed" in ln]
        self.assertEqual(len(gorge_lead), 1, r.stdout)
        self.assertEqual(len(gaussian_lead), 1, r.stdout)
        for eng in ("gorge", "dirac", "gaussian-f"):
            self.assertIn(f"--trace {eng}=", gorge_lead[0])
        self.assertNotIn("--trace gaussian=", gorge_lead[0])
        for eng in ("gaussian", "gorge-f"):
            self.assertIn(f"--trace {eng}=", gaussian_lead[0])
        self.assertIn(f"merge -> {os.path.join(out, 'parity-fixed.json')}", r.stdout)
        self.assertFalse(os.path.exists(os.path.join(out, "start.jsonl")))

    def test_payment_follow_runs_leaders_then_followers_and_merges_directions(self):
        decks = os.path.join(self.root, "decks")
        out = os.path.join(self.root, "out-pay")
        argv_log = os.path.join(self.root, "argv-pay.jsonl")
        write_standin_decks(decks, seats=4)
        gx = make_wrapper(self.root, "gaussian", {"argv_log": argv_log})
        go = make_wrapper(self.root, "gorge", {"argv_log": argv_log})
        di = make_wrapper(self.root, "dirac", {"argv_log": argv_log})

        r = self.run_pcr(
            "--parity-only", "--payment", "follow", "--seats", "4", "--out", out,
            "--decks", decks, "--parity-py", PARITY_PY, "--parity-games", "4",
            "--perf-policies", "canon-fixed",
            f"gaussian={gx}", f"gorge={go}", f"dirac={di}",
        )
        self.assertEqual(r.returncode, 0, r.stderr + "\n" + r.stdout)
        with open(argv_log, encoding="utf-8") as fh:
            calls = [json.loads(ln) for ln in fh if ln.strip()]
        fixed = [c for c in calls if "--policy" in c["argv"]
                 and c["argv"][c["argv"].index("--policy") + 1] == "canon-fixed"]
        self.assertEqual(
            [c["name"] for c in fixed],
            ["gaussian", "gorge", "dirac", "gaussian", "gorge"],
        )
        self.assertIn("--pay-trace", fixed[0]["argv"])
        self.assertIn("-pay-trace", fixed[1]["argv"])
        gorge_trace = os.path.join(out, "parity", "gorge.fixed.trace")
        gaussian_trace = os.path.join(out, "parity", "gaussian.fixed.trace")
        self.assertEqual(
            fixed[3]["argv"][fixed[3]["argv"].index("--pay-follow") + 1], gorge_trace)
        self.assertEqual(
            fixed[4]["argv"][fixed[4]["argv"].index("-pay-follow") + 1], gaussian_trace)
        # A follower plays the leader's games: the same start and facts, not its own deal.
        self.assertEqual(fixed[3]["argv"][fixed[3]["argv"].index("--games") + 1], "4")
        self.assertEqual(fixed[4]["argv"][fixed[4]["argv"].index("--start") + 1],
                         os.path.join(out, "start.jsonl"))
        with open(os.path.join(out, "parity-fixed.json"), encoding="utf-8") as fh:
            doc = json.load(fh)
        self.assertEqual(doc["payment"], "follow")
        # parity.py labels a pair in sorted engine order, so a direction's pair names are
        # its group's pairs, not the order the design writes them in.
        self.assertEqual(
            sorted(doc["pairs"]),
            ["gaussian-lead gaussian~gorge-f", "gorge-lead dirac~gaussian-f",
             "gorge-lead dirac~gorge", "gorge-lead gaussian-f~gorge"],
        )
        self.assertEqual(doc["pairs"]["gorge-lead gaussian-f~gorge"]["direction"], "gorge-lead")
        self.assertEqual(doc["directions"]["gorge-lead"]["engines"],
                         ["dirac", "gaussian-f", "gorge"])
        self.assertEqual(doc["directions"]["gaussian-lead"]["engines"],
                         ["gaussian", "gorge-f"])
        self.assertNotIn("own", doc["directions"])
        # pay_policy_diff is read from both follower summary shapes and summed.
        self.assertEqual(doc["pay_policy_diff"], {"gaussian-f": 1, "gorge-f": 2})
        # XPAY5: pay_offer_diff likewise, and the first offer differences are written
        # beside the parity document with their keys (report-only).
        self.assertEqual(doc["pay_offer_diff"], {"gaussian-f": 1, "gorge-f": 1})
        self.assertEqual(doc["pay_offer_diff_total"], 2)
        self.assertEqual(sorted(doc["offer_differences"]), ["gaussian-f", "gorge-f"])
        offers_path = os.path.join(out, "parity-fixed.offer.tsv")
        self.assertTrue(os.path.isfile(offers_path), offers_path)
        with open(offers_path, encoding="utf-8") as fh:
            rows = [ln.split("\t") for ln in fh.read().splitlines() if not ln.startswith("#")]
        self.assertEqual(rows, [["gaussian-f", "0", "0", "0", "0114:U", "-"],
                                ["gorge-f", "0", "0", "0", "0114:U", "-"]])
        self.assertEqual(doc["driver_defects"], [])
        with open(os.path.join(out, "results.json"), encoding="utf-8") as fh:
            res = json.load(fh)
        self.assertEqual(res["parity"]["payment"], "follow")
        self.assertIn("pay_policy_diff", res["parity"])

    def test_payment_both_keeps_the_own_pairs(self):
        decks = os.path.join(self.root, "decks")
        out = os.path.join(self.root, "out-pay-both")
        write_standin_decks(decks, seats=4)
        gx = make_wrapper(self.root, "gaussian", {})
        go = make_wrapper(self.root, "gorge", {})
        di = make_wrapper(self.root, "dirac", {})

        r = self.run_pcr(
            "--parity-only", "--payment", "both", "--seats", "4", "--out", out,
            "--decks", decks, "--parity-py", PARITY_PY, "--parity-games", "4",
            "--perf-policies", "canon-fixed",
            f"gaussian={gx}", f"gorge={go}", f"dirac={di}",
        )
        self.assertEqual(r.returncode, 0, r.stderr + "\n" + r.stdout)
        with open(os.path.join(out, "parity-fixed.json"), encoding="utf-8") as fh:
            doc = json.load(fh)
        self.assertEqual(doc["payment"], "both")
        self.assertIn("own", doc["directions"])
        self.assertEqual(sorted(doc["directions"]["own"]["pairs"]),
                         ["dirac~gaussian", "dirac~gorge", "gaussian~gorge"])
        for pair in ("dirac~gaussian", "dirac~gorge", "gaussian~gorge"):
            self.assertIn(f"own {pair}", doc["pairs"])
        # dirac and gorge are leaders on both sides: the pair must read the same either way.
        self.assertEqual(doc["pairs"]["own dirac~gorge"]["identical"],
                         doc["pairs"]["gorge-lead dirac~gorge"]["identical"])

    def test_payment_driver_defect_is_named_and_never_masked(self):
        # A `payment` class in a followed pair is a follow gap the follower failed to report
        # (parity.py marks the field `after-follow`, XPAY1); the acceptance for the mode is
        # zero of them, so the report must name every one and never read a leader-only policy
        # count as a defect.
        spec = importlib.util.spec_from_file_location(
            "perf_compare_payment_t", os.path.join(os.path.dirname(RUN_PY), "perf-compare-payment.py"))
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)
        defect = {"direction": "gaussian-lead", "games_compared": 20, "games_excluded": 0,
                  "identical": 10, "identical_rate": 0.5, "class_histogram": {"payment": 2},
                  "first_divergences": {"payment": [{"field": "battlefield.tapped after-follow"}]}}
        own = dict(defect, direction="own", class_histogram={"payment": 11},
                   first_divergences={"payment": [{"field": "battlefield.tapped"}]})
        pairs = {"gaussian-lead gaussian~gorge-f": defect, "own gaussian~gorge": own}
        self.assertEqual(
            [(d["pair"], d["followed"], d["games"]) for d in mod.driver_defects(pairs)],
            [("gaussian-lead gaussian~gorge-f", True, 2), ("own gaussian~gorge", False, 11)],
        )
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            mod.print_section({"payment": "follow", "canon-fixed": {"pairs": pairs}},
                              ("canon-fixed",))
        txt = out.getvalue()
        self.assertIn("DRIVER DEFECT", txt)
        self.assertIn("gaussian~gorge-f", txt)
        self.assertNotIn("no driver defect", txt)
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            mod.print_section({"payment": "follow", "canon-fixed": {"pairs": {"own gaussian~gorge": own}}},
                              ("canon-fixed",))
        self.assertIn("no driver defect", out.getvalue())

    def test_heuristic_timed_rows_omit_third_party(self):
        decks = os.path.join(self.root, "decks2")
        out = os.path.join(self.root, "out-heur-3p")
        write_standin_decks(decks, seats=2)
        gx = make_wrapper(self.root, "gaussian", {})
        # A driver that takes the canon-heuristic flag but has no row for it: the timed sweep
        # must skip it exactly as the parity phase does.
        tp = make_wrapper(self.root, "third-party", {"accept_heuristic": True})

        r = self.run_pcr(
            "--parity", "--seats", "2", "--out", out, "--decks", decks,
            "--parity-py", PARITY_PY, "--games", "2", "--parity-games", "4",
            "--rounds", "1", "--sweep", "1", "--instructions", "none",
            "--perf-policies", "canon-heuristic canon-fixed",
            f"gaussian={gx}", f"third-party={tp}",
        )
        self.assertEqual(r.returncode, 0, r.stderr + "\n" + r.stdout)
        with open(os.path.join(out, "results.json"), encoding="utf-8") as fh:
            doc = json.load(fh)
        # The third-party driver has no canon-heuristic: no timed row, no sweep row, and the
        # skip is recorded the way the parity phase records it.
        self.assertNotIn("third-party", doc["summary_by_policy"]["canon-heuristic"])
        self.assertIn("gaussian", doc["summary_by_policy"]["canon-heuristic"])
        self.assertIn("third-party", doc["summary_by_policy"]["canon-fixed"])
        self.assertTrue(doc["summary_by_policy"]["canon-fixed"]["third-party"]["valid"])
        self.assertEqual(
            doc["parity"]["skipped_by_policy"]["canon-heuristic"]["third-party"],
            "two-seat driver, no bot view yet; owner question D-XB2",
        )
        self.assertFalse([s for s in doc["sweep"] if s["engine"] == "third-party"])
        self.assertIn("third-party: sweep (canon-heuristic) skipped", r.stdout)

    def test_chance_filter_that_never_converges_stops_the_run(self):
        decks = os.path.join(self.root, "decks-chance")
        out = os.path.join(self.root, "out-chance-loop")
        relics = [f"Standin Relic {k:02d}" for k in range(1, 19)]
        write_standin_decks(decks, extra_cards=relics, seats=4)
        state = os.path.join(self.root, "mock-state")
        deck_log = os.path.join(self.root, "deck-digests.txt")
        gx = make_wrapper(self.root, "gaussian", {
            "state": state,
            "chance_always": True,
            "cast_positions": list(range(1, 19)),
            "deck_log": deck_log,
        })

        r = self.run_pcr(
            "--parity", "--seats", "4", "--out", out, "--decks", decks,
            "--parity-py", PARITY_PY, "--parity-games", "6", "--games", "1",
            "--rounds", "1", "--sweep", "1", "--instructions", "none",
            f"gaussian={gx}",
        )
        self.assertNotEqual(r.returncode, 0, r.stderr + "\n" + r.stdout)
        self.assertIn("chance filter did not converge in 3 rounds:", r.stderr)
        # The run stops before the timed rounds and before the last round's filter rewrites decks.
        self.assertFalse(os.path.exists(os.path.join(out, "results.json")))
        self.assertNotIn("round 1/1", r.stdout)
        with open(os.path.join(out, "excluded.tsv"), encoding="utf-8") as fh:
            rows = [ln.split("\t") for ln in fh.read().splitlines() if ln.strip()][1:]
        # A new chance card in every one of the three rounds (four decks per round), and the last
        # round's card is listed in excluded.tsv without being filtered out of the traced decks.
        self.assertEqual(len(rows), 12, rows)
        with open(os.path.join(out, "parity", "decks", "deck-1.txt"), encoding="utf-8") as fh:
            deck_txt = fh.read()
        flagged = [r[1] for r in rows if r[0] == "deck-1"]
        self.assertEqual(len(flagged), 3, flagged)
        # Two rounds were applied; the third round's rewrite never happened.
        self.assertEqual(len([c for c in flagged if f"1 {c}\n" in deck_txt]), 1, flagged)
        with open(deck_log, encoding="utf-8") as fh:
            last_traced = [ln for ln in fh.read().splitlines() if ln.strip()][-1]
        self.assertEqual(dir_digest(os.path.join(out, "parity", "decks")), last_traced)

    def test_two_seat_parity_skips_four_seat_only_gorge(self):
        decks = os.path.join(self.root, "decks2")
        out = os.path.join(self.root, "out-gorge2")
        write_standin_decks(decks, seats=2)
        gx = make_wrapper(self.root, "gaussian", {})
        go = make_wrapper(self.root, "gorge", {"exit2_seats": [2]})

        r = self.run_pcr(
            "--parity-only", "--seats", "2", "--out", out, "--decks", decks,
            "--parity-py", PARITY_PY, "--parity-games", "2",
            f"gaussian={gx}", f"gorge={go}",
        )
        self.assertEqual(r.returncode, 0, r.stderr + "\n" + r.stdout)
        self.assertNotIn("exited 2", r.stderr)
        self.assertIn("parity: skipping gorge", r.stdout)
        with open(os.path.join(out, "results.json"), encoding="utf-8") as fh:
            doc = json.load(fh)
        self.assertEqual(
            doc["parity"]["skipped_engines"]["gorge"],
            "canonical driver seats 4 only (run uses --seats 2)",
        )
        self.assertNotIn("gorge", doc["parity"]["canon-fixed"]["engines"])
        self.assertFalse(os.path.exists(os.path.join(out, "parity", "gorge.fixed.trace")))

    def test_zero_game_floor_excludes_perf_wrapper(self):
        decks = os.path.join(self.root, "decks2")
        out = os.path.join(self.root, "out-floor")
        argv_log = os.path.join(self.root, "floor-argv.jsonl")
        write_standin_decks(decks, seats=2)
        perf_bin = os.path.join(self.root, "perfbin")
        os.makedirs(perf_bin, exist_ok=True)
        write_mock_perf(perf_bin)
        perf_env = {
            "PATH": perf_bin + os.pathsep + os.environ.get("PATH", ""),
            "MOCK_PERF_INSTRUCTIONS": "123456789",
            "MOCK_PERF_CYCLES": "987654321",
        }
        env = dict(os.environ, **perf_env)
        gx = make_wrapper(self.root, "gaussian", {
            "argv_log": argv_log,
            "perf_secs": 99.0,
        })

        r = self.run_pcr(
            "--out", out, "--decks", decks, "--games", "2", "--rounds", "1",
            "--sweep", "1", "--instructions", "perf", "--min-games", "2",
            "--max-games", "2", f"gaussian={gx}", env=env,
        )
        self.assertEqual(r.returncode, 0, r.stderr + "\n" + r.stdout)
        with open(os.path.join(out, "results.json"), encoding="utf-8") as fh:
            doc = json.load(fh)
        self.assertTrue(doc["host"]["instructions"])
        # End-to-end: the zero-game floor must run bare first (no perf wrapper, no .perf file,
        # bare self_secs) and then under perf for counters only.
        with open(argv_log, encoding="utf-8") as fh:
            calls = [json.loads(ln) for ln in fh if ln.strip()]
        floor_calls = [
            c for c in calls
            if c["name"] == "gaussian"
            and "--games" in c["argv"]
            and c["argv"][c["argv"].index("--games") + 1] == "0"
        ]
        self.assertEqual([c["under_perf"] for c in floor_calls], [False, True], floor_calls)
        self.assertFalse(os.path.exists(os.path.join(out, "work", "floor-gaussian.perf")))
        self.assertTrue(os.path.exists(os.path.join(out, "work", "floor-gaussian-perf.perf")))
        self.assertEqual(doc["floor"]["gaussian"]["self_secs"], 0.001)
        self.assertEqual(
            doc["startup"]["gaussian"]["floor_wall_s"],
            doc["floor"]["gaussian"]["wall_ns"] / 1e9,
        )
        self.assertEqual(doc["floor"]["gaussian"]["instructions"], 123456789)
        self.assertEqual(doc["floor"]["gaussian"]["cycles"], 987654321)
        self.assertEqual(doc["startup"]["gaussian"]["floor_instructions"], 123456789)
        self.assertEqual(doc["startup"]["gaussian"]["floor_cycles"], 987654321)

        # Deterministic clock/rusage check on measure_floor + build_startup (no real wall-clock
        # budget that can flake on a loaded runner): bare pass reports 12 ms / 15.625 ms CPU /
        # 4096 KB RSS while the perf-wrapped pass reports 500 ms / 625 ms CPU / 99999 KB RSS.
        spec = importlib.util.spec_from_file_location("perf_compare_run_t", RUN_PY)
        pcr = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(pcr)

        fake_now_ns = [1_000_000_000]
        seen_cmds = []
        proc_by_pid = {}
        real_popen = pcr.subprocess.Popen
        real_wait4 = pcr.os.wait4

        def fake_popen(cmd, *args, **kwargs):
            seen_cmds.append(list(cmd))
            proc = real_popen(cmd, *args, **kwargs)
            proc_by_pid[proc.pid] = (proc, "perf" in cmd)
            return proc

        def fake_wait4(pid, options):
            rpid, status, _ = real_wait4(pid, options)
            proc, is_perf = proc_by_pid.pop(pid)
            proc.returncode = os.waitstatus_to_exitcode(status)
            fake_now_ns[0] += 500_000_000 if is_perf else 12_000_000
            ru = types.SimpleNamespace(
                ru_utime=0.5 if is_perf else 0.0125,
                ru_stime=0.125 if is_perf else 0.003125,
                ru_maxrss=99999 if is_perf else 4096,
            )
            return rpid, status, ru

        floor_pre = os.path.join(self.root, "direct-floor", "floor-gaussian")
        os.makedirs(os.path.dirname(floor_pre), exist_ok=True)
        seed_path = os.path.join(self.root, "direct-floor", "seeds.txt")
        with open(seed_path, "w", encoding="utf-8") as fh:
            fh.write("1\n")
        floor_args = [
            "--seats", "2", "--decks", decks, "--games", "0",
            "--seed-list", seed_path, "--digest", floor_pre + ".tsv",
        ]
        with contextlib.ExitStack() as stack:
            stack.enter_context(warnings.catch_warnings())
            warnings.simplefilter("ignore", ResourceWarning)
            stack.enter_context(mock.patch.dict(os.environ, perf_env))
            stack.enter_context(mock.patch.object(pcr.time, "monotonic_ns", side_effect=lambda: fake_now_ns[0]))
            stack.enter_context(mock.patch.object(pcr.subprocess, "Popen", side_effect=fake_popen))
            stack.enter_context(mock.patch.object(pcr.os, "wait4", side_effect=fake_wait4))
            fl = pcr.measure_floor(0, gx, floor_args, floor_pre, True)

        self.assertEqual([("perf" in c) for c in seen_cmds], [False, True], seen_cmds)
        self.assertEqual(fl["wall_ns"], 12_000_000)
        self.assertEqual(fl["cpu_ns"], 15_625_000)
        self.assertEqual(fl["maxrss_kb"], 4096)
        self.assertEqual(fl["self_secs"], 0.001)
        self.assertEqual(fl["instructions"], 123456789)
        self.assertEqual(fl["cycles"], 987654321)
        startup = pcr.build_startup({"gaussian": fl}, [], [], {"gaussian": 2})
        self.assertAlmostEqual(startup["gaussian"]["floor_wall_s"], 0.012)
        self.assertEqual(startup["gaussian"]["floor_rss_kb"], 4096)
        self.assertEqual(startup["gaussian"]["floor_instructions"], 123456789)
        self.assertEqual(startup["gaussian"]["floor_cycles"], 987654321)

    def test_self_check_aborts_on_self_divergence(self):
        decks = os.path.join(self.root, "decks")
        out = os.path.join(self.root, "out-bad-self")
        write_standin_decks(decks, seats=4)
        gx = make_wrapper(self.root, "gaussian", {})
        go = make_wrapper(self.root, "gorge", {})
        bad_parity = os.path.join(self.root, "bad_parity.py")
        with open(bad_parity, "w", encoding="utf-8") as fh:
            fh.write(
                "import json, sys\n"
                "out = sys.argv[sys.argv.index('--out') + 1]\n"
                "doc = {'all': {'games_compared': 1, 'identical': 0, 'identical_rate': 0.0, 'class_histogram': {'policy': 1}}}\n"
                "json.dump(doc, open(out, 'w'))\n"
            )
        r = self.run_pcr(
            "--parity-only", "--seats", "4", "--out", out, "--decks", decks,
            "--parity-py", bad_parity, "--parity-games", "2",
            f"gaussian={gx}", f"gorge={go}",
        )
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("parity self-check failed", r.stderr)

    def test_census_blocked_pod_skips_write_and_filters_clean_decks(self):
        decks_sh = os.path.join(
            REPO, "tools", "xengine", "gorge-side", "files", "scripts", "perf-compare-decks.sh"
        )
        cards_dir = os.path.join(self.root, "cards")

        # Case 1: 4 decks with 1 census-blocked -> only 3 clean decks remain -> dpod -write skipped.
        decks4 = os.path.join(self.root, "sub-decks-4")
        write_sub_decks_and_corpus(decks4, cards_dir, stems=("001", "002", "003", "004"))
        dpod_fail_write = os.path.join(self.root, "mock-dpod-fail-write")
        with open(dpod_fail_write, "w", encoding="utf-8") as fh:
            fh.write(
                "#!/usr/bin/env python3\n"
                "import os, sys\n"
                "args = sys.argv[1:]\n"
                "opts = {args[i].lstrip('-'): args[i + 1] for i in range(0, len(args) - 1, 2)}\n"
                "if 'census-out' in opts:\n"
                "    os.makedirs(opts['census-out'], exist_ok=True)\n"
                "    with open(os.path.join(opts['census-out'], 'blockers.tsv'), 'w') as out:\n"
                "        out.write('deck_id\\tcard\\tcopies\\tcommander\\tstatus\\tclass\\tclasses\\treason\\n')\n"
                "        out.write('deck-1\\tStandin Leader 1\\t1\\t1\\tnot_lowered\\tmock\\tmock\\tmock blocker\\n')\n"
                "    sys.exit(0)\n"
                "print('mock dpod: -write must not run when <4 clean decks', file=sys.stderr)\n"
                "sys.exit(1)\n"
            )
        os.chmod(dpod_fail_write, 0o755)
        out1 = os.path.join(self.root, "out-census-skip")
        r1 = subprocess.run(
            [
                "bash", decks_sh, "--out", out1, "--seats", "4", "--min-decks", "4",
                "--decks", decks4, "--cards", cards_dir, "--dpod", dpod_fail_write,
            ],
            capture_output=True, text=True,
        )
        self.assertEqual(r1.returncode, 1, r1.stderr + "\n" + r1.stdout)
        with open(os.path.join(out1, "report.json"), encoding="utf-8") as fh:
            rep1 = json.load(fh)
        self.assertFalse(rep1["pod_check_failed"])
        with open(os.path.join(out1, "work", "refusals", "dirac.tsv"), encoding="utf-8") as fh:
            rows1 = [ln.split("\t") for ln in fh.read().splitlines() if ln.strip()]
        self.assertEqual(len(rows1), 1, rows1)
        self.assertEqual((rows1[0][0], rows1[0][1]), ("deck-1", "Standin Leader 1"))

        # Case 2: 5 decks with 1 census-blocked -> 4 clean decks handed to dpod -write.
        decks5 = os.path.join(self.root, "sub-decks-5")
        write_sub_decks_and_corpus(decks5, cards_dir, stems=("001", "002", "003", "004", "005"))
        seen_log = os.path.join(self.root, "dpod-write-seen.json")
        dpod_clean_only = os.path.join(self.root, "mock-dpod-clean-only")
        with open(dpod_clean_only, "w", encoding="utf-8") as fh:
            fh.write(
                "#!/usr/bin/env python3\n"
                "import json, os, sys\n"
                "args = sys.argv[1:]\n"
                "opts = {args[i].lstrip('-'): args[i + 1] for i in range(0, len(args) - 1, 2)}\n"
                "if 'census-out' in opts:\n"
                "    os.makedirs(opts['census-out'], exist_ok=True)\n"
                "    with open(os.path.join(opts['census-out'], 'blockers.tsv'), 'w') as out:\n"
                "        out.write('deck_id\\tcard\\tcopies\\tcommander\\tstatus\\tclass\\tclasses\\treason\\n')\n"
                "        out.write('deck-1\\tStandin Leader 1\\t1\\t1\\tnot_lowered\\tmock\\tmock\\tmock blocker\\n')\n"
                "    sys.exit(0)\n"
                "seen = sorted(f for f in os.listdir(opts['decks']) if f.endswith('.json'))\n"
                f"with open({seen_log!r}, 'w') as out:\n"
                "    json.dump(seen, out)\n"
                "os.makedirs(opts['write'], exist_ok=True)\n"
                "with open(os.path.join(opts['write'], 'substitutions.tsv'), 'w') as out:\n"
                "    out.write('deck\\tcard\\tcopies\\treplacement\\twhy\\n')\n"
                "sys.exit(0)\n"
            )
        os.chmod(dpod_clean_only, 0o755)
        out2 = os.path.join(self.root, "out-census-clean")
        r2 = subprocess.run(
            [
                "bash", decks_sh, "--out", out2, "--seats", "4", "--min-decks", "4",
                "--decks", decks5, "--cards", cards_dir, "--dpod", dpod_clean_only,
            ],
            capture_output=True, text=True,
        )
        self.assertEqual(r2.returncode, 0, r2.stderr + "\n" + r2.stdout)
        with open(seen_log, encoding="utf-8") as fh:
            seen = json.load(fh)
        self.assertEqual(seen, ["deck-2.json", "deck-3.json", "deck-4.json", "deck-5.json"])

    def test_refusal_distinct_cards_excludes_placeholders(self):
        decks = os.path.join(self.root, "sub-decks")
        cards_dir = os.path.join(self.root, "cards")
        out = os.path.join(self.root, "out-placeholders")
        write_sub_decks_and_corpus(decks, cards_dir, extra_cards=["Standin Blocker"])
        gx = make_wrapper(self.root, "gaussian", {})
        go = make_wrapper(self.root, "gorge", {})
        # Mock dpod that writes 1 real refusal plus '-' and '*' placeholder card rows
        # in substitutions.tsv (which perf-compare-decks.sh copies into dirac.tsv).
        dpod_ph = os.path.join(self.root, "mock-dpod-ph")
        with open(dpod_ph, "w", encoding="utf-8") as fh:
            fh.write(
                "#!/usr/bin/env python3\n"
                "import os, sys\n"
                "args = sys.argv[1:]\n"
                "opts = {args[i].lstrip('-'): args[i + 1] for i in range(0, len(args) - 1, 2)}\n"
                "if 'census-out' in opts:\n"
                "    os.makedirs(opts['census-out'], exist_ok=True)\n"
                "    with open(os.path.join(opts['census-out'], 'blockers.tsv'), 'w') as out:\n"
                "        out.write('deck_id\\tcard\\tcopies\\tcommander\\tstatus\\tclass\\tclasses\\treason\\n')\n"
                "    sys.exit(0)\n"
                "os.makedirs(opts['write'], exist_ok=True)\n"
                "with open(os.path.join(opts['write'], 'substitutions.tsv'), 'w') as out:\n"
                "    out.write('deck\\tcard\\tcopies\\treplacement\\twhy\\n')\n"
                "    out.write('deck-1\\tStandin Blocker\\t1\\tPlains\\treal refusal\\n')\n"
                "    out.write('pod\\t-\\t0\\t-\\tsynthetic pod row\\n')\n"
                "    out.write('*\\t*\\t0\\t-\\twildcard row\\n')\n"
                "sys.exit(0)\n"
            )
        os.chmod(dpod_ph, 0o755)
        r = self.run_pcr(
            "--parity-only", "--seats", "4", "--out", out, "--decks", decks,
            "--cards", cards_dir, "--parity-py", PARITY_PY, "--parity-games", "2",
            f"gaussian={gx}", f"gorge={go}", f"dirac={dpod_ph}",
        )
        self.assertEqual(r.returncode, 3, r.stderr + "\n" + r.stdout)
        self.assertIn("refused dirac: 1 cards", r.stdout, r.stdout)

        # Placeholder-only refusal (e.g. failed 4-seat pod write emitting only pod\t-\tdirac\t...):
        # distinct_cards must report 0 cards rather than counting '-' or falling back to deck count.
        out_pod_only = os.path.join(self.root, "out-pod-only")
        dpod_fail = os.path.join(self.root, "mock-dpod-pod-fail")
        with open(dpod_fail, "w", encoding="utf-8") as fh:
            fh.write(
                "#!/usr/bin/env python3\n"
                "import os, sys\n"
                "args = sys.argv[1:]\n"
                "opts = {args[i].lstrip('-'): args[i + 1] for i in range(0, len(args) - 1, 2)}\n"
                "if 'census-out' in opts:\n"
                "    os.makedirs(opts['census-out'], exist_ok=True)\n"
                "    with open(os.path.join(opts['census-out'], 'blockers.tsv'), 'w') as out:\n"
                "        out.write('deck_id\\tcard\\tcopies\\tcommander\\tstatus\\tclass\\tclasses\\treason\\n')\n"
                "    sys.exit(0)\n"
                "print('mock dpod: 4-seat pod write failed', file=sys.stderr)\n"
                "sys.exit(1)\n"
            )
        os.chmod(dpod_fail, 0o755)
        r_pod = self.run_pcr(
            "--parity-only", "--seats", "4", "--out", out_pod_only, "--decks", decks,
            "--cards", cards_dir, "--parity-py", PARITY_PY, "--parity-games", "2",
            f"gaussian={gx}", f"gorge={go}", f"dirac={dpod_fail}",
        )
        self.assertEqual(r_pod.returncode, 3, r_pod.stderr + "\n" + r_pod.stdout)
        self.assertIn("refused dirac: 0 cards", r_pod.stdout, r_pod.stdout)


if __name__ == "__main__":
    unittest.main()
