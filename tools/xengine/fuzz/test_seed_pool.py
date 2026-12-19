"""Tests for tools/xengine/fuzz/{seed,pool}.py.

    python3 -I tools/xengine/fuzz/test_seed_pool.py
"""
import ast, contextlib, gzip, hashlib, io, json, re, sys, tempfile, unittest, zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import pool  # noqa: E402
import seed  # noqa: E402

SEED_TSV = ROOT / "crates" / "gx-policy" / "golden" / "seed.tsv"
IMPORT_RANDOM_RE = re.compile(r"^\s*(?:import\s+.*\brandom\b|from\s+random\b)")
FACTS_HEADER = "oracle_id\tname\tface_count\tlayout\tmana_value\tsnow\thybrid\tphyrexian\tx\tno_cost\ttypes\tlegality"


def _cid(n):
    return f"00000000-0000-0000-0000-{n:012d}"


# Synthetic rows (invented ids and names only); 0x0005 = legal in commander + legacy, 0x0001 = commander only.
SYNTH_ROWS = [
    (_cid(1), "Alpha Bear", 1, "normal", 2, 0, 0, 0, 0, 0, "Creature", "0x0005"),
    (_cid(2), "Beta Meadow", 1, "normal", 0, 0, 0, 0, 0, 1, "Land", "0x0005"),
    (_cid(3), "Gamma Frost", 1, "normal", 2, 1, 0, 0, 0, 0, "Creature", "0x0005"),
    (_cid(4), "Delta Suspend", 1, "normal", 0, 0, 0, 0, 0, 1, "Sorcery", "0x0005"),
    (_cid(5), "Epsilon Hybrid", 1, "normal", 2, 0, 1, 0, 0, 0, "Creature", "0x0005"),
    (_cid(6), "Zeta Phyrex", 1, "normal", 1, 0, 0, 1, 0, 0, "Instant", "0x0005"),
    (_cid(7), "Eta Blaze", 1, "normal", 1, 0, 0, 0, 1, 0, "Sorcery", "0x0005"),
    (_cid(8), "Theta Flip", 2, "transform", 3, 0, 0, 0, 0, 0, "Creature", "0x0005"),
    (_cid(9), "Iota Split", 1, "split", 3, 0, 0, 0, 0, 0, "Instant", "0x0005"),
    (_cid(10), "Kappa Unlegal", 1, "normal", 2, 0, 0, 0, 0, 0, "Creature", "0x0001"),
    (_cid(11), "Lambda Unsup", 1, "normal", 2, 0, 0, 0, 0, 0, "Creature", "0x0005"),
]


def _write_facts(path, rows):
    Path(path).write_text("\n".join([FACTS_HEADER] + ["\t".join(map(str, r)) for r in rows]) + "\n", encoding="utf-8")


def _u64(tok):
    assert tok.startswith("0x") and len(tok) == 18, tok
    return int(tok, 16)


class TestSeed(unittest.TestCase):
    def test_golden_seed_tsv(self):
        counts = {"tag": 0, "decision": 0, "child": 0, "stream": 0, "draw": 0}
        for raw in SEED_TSV.read_text(encoding="utf-8").splitlines():
            line = raw.strip()
            if not line or line.startswith("#"):
                continue
            p = line.split()
            k = p[0]
            if k == "tag":
                self.assertEqual(seed.TAGS[p[1]], _u64(p[2]))
            elif k == "decision":
                self.assertEqual(seed.seat_seed(_u64(p[1]), int(p[2])), _u64(p[4]))
                self.assertEqual(seed.decision_seed(_u64(p[1]), int(p[2]), _u64(p[3])), _u64(p[5]))
                self.assertEqual(seed.mix(_u64(p[4]), _u64(p[3])), _u64(p[5]))
            elif k == "child":
                self.assertEqual(seed.child(_u64(p[1]), _u64(p[2])), _u64(p[3]))
            elif k == "stream":
                self.assertEqual(seed.stream(_u64(p[1]), _u64(p[2]), _u64(p[3])), _u64(p[4]))
            elif k == "draw":
                self.assertEqual(seed.draw(_u64(p[1]), int(p[2]), _u64(p[3]), _u64(p[4]), int(p[5])), _u64(p[6]))
            else:
                self.fail(f"unknown golden row kind: {k}")
            counts[k] += 1
        self.assertEqual(counts["tag"], len(seed.TAGS))
        self.assertGreaterEqual(counts["decision"], 16)
        for k in ("child", "stream", "draw"):
            self.assertGreaterEqual(counts[k], 5)

    def test_primitives_and_below_rejection(self):
        self.assertEqual(seed.splitmix64(0), 0xE220A8397B1DCDAF)
        # crates/gx-policy/tests/seed.rs pins the same game seeds.
        self.assertEqual([seed.game_seed(seed.NUMBERED, n) for n in (0, 1, 7)],
                         [0xE220A8397B1DCDAF, 0x910A2DEC89025CC1, 0x63CBE1E459320DD7])
        self.assertEqual(seed.below(0, 1), 0)
        for bad in (0, -1, (1 << 64) + 1):
            with self.assertRaises(ValueError):
                seed.below(0, bad)
        bound = (1 << 63) + 1
        rejected = next(c for c in range(64) if seed.splitmix64(c) >= bound)
        got = seed.below(rejected, bound)
        self.assertTrue(0 <= got < bound)
        s = rejected
        while seed.splitmix64(s) >= bound:
            s = (s + seed.GOLDEN) & seed.MASK64
        self.assertEqual(got, seed.splitmix64(s) % bound)


