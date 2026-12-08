"""Tests for tools/xengine/parity/classes.py over synthetic run directories.

    python3 -I tools/xengine/parity/test_classes.py

A run directory holds one subdirectory per policy (flat layout) or one subdirectory per batch,
each with one subdirectory per policy (batched layout); a policy directory holds one
`<engine>.trace` per engine (and `stock-<engine>.trace` for a stock-gorge run). The traces here
are built in a temporary directory in the format parity.py parses; no run data is committed.
"""
import json
import os
import struct
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
if HERE not in sys.path:
    sys.path.insert(0, HERE)
import parity  # noqa: E402
import classes  # noqa: E402

START = "0" * 63 + "1"
D_RECORD = "D\t{g}\t{k}\t{seat}\t1\t0000000000000000\t2\t00000000000000aa\t0\t3000100000000001\n"
E_RECORD = "E\t{g}\t0\t5\t2\t3\t1\n"


def _header(engine, policy="canon-fixed"):
    return (f"# engine={engine} commit=synthetic policy={policy} view=masked start={START} "
            "seats=4\n")


def _pack_proj(turn=1, life0=40):
    """One-seat canonical projection (crates/gx-oracle/src/canon.rs layout)."""
    head = struct.pack("<HBBB", turn, 0, 0, 0)
    seats = struct.pack("<H", 1) + struct.pack("<iBBHHBH", life0, 0, 0, 7, 92, 0, 0)
    zones = struct.pack("<HHH", 0, 0, 0)
    battlefield = struct.pack("<H", 0)
    stack = struct.pack("<H", 0)
    return head + seats + zones + battlefield + stack


def _projection_game(g, life0, sync_hash):
    """Agree to k=1, then a differing S whose P names seat0.life at k=2."""
    return (
        f"S\t{g}\t0\t0000000000000010\n"
        + D_RECORD.format(g=g, k=0, seat=0)
        + f"S\t{g}\t1\t0000000000000011\n"
        + D_RECORD.format(g=g, k=1, seat=0)
        + f"S\t{g}\t2\t{sync_hash}\n"
        + f"P\t{g}\t2\t{_pack_proj(life0=life0).hex()}\n"
        + E_RECORD.format(g=g)
    )


def _asker_game(g, seat):
    """A D at k=1 that names a different asker (sequence:seat)."""
    return (
        f"S\t{g}\t0\t0000000000000010\n"
        + D_RECORD.format(g=g, k=0, seat=0)
        + f"S\t{g}\t1\t0000000000000011\n"
        + D_RECORD.format(g=g, k=1, seat=seat)
        + E_RECORD.format(g=g)
    )


def _identical_game(g):
    return _projection_game(g, life0=40, sync_hash="0000000000000012")


def _excluded_game(g, reason):
    """A game where one side stops with an `X` at or before the divergence."""
    return (
        f"S\t{g}\t0\t0000000000000010\n"
        + D_RECORD.format(g=g, k=0, seat=0)
        + f"S\t{g}\t1\t0000000000000011\n"
        + f"X\t{g}\t1\t{reason}\tcap\n"
    )


def _dir_traces(root, policy, games, batch=None, stock=False):
    """Write one policy directory; `games` is {engine: [lines]}."""
    path = os.path.join(root, batch, policy) if batch else os.path.join(root, policy)
    os.makedirs(path, exist_ok=True)
    for engine, lines in games.items():
        name = ("stock-" if stock else "") + engine + ".trace"
        with open(os.path.join(path, name), "w", encoding="utf-8") as fh:
            fh.write(_header(engine, policy))
            fh.writelines(lines)
    return path


def _diverging(count, first=0):
    """`count` two-engine games that all diverge on projection:seat0.life."""
    return {
        "gaussian": [_projection_game(g, 40, "0000000000000012") for g in range(first, first + count)],
        "gorge": [_projection_game(g, 39, "0000000000000014") for g in range(first, first + count)],
    }


def _rows(doc):
    return {(r["policy"], r["pair"]): r for r in doc["rows"]}


def _subcount(row, cls, fields):
    for sc in row["subclasses"]:
        if sc["class"] == cls and sc["fields"] == fields:
            return sc["count"]
    return 0


