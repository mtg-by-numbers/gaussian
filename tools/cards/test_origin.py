"""Unit tests for tools/cards/origin.py on a synthetic release (invented ids, no card text)."""

import gzip
import io
import json
from contextlib import redirect_stdout
from pathlib import Path
import re
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import origin as og  # noqa: E402

FRONT = HERE.parents[1] / "crates" / "gx-front" / "src"


def write_release(root, tag, faces, source, excluded=()):
    """faces: {id: tree}; source: {id: (layout, set_type, set, status)}: status is the Commander
    legality word."""
    root.mkdir(parents=True)
    man = {"tag": tag, "grammar": {"version": "0.0.1"}, "model": {"schema_version": 1},
           "population": {"excluded_oracle_ids": list(excluded)}}
    (root / "manifest.json").write_text(json.dumps(man))
    with gzip.open(root / "faces.jsonl.gz", "wt") as f:
        for oid, tree in faces.items():
            ident = {"provider_id": oid, "face_index": 0}
            f.write(json.dumps({"identity": ident, "readings": [{"card": tree}]}) + "\n")
    with gzip.open(root / "oracle-source.jsonl.gz", "wt") as f:
        f.write("[\n")
        for oid, (layout, st, code, status) in source.items():
            rec = {"oracle_id": oid, "layout": layout, "set_type": st, "set": code,
                   "legalities": {"commander": status}}
            f.write(json.dumps(rec) + ",\n")
        f.write("]\n")


def write_verdicts(path, rows):
    path.write_text("gx-cache 2 0 k\n" + "".join(oid + "".join("\t" + w for w in ws) + "\n" for oid, ws in rows.items()))


def run(*args):
    buf = io.StringIO()
    with redirect_stdout(buf):
        og.main(list(args))
    return buf.getvalue()


# ids: p* pool cards, r* pool cards refused the same way in both releases, o* outside the pool,
# x* outside the population, g* in the older release only
REFUSED_BOTH = {
    "r-a": ["Operand::Term[a/b]", "engine:b"],
    "r-b": ["Ability::Primitive[a]", "shape:a", "engine:c"],
    "r-c": ["Layout::flip", "Thing::Other", "shape:b", "engine:b"],
    "r-d": ["Layout::split", "Thing::Variant", "shape:c", "engine:d"],
    "r-e": ["Thing::Variant", "shape:a", "engine:b"],
}
NEW_VERDICTS = {
    "p-gram": ["Status::ambiguous"],
    "p-kind": ["Thing::Variant"],
    "p-mix": ["shape:a", "engine:b"],
    "p-keep": [],     # lowered, tree changed, lowered before
    "p-lost": ["Layout::split"],  # lowered before, refused now
    "p-new": [],      # not in the older release
    **REFUSED_BOTH,
}
OLD_VERDICTS = {"p-gram": ["Status::ambiguous"], "p-keep": [], "p-lost": [], "p-kind": ["Thing::Variant"], "p-mix": ["engine:b"],
                **REFUSED_BOTH}
# Cards with a word of each origin: no two origins have the same count, so a swapped label fails
# the origin table, not only the word mapping.
ORIGIN_TABLE = {
    "grammar": {"any": 1, "only": 1, "single": 1},  # p-gram
    "generic": {"any": 2, "only": 0, "single": 0},  # r-a r-b
    "layout": {"any": 3, "only": 1, "single": 1},   # p-lost r-c r-d
    "kind": {"any": 4, "only": 1, "single": 1},     # p-kind r-c r-d r-e
    "shape": {"any": 5, "only": 0, "single": 0},    # p-mix r-b r-c r-d r-e
    "engine": {"any": 6, "only": 0, "single": 0},   # p-mix r-a r-b r-c r-d r-e
}
# Every refusal word the front end makes, by class, and the origin it must get.
WORD_ORIGIN = {
    "Status::ambiguous": "grammar",
    "Operand::Term[a/b]": "generic",
    "Operand::Vocabulary[a]": "generic",
    "Ability::Primitive[a]": "generic",
    "Change::Primitive[a]": "generic",
    "Layout::split": "layout",
    "Thing::Variant": "kind",
    "Operand::List": "kind",        # an Operand node kind, not a generic form
    "shape:a": "shape",
    "engine:b": "engine",
}


