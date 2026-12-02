"""Tests for the parity phase, chance filter, and trace_hash validity in perf-compare-run.py.

    python3 -I -m unittest tools/xengine/parity/test_parity_run.py
"""
import json
import os
import stat
import subprocess
import sys
import tempfile
import unittest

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

args = sys.argv[1:]
opts = {}
i = 0
while i < len(args):
    k = args[i].lstrip("-")
    if k in ("check", "trace-verbose"):
        opts[k] = True
        i += 1
    else:
        opts[k] = args[i + 1]
        i += 2

seats = int(opts.get("seats", "4"))
decks_dir = opts["decks"]
deck_files = sorted(f for f in os.listdir(decks_dir) if f.endswith(".txt"))

if opts.get("check"):
    for f in deck_files:
        stem = os.path.splitext(f)[0]
        for card in sorted(set(parse_deck(os.path.join(decks_dir, f)))):
            if card in cfg.get("check_chance", []):
                print(f"{stem}\t{card}\tchance: shuffles library")
    sys.exit(0)

games = int(opts.get("games", "0"))
policy = opts.get("policy", "canon-fixed")
trace_path = opts.get("trace", "")
start_out = opts.get("start-out", "")
start_in = opts.get("start", "")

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

decks_map = {os.path.splitext(f)[0]: parse_deck(os.path.join(decks_dir, f)) for f in deck_files}
out_lines = [f"# engine={name} commit=mock policy={policy} view=masked start={start_sha} seats={seats}"]
fold = FNV_OFF
for g in range(games):
    roll = FNV_OFF
    s0 = f"S\t{g}\t0\t0000000000000001"
    roll = roll_line(roll, s0)
    out_lines.append(s0)
    # Cast dealt card at seat 0 pos 1 (first card in hand) if present.
    ref = 16 + 1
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
        if cast_card in cfg.get("runtime_chance", []):
            out_lines.append(f"X\t{g}\t1\tchance\trandom result after the deal")
    e0 = f"E\t{g}\t0\t5\t1\t2\t0"
    roll = roll_line(roll, e0)
    out_lines.append(e0)
    fold = fnv(fold, struct.pack("<Q", roll))

if trace_path:
    with open(trace_path, "w") as fh:
        fh.write("\n".join(out_lines) + "\n")
if opts.get("digest"):
    with open(opts["digest"], "w") as fh:
        for g in range(games):
            fh.write(f"{g+1}\t5\t2\t1\t1\t40,40,40,40\t0\n")

print(json.dumps({
    "engine": name, "policy": policy, "games": games, "turns": games * 5,
    "decisions": games, "secs": 0.001 * max(games, 1), "stalls": 0,
    "trace_hash": f"{fold:016x}",
}))
'''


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

    def run_pcr(self, *args):
        return subprocess.run(
            [sys.executable, "-I", RUN_PY, *args],
            capture_output=True, text=True,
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
        for rel in ("start.jsonl", "excluded.tsv", "parity-fixed.json", "parity-random.json", "results.json"):
            self.assertTrue(os.path.isfile(os.path.join(out, rel)), f"missing {rel}")
        for eng in ("gaussian", "gorge", "dirac"):
            for tag in ("fixed", "random"):
                self.assertTrue(os.path.isfile(os.path.join(out, "parity", f"{eng}.{tag}.trace")))

        with open(os.path.join(out, "results.json"), encoding="utf-8") as fh:
            doc = json.load(fh)
        self.assertIn("parity", doc)
        self.assertEqual(doc["parity"]["canon-fixed"]["all"]["identical_rate"], 1.0)
        self.assertEqual(doc["parity"]["canon-random"]["all"]["class_histogram"], {"policy": 1})
        self.assertIn("third-party", doc["parity"]["skipped_engines"])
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


if __name__ == "__main__":
    unittest.main()