class UncappedCensus(unittest.TestCase):
    """The red test: parity.py's own tally keeps 10 records per class, the census keeps all."""

    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory(dir=HERE)
        cls.root = cls.tmp.name
        _dir_traces(cls.root, "canon-fixed", _diverging(12))

    @classmethod
    def tearDownClass(cls):
        cls.tmp.cleanup()

    def test_census_counts_every_divergence(self):
        doc = classes.census([self.root])
        row = _rows(doc)[("canon-fixed", "gaussian~gorge")]
        self.assertEqual(_subcount(row, "projection", "seat0.life"), 12)
        self.assertEqual((row["compared"], row["identical"]), (12, 0))
        self.assertEqual(row["excluded"], {})

    def test_parity_own_tally_keeps_ten(self):
        saved = parity.KEEP
        parity.KEEP = 10
        try:
            traces = {e: parity.parse_trace(os.path.join(self.root, "canon-fixed", e + ".trace"))
                      for e in ("gaussian", "gorge")}
            doc = parity.compare(traces)
            recs = doc["pairs"]["gaussian~gorge"]["first_divergences"]["projection"]
            self.assertEqual(len(recs), 10)
        finally:
            parity.KEEP = saved
        # and the census reads the same traces past that cap
        self.assertEqual(_subcount(_rows(classes.census([self.root]))[("canon-fixed", "gaussian~gorge")],
                                   "projection", "seat0.life"), 12)


class Layouts(unittest.TestCase):
    def test_flat_and_batched_layouts_give_the_same_totals(self):
        with tempfile.TemporaryDirectory(dir=HERE) as tmp:
            flat = os.path.join(tmp, "flat")
            _dir_traces(flat, "canon-fixed", _diverging(12))
            batched = os.path.join(tmp, "batched")
            _dir_traces(batched, "canon-fixed", _diverging(6), batch="s0001-0100")
            _dir_traces(batched, "canon-fixed", _diverging(6, first=0), batch="s0101-0200")
            a = _rows(classes.census([flat]))
            b = _rows(classes.census([batched]))
            self.assertEqual(a[("canon-fixed", "gaussian~gorge")], b[("canon-fixed", "gaussian~gorge")])
            self.assertEqual(b[("canon-fixed", "gaussian~gorge")]["compared"], 12)

    def test_two_roots_sum(self):
        with tempfile.TemporaryDirectory(dir=HERE) as tmp:
            one, two = os.path.join(tmp, "one"), os.path.join(tmp, "two")
            _dir_traces(one, "canon-fixed", _diverging(4))
            _dir_traces(two, "canon-fixed", _diverging(3))
            row = _rows(classes.census([one, two]))[("canon-fixed", "gaussian~gorge")]
            self.assertEqual(row["compared"], 7)
            self.assertEqual(_subcount(row, "projection", "seat0.life"), 7)

    def test_excluded_game_is_never_a_difference(self):
        with tempfile.TemporaryDirectory(dir=HERE) as tmp:
            games = {
                "gaussian": [_projection_game(0, 40, "0000000000000012"),
                             _excluded_game(1, "chance"),
                             _identical_game(2)],
                "gorge": [_projection_game(0, 39, "0000000000000014"),
                          _excluded_game(1, "chance"),
                          _identical_game(2)],
            }
            _dir_traces(tmp, "canon-fixed", games)
            row = _rows(classes.census([tmp]))[("canon-fixed", "gaussian~gorge")]
            self.assertEqual((row["compared"], row["identical"]), (2, 1))
            self.assertEqual(row["excluded"], {"chance": 1})
            self.assertEqual(sum(sc["count"] for sc in row["subclasses"]), 1)
            self.assertEqual(_subcount(row, "projection", "seat0.life"), 1)

    def test_mode_selects_stock_traces(self):
        with tempfile.TemporaryDirectory(dir=HERE) as tmp:
            engines = _diverging(3)
            _dir_traces(tmp, "canon-fixed",
                        {"gaussian": engines["gaussian"], "gorge": engines["gorge"]}, stock=True)
            # lockstep sees one trace, so there is no pair at all
            self.assertEqual(classes.census([tmp])["rows"], [])
            row = _rows(classes.census([tmp], mode="stock"))[("canon-fixed", "gaussian~gorge")]
            self.assertEqual(row["compared"], 3)

    def test_pair_filter(self):
        with tempfile.TemporaryDirectory(dir=HERE) as tmp:
            engines = _diverging(3)
            games = dict(engines)
            games["dirac"] = [g.replace("0000000000000012", "0000000000000013")
                              for g in engines["gaussian"]]
            _dir_traces(tmp, "canon-fixed", games)
            self.assertEqual(len(classes.census([tmp])["rows"]), 3)
            doc = classes.census([tmp], pair="gaussian~gorge")
            self.assertEqual([(r["policy"], r["pair"]) for r in doc["rows"]],
                             [("canon-fixed", "gaussian~gorge")])