class OriginTest(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        tmp = Path(self._tmp.name)
        names = list(NEW_VERDICTS) + ["o-pool"]
        src = {o: ("normal", "core", "aaa" if o != "p-new" else "bbb", "legal") for o in names}
        src["x-pop"] = ("token", "token", "aaa", "not_legal")
        src["x-ban"] = ("normal", "core", "aaa", "banned")  # no face, but our pool rule would take it
        new_trees = {o: {"t": o} for o in names}
        new_trees["p-keep"] = {"t": "changed"}
        write_release(tmp / "new", "rel-new", new_trees, src, excluded=["x-pop"])
        old_names = [o for o in names if o != "p-new"]
        old_src = {o: src[o] for o in old_names}
        old_src["g-gone"] = ("normal", "core", "bbb", "legal")  # the new release dropped it
        write_release(tmp / "old", "rel-old", {o: {"t": o} for o in old_names + ["g-gone"]}, old_src)
        self.new, self.old = str(tmp / "new"), str(tmp / "old")
        write_verdicts(tmp / "new.tsv", NEW_VERDICTS)
        write_verdicts(tmp / "old.tsv", OLD_VERDICTS)
        (tmp / "compiled").write_text("p-keep\n")
        self.nv, self.ov, self.compiled, self.tmp = str(tmp / "new.tsv"), str(tmp / "old.tsv"), str(tmp / "compiled"), tmp

    def report(self, *extra):
        return json.loads(run("--release", self.new, "--verdicts", self.nv, "--compiled", str(self.compiled),
                              "--prev-release", self.old, "--prev-verdicts", self.ov, "--json", *extra))

    def test_prefix_classes(self):
        self.assertEqual({w: og.origin(w) for w in WORD_ORIGIN}, WORD_ORIGIN)
        self.assertEqual(sorted(set(WORD_ORIGIN.values())), sorted(og.ORDER))

    def test_funnel_stages(self):
        f = self.report()["funnel"]
        rows = dict(f["rows"])
        self.assertEqual(rows["snapshot records"], 14)
        self.assertEqual(rows["outside the grammar's population (no face published)"], 2)  # x-pop x-ban
        self.assertEqual(rows["outside our pool"], 1)  # o-pool
        self.assertEqual(rows["refused by the front end"], 9)
        self.assertEqual(f["counts"], [["cards", 11], ["lowered", 2], ["compiled", 1]])

    def test_outside_population_legal_counts_banned(self):
        op = self.report()["outside_population"]
        self.assertEqual(op["legal_in_a_tracked_format"], 1)  # x-ban; x-pop is not_legal
        self.assertEqual(op["legal_by_kind"], [["normal/core", 1]])

    def test_origin_counts_any_vs_only(self):
        r = self.report()
        # a card with words of several origins is in "any" of each, in "only" of none
        self.assertEqual(r["origins"], ORIGIN_TABLE)
        self.assertEqual(r["one_word_cards"], 3)

    def test_top_words_by_origin(self):
        tops = {o: sorted(w["word"] for w in ws) for o, ws in self.report()["top_words"].items()}
        self.assertEqual(tops, {
            "grammar": ["Status::ambiguous"],
            "generic": ["Ability::Primitive[a]", "Operand::Term[a/b]"],
            "layout": ["Layout::flip", "Layout::split"],
            "kind": ["Thing::Other", "Thing::Variant"],
            "shape": ["shape:a", "shape:b", "shape:c"],
            "engine": ["engine:b", "engine:c", "engine:d"],
        })

    def test_diff_lists(self):
        out = self.tmp / "ids"
        d = self.report("--ids-out", str(out))["diff"]
        self.assertEqual(d["counts"]["lost"], 1)
        self.assertEqual(d["counts"]["changed_meaning"], 1)
        self.assertEqual(d["counts"]["gained"], 1)
        self.assertEqual((out / "lost.ids").read_text(), "p-lost\n")
        self.assertEqual((out / "changed.ids").read_text(), "p-keep\n")
        self.assertEqual((out / "gained.ids").read_text(), "p-new\n")
        self.assertEqual(d["transitions"], {"lowered -> lowered": 1})
        self.assertEqual(d["counts"]["gone"], 1)  # g-gone
        self.assertEqual(d["counts"]["new"], 1)  # p-new

    def test_set_filter(self):
        r = self.report("--set", "BBB")
        self.assertEqual(r["funnel"]["counts"], [["cards", 1], ["lowered", 1], ["compiled", 0]])
        self.assertEqual(r["diff"]["counts"]["gained"], 1)
        self.assertEqual(r["diff"]["counts"]["lost"], 0)
        # a dropped card is placed by the older release's record: g-gone was in set bbb
        self.assertEqual(r["diff"]["counts"]["gone"], 1)
        self.assertEqual(self.report("--set", "aaa")["diff"]["counts"]["gone"], 0)

    def test_set_takes_several_codes(self):
        r = self.report("--set", "aaa, BBB")
        self.assertEqual(r["funnel"]["counts"][0], ["cards", 11])
        self.assertEqual(r["diff"]["counts"]["gone"], 1)

    def test_a_schema_move_alone_changes_no_reading(self):
        # Every face carries the release's schema version; a move restamps them all.
        src = {o: ("normal", "core", "aaa", "legal") for o in ("p-keep", "p-kind")}
        write_release(self.tmp / "s1", "rel-s1", {"p-keep": {"t": 1, "schema_version": 1}, "p-kind": {"t": 2, "schema_version": 1}}, src)
        write_release(self.tmp / "s2", "rel-s2", {"p-keep": {"t": 1, "schema_version": 2}, "p-kind": {"t": 3, "schema_version": 2}}, src)
        d = json.loads(run("--release", str(self.tmp / "s2"), "--verdicts", self.nv, "--prev-release", str(self.tmp / "s1"),
                           "--prev-verdicts", self.ov, "--json"))["diff"]
        self.assertEqual(d["counts"]["changed"], 1)  # p-kind's tree; p-keep only has a new stamp
        self.assertEqual(d["counts"]["changed_meaning"], 0)

    def test_set_ids_out_lists_the_sets_cards_that_have_a_face(self):
        out = self.tmp / "set.ids"
        txt = run("--release", self.new, "--set", "bbb,aaa", "--set-ids-out", str(out))
        ids = out.read_text().split()
        self.assertEqual(ids, sorted(list(NEW_VERDICTS) + ["o-pool"]))  # x-pop and x-ban have no face
        self.assertEqual(txt, "set bbb,aaa: 14 records, 12 with a face, 2 without\n")
        run("--release", self.new, "--set", "bbb", "--set-ids-out", str(out))
        self.assertEqual(out.read_text(), "p-new\n")

    def queue(self, stages, *extra):
        """The queue of sets aaa and bbb with every card supported but `stages`."""
        ids = list(NEW_VERDICTS) + ["o-pool"]
        lines = [o + "\t" + "\t".join(stages.get(o, ["supported"])) + "\n" for o in ids]
        (self.tmp / "cards.tsv").write_text("".join(lines))
        return run("--release", self.new, "--set", "aaa,bbb", "--queue", str(self.tmp / "cards.tsv"), *extra)

    def test_queue_lists_what_stops_each_card_in_the_pool_or_not(self):
        stages = {
            "o-pool": ["lower", "Thing::Variant", "shape:z"],  # outside the pool: no census counts it
            "p-kind": ["lower", "Thing::Variant"],
            "p-mix": ["compile", "engine:q r"],
        }
        r = json.loads(self.queue(stages, "--verdicts", self.nv, "--prev-release", self.old, "--json"))
        self.assertEqual((r["records"], r["with_a_face"], r["supported"]), (14, 12, 9))
        self.assertEqual(r["todo"], [
            {"id": "o-pool", "stage": "lower", "reasons": ["Thing::Variant", "shape:z"]},
            {"id": "p-kind", "stage": "lower", "reasons": ["Thing::Variant"]},
            {"id": "p-mix", "stage": "compile", "reasons": ["engine:q r"]},
        ])
        by = {x["reason"]: (x["set_cards"], x["pool_cards"]) for x in r["reasons"]}
        # pool cards: the census's count of cards with the word (p-kind, r-d, r-e), not this set's
        self.assertEqual(by, {"Thing::Variant": (2, 3), "shape:z": (1, 0), "compile: engine:q r": (1, 0)})
        self.assertEqual([x["id"] for x in r["without_a_face"]], ["x-ban", "x-pop"])
        self.assertEqual(r["new_since"], {"against": "rel-old", "ids": ["p-new"]})

    def test_queue_text_says_x_of_y_supported(self):
        txt = self.queue({"p-kind": ["lower", "Thing::Variant"]})
        self.assertIn("14 records, 12 with a face: 11 of 12 supported, 1 not\n", txt)
        self.assertIn("  p-kind  lower    Thing::Variant\n", txt)
        self.assertIn("      1        -  Thing::Variant\n", txt)  # no pool census given
        self.assertIn("no face published: x-ban (normal/core)\n", txt)

    def test_queue_refuses_a_list_that_misses_a_card(self):
        (self.tmp / "short.tsv").write_text("p-new\tsupported\n")
        with self.assertRaises(SystemExit) as e:
            run("--release", self.new, "--set", "aaa,bbb", "--queue", str(self.tmp / "short.tsv"))
        self.assertIn("no line for 11 of the sets' cards", str(e.exception))

    def test_set_modes_need_a_set_and_the_report_needs_verdicts(self):
        for args in (["--queue", "x"], ["--set-ids-out", "x"], []):
            with self.assertRaises(SystemExit):
                run("--release", self.new, *args)

    def test_text_ends_funnel_in_census_counts_form(self):
        txt = run("--release", self.new, "--verdicts", self.nv, "--compiled", self.compiled)
        self.assertIn("cards\t11\nlowered\t2\ncompiled\t1\n", txt)


class PrefixesMatchFrontEnd(unittest.TestCase):
    """A renamed prefix in the front end fails here, not silently in a report."""

    def test_prefixes_are_produced_by_the_front_end(self):
        lower = (FRONT / "lower.rs").read_text()
        mech = (FRONT / "lower" / "mech.rs").read_text()
        self.assertIn('format!("Status::{}"', lower)
        self.assertIn('format!("Layout::{}"', lower)
        self.assertIn('format!("shape:{why}")', lower)
        self.assertIn('"engine:', mech)
        self.assertEqual(set(og.PREFIX), {"Status::", "Layout::", "shape:", "engine:"})

    def test_formats_and_pool_statuses_match_the_pool_rule(self):
        src = (FRONT / "ogram.rs").read_text()
        body = re.search(r"const LEGALITY_FORMATS[^=]*=\s*\[(.*?)\];", src, re.S).group(1)
        self.assertEqual(tuple(re.findall(r'"(\w+)"', body)), og.FORMATS)
        for status in og.POOL_STATUSES:
            self.assertIn(f'Some("{status}") =>', src)

    def test_generic_forms_match_the_census_table(self):
        src = (FRONT / "census.rs").read_text()
        body = re.search(r"const GENERIC[^=]*=\s*\[(.*?)\];", src, re.S).group(1)
        pairs = re.findall(r'\("(\w+)",\s*"(\w+)"\)', body)
        self.assertEqual(sorted(f"{a}::{b}[" for a, b in pairs), sorted(og.GENERIC))


if __name__ == "__main__":
    unittest.main()