class TestNoRandomImport(unittest.TestCase):
    def test_no_random_import_in_fuzz_dir(self):
        py_files = sorted(HERE.rglob("*.py"))
        self.assertGreaterEqual(len(py_files), 3)
        for path in py_files:
            text = path.read_text(encoding="utf-8")
            for node in ast.walk(ast.parse(text, filename=str(path))):
                if isinstance(node, ast.Import):
                    for alias in node.names:
                        self.assertNotEqual(alias.name.split(".")[0], "random", f"{path}:{node.lineno}")
                elif isinstance(node, ast.ImportFrom):
                    self.assertNotEqual((node.module or "").split(".")[0], "random", f"{path}:{node.lineno}")
            for lineno, line in enumerate(text.splitlines(), 1):
                self.assertIsNone(IMPORT_RANDOM_RE.match(line), f"{path}:{lineno}: {line}")


class TestPool(unittest.TestCase):
    def _build(self, tmp, profile, rows, partner_ids, format_ids=None, fmt="legacy", pins=None):
        facts, partner, out = Path(tmp) / "facts.tsv", Path(tmp) / "partner.txt", Path(tmp) / f"out-{profile}"
        _write_facts(facts, rows)
        partner.write_text("\n".join(partner_ids) + "\n", encoding="utf-8")
        argv = ["build", "--facts", str(facts), "--partner-ids", str(partner),
                "--format", fmt, "--profile", profile, "--out", str(out)]
        if format_ids is not None:
            (Path(tmp) / "format.txt").write_text("\n".join(format_ids) + "\n", encoding="utf-8")
            argv += ["--format-ids", str(Path(tmp) / "format.txt")]
        for p in (pins or []):
            argv += ["--pin", p]
        with contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(pool.main(argv), 0)
        return (out / "ids.txt").read_bytes(), json.loads((out / "POOL.json").read_text(encoding="utf-8"))

    def test_profiles_counts_and_privacy(self):
        partner_ids = [r[0] for r in SYNTH_ROWS if r[0] != _cid(11)]
        format_ids = [r[0] for r in SYNTH_ROWS if r[0] != _cid(10)]
        with tempfile.TemporaryDirectory() as tmp:
            ids_s, meta_s = self._build(tmp, "sister", SYNTH_ROWS, partner_ids, format_ids,
                                        pins=["gaussian=abc123", "partner=def456"])
            ids_b, _ = self._build(tmp, "partner-b", SYNTH_ROWS, partner_ids, format_ids)
            ids_a, meta_a = self._build(tmp, "partner-a", SYNTH_ROWS, partner_ids, format_ids)
            self.assertEqual(ids_s.decode().splitlines(), [_cid(1), _cid(2), _cid(5), _cid(6), _cid(7)])
            self.assertEqual(ids_b, ids_s)
            self.assertEqual(ids_a.decode().splitlines(), [_cid(1), _cid(2)])
            self.assertEqual(meta_s["pool_hash"], hashlib.sha256(ids_s).hexdigest())
            self.assertEqual(meta_a["pool_hash"], hashlib.sha256(ids_a).hexdigest())
            self.assertEqual(meta_s["pins"], {"gaussian": "abc123", "partner": "def456"})
            self.assertEqual(meta_s["profile_version"], pool.PROFILE_VERSION)
            self.assertEqual({f["name"]: f["dropped"] for f in meta_a["counts"]["filters"]},
                             {"multi_face": 2, "snow_cost": 1, "no_cost": 1, "hybrid": 1, "phyrexian": 1, "x_cost": 1})
            blob = ids_s.decode() + json.dumps(meta_s)
            for r in SYNTH_ROWS:
                self.assertNotIn(r[1], blob)

    def test_is_land_accepts_numeric_type_bitmask(self):
        # Facts tables from xengine --list-cards --facts-table encode types as a bitmask (TYPE_LAND = 1 << 8).
        self.assertTrue(pool.is_land({"types": "256"}))
        self.assertTrue(pool.is_land({"types": str((1 << 8) | (1 << 0))}))
        self.assertFalse(pool.is_land({"types": "8"}))
        self.assertTrue(pool.is_land({"types": "Basic Land"}))

    def test_pool_hash_independent_of_input_order(self):
        partner_ids = [r[0] for r in SYNTH_ROWS if r[0] != _cid(11)]
        format_ids = [r[0] for r in SYNTH_ROWS if r[0] != _cid(10)]
        with tempfile.TemporaryDirectory() as d1, tempfile.TemporaryDirectory() as d2:
            ids1, m1 = self._build(d1, "partner-a", SYNTH_ROWS, partner_ids, format_ids)
            ids2, m2 = self._build(d2, "partner-a", list(reversed(SYNTH_ROWS)),
                                   list(reversed(partner_ids)), list(reversed(format_ids)))
            self.assertEqual((ids1, m1["pool_hash"]), (ids2, m2["pool_hash"]))

    def test_format_filtering_via_legality_word(self):
        with tempfile.TemporaryDirectory() as tmp:
            ids_bytes, meta = self._build(tmp, "sister", SYNTH_ROWS, [r[0] for r in SYNTH_ROWS], None, "legacy")
            got = ids_bytes.decode().splitlines()
            self.assertNotIn(_cid(10), got)
            self.assertIn(_cid(11), got)
            self.assertEqual(meta["counts"]["format_source"], "legality_word")

    def test_partner_b_evidence_formats(self):
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp)
            (p / "a.txt").write_text(f"# comment\n{_cid(2)}\n{_cid(1)}\n{_cid(1)}\n", encoding="utf-8")
            (p / "b.json").write_text(json.dumps({"oracle_ids": [_cid(3)]}), encoding="utf-8")
            (p / "c.jsonl").write_text(json.dumps({"oracle_id": _cid(4)}) + "\n", encoding="utf-8")
            (p / "d.tsv").write_text(f"tag\toracle_id\nrow\t{_cid(5)}\n", encoding="utf-8")
            out = p / "supported.txt"
            with contextlib.redirect_stdout(io.StringIO()):
                rc = pool.main(["partner-b", "--evidence", str(p / "a.txt"), "--evidence", str(p / "b.json"),
                                "--evidence", str(p / "c.jsonl"), "--evidence", str(p / "d.tsv"), "--out", str(out)])
            self.assertEqual(rc, 0)
            self.assertEqual(out.read_text(encoding="utf-8").splitlines(), [_cid(i) for i in range(1, 6)])

    def test_diff_warn_only_against_public_table(self):
        with tempfile.TemporaryDirectory() as tmp:
            facts, src = Path(tmp) / "facts.tsv", Path(tmp) / "oracle-source.jsonl.gz"
            _write_facts(facts, [
                (_cid(1), "Alpha Bear", 1, "normal", 2, 0, 0, 0, 0, 0, "Creature", "0x0005"),
                (_cid(5), "Epsilon Hybrid", 1, "normal", 2, 0, 0, 0, 0, 0, "Creature", "0x0005"),
                (_cid(99), "Omega Ghost", 1, "normal", 1, 0, 0, 0, 0, 0, "Creature", "0x0005"),
            ])
            with gzip.open(src, "wt", encoding="utf-8") as fh:
                for rec in [
                    {"oracle_id": _cid(1), "name": "Alpha Bear", "layout": "normal", "mana_cost": "{1}{G}",
                     "type_line": "Creature", "legalities": {"commander": "legal", "legacy": "legal"}},
                    {"oracle_id": _cid(5), "name": "Epsilon Hybrid", "layout": "normal", "mana_cost": "{W/U}{1}",
                     "type_line": "Creature", "legalities": {"commander": "legal", "legacy": "banned"}},
                ]:
                    fh.write(json.dumps(rec) + "\n")
            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                rc = pool.main(["diff", "--facts", str(facts), "--oracle-source", str(src), "--format", "legacy"])
            self.assertEqual(rc, 0)
            out = buf.getvalue()
            for tok in (_cid(5), "hybrid", "legality", _cid(99)):
                self.assertIn(tok, out)
            for forbidden in ("Epsilon Hybrid", "Omega Ghost"):
                self.assertNotIn(forbidden, out)

    def test_diff_atomic_all_fields_and_two_way_ledger(self):
        hdr = ("oracle_id\tname\tfaces\tlayout\tmana_value\tsnow\thybrid\tphyrexian\tx\tno_cost\t"
               "colours\tidentity\ttypes\tsupertypes\tkeywords\tmana_cost\tsubtypes\tpower_str\ttoughness_str\tloyalty\tdefense")
        rows = [
            (_cid(1), "Synth Star", 1, "normal", 1, 0, 0, 0, 2, 0, 16, 16, 8, 2, 1, "{X}{X}{G}", "Bear,Time Lord", "*", "4", "", ""),
            (_cid(2), "Synth Walker", 1, "normal", 3, 0, 0, 0, 0, 0, 2, 2, 2048, 2, 0, "{2}{U}", "Adept", "", "", "4", ""),
            (_cid(3), "Synth Battle", 1, "normal", 2, 0, 0, 0, 0, 0, 8, 8, 2, 0, 0, "{1}{R}", "Siege", "", "", "", "5"),
            (_cid(4), "Synth Bad", 1, "normal", 2, 0, 0, 0, 1, 0, 1, 1, 8, 0, 0, "{X}{W}", "Goblin", "1", "2", "0", ""),
        ]
        mc = lambda oid, **kw: {"identifiers": {"xOracleId": oid}, "layout": "normal", **kw}
        atomic = {"data": {
            "Synth Star": [
                mc(_cid(1), manaCost="{X}{X}{G}", manaValue=1.0, colors=["G"], colorIdentity=["G"], supertypes=["Legendary"],
                   types=["Creature"], subtypes=["Time Lord", "Bear"], power="*", toughness="4", keywords=["Flying", "Wind Walk"]),
                mc(_cid(99), manaCost="{B}", manaValue=1.0, colors=["B"], colorIdentity=["B"], types=["Instant"]),
            ],
            "Synth Walker": [mc(_cid(2), manaCost="{2}{U}", manaValue=3.0, colors=["U"], colorIdentity=["U"], supertypes=["Legendary"], types=["Planeswalker"], subtypes=["Adept"], loyalty="4", keywords=[])],
            "Synth Battle": [mc(_cid(3), manaCost="{1}{R}", manaValue=2.0, colors=["R"], colorIdentity=["R"], supertypes=[], types=["Battle"], subtypes=["Siege"], defense="5")],
            "Synth Bad": [mc(_cid(4), manaCost="{X}{X}{W}", manaValue=1.0, colors=["W", "U"], colorIdentity=["W", "U"], supertypes=["Snow"], types=["Creature"], subtypes=["Elf"], power="2", toughness="3", loyalty="3", defense="4", keywords=["Reach"])],
        }}
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp)
            facts, src, ledger = p / "facts.tsv", p / "atomic.json.zip", p / "ledger.tsv"
            facts.write_text("\n".join([hdr] + ["\t".join(map(str, r)) for r in rows]) + "\n", encoding="utf-8")
            with zipfile.ZipFile(src, "w") as zf:
                zf.writestr("atomic.json", json.dumps(atomic))
            ledger.write_text("oracle_id\tfield\towner\treason\n", encoding="utf-8")
            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                self.assertEqual(pool.main(["diff", "--facts", str(facts), "--oracle-source", str(src), "--ledger", str(ledger)]), 1)
            out = buf.getvalue()
            want = ("mana_cost", "mana_value", "colours", "colour_identity", "supertypes", "subtypes", "power", "toughness", "loyalty", "defense", "keywords")
            for f in want:
                self.assertIn(f"DIFF {_cid(4)} {f}:", out)
            for clean in (_cid(1), _cid(2), _cid(3), "Synth Bad"):
                self.assertNotIn(clean, out)
            ledger.write_text("oracle_id\tfield\towner\treason\n" + "".join(f"{_cid(4)}\t{f}\tours\tok\n" for f in want), encoding="utf-8")
            with contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(pool.main(["diff", "--facts", str(facts), "--oracle-source", str(src), "--ledger", str(ledger)]), 0)
            ledger.write_text(ledger.read_text(encoding="utf-8") + f"{_cid(1)}\tpower\tours\tstale\n", encoding="utf-8")
            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                self.assertEqual(pool.main(["diff", "--facts", str(facts), "--oracle-source", str(src), "--ledger", str(ledger)]), 1)
            self.assertIn(f"STALE {_cid(1)} power:", buf.getvalue())


if __name__ == "__main__":
    unittest.main()