class M2(unittest.TestCase):
    def _run(self, tmp):
        games = {
            "gaussian": [_projection_game(g, 40, "0000000000000012") for g in range(7)]
                        + [_asker_game(g, 0) for g in range(7, 12)],
            "gorge": [_projection_game(g, 39, "0000000000000014") for g in range(7)]
                     + [_asker_game(g, 1) for g in range(7, 12)],
        }
        _dir_traces(tmp, "canon-fixed", games)

    def test_known_and_unknown_split_by_the_tsv(self):
        with tempfile.TemporaryDirectory(dir=HERE) as tmp:
            self._run(tmp)
            known = os.path.join(tmp, "known.tsv")
            with open(known, "w", encoding="utf-8") as fh:
                fh.write("class\tfields\tissue\trule\towner\tnote\n")
                fh.write("projection\tseat0.life\t\t\tgaussian\tsynthetic\n")
            lines = classes.m2([tmp], known).splitlines()
            self.assertEqual(lines[0], "m2: 12 compared, 0 identical, 7 first differences with "
                                       "an issue, 5 unexplained, 0 stalls")
            self.assertEqual([ln.strip() for ln in lines[1:]], ["sequence:seat 5"])

    def test_a_wildcard_row_matches_the_field_set(self):
        with tempfile.TemporaryDirectory(dir=HERE) as tmp:
            self._run(tmp)
            known = os.path.join(tmp, "known.tsv")
            with open(known, "w", encoding="utf-8") as fh:
                fh.write("projection\tseat*.life\t\t\tgaussian\tsynthetic\n")
                fh.write("sequence\tseat\t\t\tadapter\tsynthetic\n")
            lines = classes.m2([tmp], known).splitlines()
            self.assertEqual(lines[0], "m2: 12 compared, 0 identical, 12 first differences with "
                                       "an issue, 0 unexplained, 0 stalls")
            self.assertEqual(lines[1:], [])

    def test_stalls_are_counted_and_reported(self):
        with tempfile.TemporaryDirectory(dir=HERE) as tmp:
            games = {
                "gaussian": [_identical_game(0), _excluded_game(1, "stall")],
                "gorge": [_identical_game(0), _excluded_game(1, "stall")],
            }
            _dir_traces(tmp, "canon-fixed", games)
            known = os.path.join(tmp, "known.tsv")
            with open(known, "w", encoding="utf-8") as fh:
                fh.write("projection\tseat0.life\t\t\tgaussian\tsynthetic\n")
            text = classes.m2([tmp], known)
            self.assertEqual(text.splitlines()[0],
                             "m2: 1 compared, 1 identical, 0 first differences with an issue, "
                             "0 unexplained, 1 stalls")

    def test_excluded_games_split_by_their_detail(self):
        # #3437: an excluded game's cause is its reason and the X record's detail, matched by a
        # row like a first difference; it stays out of `compared` either way (X7).
        with tempfile.TemporaryDirectory(dir=HERE) as tmp:
            games = {
                "gaussian": [_identical_game(0), _excluded_game(1, "unencodable"),
                             _excluded_game(2, "chance")],
                "gorge": [_identical_game(0), _excluded_game(1, "unencodable"),
                          _excluded_game(2, "chance")],
            }
            _dir_traces(tmp, "canon-fixed", games)
            row = _rows(classes.census([tmp]))[("canon-fixed", "gaussian~gorge")]
            self.assertEqual(row["excluded_subclasses"],
                             [{"class": "chance", "fields": "cap", "count": 1},
                              {"class": "unencodable", "fields": "cap", "count": 1}])
            known = os.path.join(tmp, "known.tsv")
            with open(known, "w", encoding="utf-8") as fh:
                fh.write("unencodable	ca*	#1		gorge	synthetic\n")
            lines = classes.m2([tmp], known).splitlines()
            self.assertEqual(lines[0], "m2: 1 compared, 1 identical, 0 first differences with "
                                       "an issue, 0 unexplained, 0 stalls")
            self.assertEqual(lines[1:], ["excluded: 1 with an issue, 1 unexplained",
                                         "   chance:cap 1"])

    def test_m2_exit_code_is_zero(self):
        with tempfile.TemporaryDirectory(dir=HERE) as tmp:
            self._run(tmp)
            known = os.path.join(tmp, "known.tsv")
            open(known, "w", encoding="utf-8").close()
            r = subprocess.run([sys.executable, "-I", os.path.join(HERE, "classes.py"), "m2", tmp,
                                "--known", known], capture_output=True, text=True)
            self.assertEqual(r.returncode, 0, r.stderr)
            self.assertTrue(r.stdout.startswith("m2: 12 compared, 0 identical, 0 first "
                                                "differences with an issue, 12 unexplained, 0 stalls"))


