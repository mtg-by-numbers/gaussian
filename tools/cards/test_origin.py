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
    """faces: {id: tree}; source: {id: (layout, set_type, set, legal)}."""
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
        for oid, (layout, st, code, legal) in source.items():
            rec = {"oracle_id": oid, "layout": layout, "set_type": st, "set": code,
                   "legalities": {"commander": "legal" if legal else "not_legal"}}
            f.write(json.dumps(rec) + ",\n")
        f.write("]\n")


def write_verdicts(path, rows):
    path.write_text("gx-cache 2 0 k\n" + "".join(oid + "".join("\t" + w for w in ws) + "\n" for oid, ws in rows.items()))


def run(*args):
    buf = io.StringIO()
    with redirect_stdout(buf):
        og.main(list(args))
    return buf.getvalue()


# ids: p* pool cards, o* outside the pool, x* outside the population
NEW_VERDICTS = {
    "p-gram": ["Status::ambiguous"],
    "p-kind": ["Thing::Variant"],
    "p-mix": ["shape:a", "engine:b"],
    "p-keep": [],     # lowered, tree changed, lowered before
    "p-lost": ["Layout::split"],  # lowered before, refused now
    "p-new": [],      # not in the older release
}
OLD_VERDICTS = {"p-gram": ["Status::ambiguous"], "p-keep": [], "p-lost": [], "p-kind": ["Thing::Variant"], "p-mix": ["engine:b"]}


class OriginTest(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        tmp = Path(self._tmp.name)
        names = list(NEW_VERDICTS) + ["o-pool"]
        src = {o: ("normal", "core", "aaa" if o != "p-new" else "bbb", True) for o in names}
        src["x-pop"] = ("token", "token", "aaa", False)
        new_trees = {o: {"t": o} for o in names}
        new_trees["p-keep"] = {"t": "changed"}
        write_release(tmp / "new", "rel-new", new_trees, src, excluded=["x-pop"])
        old_names = [o for o in names if o != "p-new"]
        write_release(tmp / "old", "rel-old", {o: {"t": o} for o in old_names}, {o: src[o] for o in old_names})
        self.new, self.old = str(tmp / "new"), str(tmp / "old")
        write_verdicts(tmp / "new.tsv", NEW_VERDICTS)
        write_verdicts(tmp / "old.tsv", OLD_VERDICTS)
        (tmp / "compiled").write_text("p-keep\n")
        self.nv, self.ov, self.compiled, self.tmp = str(tmp / "new.tsv"), str(tmp / "old.tsv"), str(tmp / "compiled"), tmp

    def report(self, *extra):
        return json.loads(run("--release", self.new, "--verdicts", self.nv, "--compiled", str(self.compiled),
                              "--prev-release", self.old, "--prev-verdicts", self.ov, "--json", *extra))

    def test_prefix_classes(self):
        got = {w: og.origin(w) for w in ["Status::x", "Layout::x", "shape:x", "engine:x", "Operand::Term[a/b]",
                                        "Operand::Vocabulary[a]", "Ability::Primitive[a]", "Change::Primitive[a]", "Thing::Variant"]}
        self.assertEqual(sorted(set(got.values())), sorted(og.ORDER))
        self.assertEqual(got["Thing::Variant"], "kind")

    def test_funnel_stages(self):
        f = self.report()["funnel"]
        rows = dict(f["rows"])
        self.assertEqual(rows["snapshot records"], 8)
        self.assertEqual(rows["outside the grammar's population (no face published)"], 1)  # x-pop
        self.assertEqual(rows["outside our pool"], 1)  # o-pool
        self.assertEqual(rows["refused by the front end"], 4)
        self.assertEqual(f["counts"], [["cards", 6], ["lowered", 2], ["compiled", 1]])

    def test_origin_counts_any_vs_only(self):
        r = self.report()
        o = r["origins"]
        self.assertEqual(o["grammar"], {"any": 1, "only": 1, "single": 1})
        self.assertEqual(o["kind"], {"any": 1, "only": 1, "single": 1})
        # the card with a shape word and an engine word is in "any" of both, in "only" of neither
        self.assertEqual(o["shape"], {"any": 1, "only": 0, "single": 0})
        self.assertEqual(o["engine"], {"any": 1, "only": 0, "single": 0})
        self.assertEqual(o["layout"]["any"], 1)
        self.assertEqual(r["one_word_cards"], 3)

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

    def test_set_filter(self):
        r = self.report("--set", "BBB")
        self.assertEqual(r["funnel"]["counts"], [["cards", 1], ["lowered", 1], ["compiled", 0]])
        self.assertEqual(r["diff"]["counts"]["gained"], 1)
        self.assertEqual(r["diff"]["counts"]["lost"], 0)

    def test_text_ends_funnel_in_census_counts_form(self):
        txt = run("--release", self.new, "--verdicts", self.nv, "--compiled", self.compiled)
        self.assertIn("cards\t6\nlowered\t2\ncompiled\t1\n", txt)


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

    def test_generic_forms_match_the_census_table(self):
        src = (FRONT / "census.rs").read_text()
        body = re.search(r"const GENERIC[^=]*=\s*\[(.*?)\];", src, re.S).group(1)
        pairs = re.findall(r'\("(\w+)",\s*"(\w+)"\)', body)
        self.assertEqual(sorted(f"{a}::{b}[" for a, b in pairs), sorted(og.GENERIC))


if __name__ == "__main__":
    unittest.main()