class Determinism(unittest.TestCase):
    def test_cli_json_is_byte_identical_across_runs(self):
        with tempfile.TemporaryDirectory(dir=HERE) as tmp:
            root = os.path.join(tmp, "run")
            _dir_traces(root, "canon-fixed", _diverging(12))
            outs = []
            for i in range(2):
                out = os.path.join(tmp, f"census{i}.json")
                r = subprocess.run([sys.executable, "-I", os.path.join(HERE, "classes.py"),
                                    "census", root, "--json", out],
                                   capture_output=True, text=True)
                self.assertEqual(r.returncode, 0, r.stderr)
                with open(out, "rb") as fh:
                    outs.append(fh.read())
            self.assertEqual(outs[0], outs[1])
            doc = json.loads(outs[0].decode("utf-8"))
            self.assertEqual(doc["schema"], classes.SCHEMA)
            # sort_keys: the serialised document is the sorted-keys dump of itself
            self.assertEqual(outs[0].decode("utf-8"),
                             json.dumps(doc, indent=1, sort_keys=True) + "\n")

    def test_m2_text_is_identical_across_runs(self):
        with tempfile.TemporaryDirectory(dir=HERE) as tmp:
            _dir_traces(tmp, "canon-fixed", _diverging(12))
            known = os.path.join(tmp, "known.tsv")
            with open(known, "w", encoding="utf-8") as fh:
                fh.write("projection\tseat0.life\t\t\tgaussian\tsynthetic\n")
            self.assertEqual(classes.m2([tmp], known), classes.m2([tmp], known))


class KnownFile(unittest.TestCase):
    def test_reads_the_committed_tsv(self):
        rows = classes.read_known(os.path.join(HERE, "known-classes.tsv"))
        self.assertTrue(rows)
        for row in rows:
            self.assertIn(row["owner"], ("gaussian", "gorge", "adapter"), row)
            self.assertTrue(row["note"].strip(), row)
            # never a card, person or machine name; only the seven columns, each row with its corpus
            self.assertEqual(len(row), 7, row)
            self.assertTrue(row["corpus"], row)

    def test_a_bad_line_names_the_line(self):
        with tempfile.TemporaryDirectory(dir=HERE) as tmp:
            path = os.path.join(tmp, "bad.tsv")
            with open(path, "w", encoding="utf-8") as fh:
                fh.write("projection\tseat0.life\n")
            with self.assertRaises(ValueError) as cm:
                classes.read_known(path)
            self.assertIn("bad.tsv:1", str(cm.exception))


if __name__ == "__main__":
    unittest.main()
