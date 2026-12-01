"""Unit tests for tools/cards/schema.py using synthetic deltas (no card text, no network)."""

import hashlib
import json
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import schema as sc  # noqa: E402


def make_entry(version, set_types, remove_types, expected_types, **flags):
    """Build one synthetic history entry whose descriptor sha256 matches the rendered result."""
    types = {k: sc.sort_nested(v) for k, v in expected_types.items()}
    desc = {"changes": {"set": set_types, "remove": remove_types}, **flags}
    raw = sc.render(version, types, desc)
    desc["sha256"] = hashlib.sha256(raw).hexdigest()
    return {"descriptor": desc}, raw


class SchemaRebuildTest(unittest.TestCase):
    def test_rebuild_from_scratch_with_set_update_and_remove(self):
        t1 = {"Alpha": {"Enum": {"variants": [["A", "Unit"]], "adjacent": False}}}
        e1, _ = make_entry(10, t1, [], t1, compact=True, newline=True)

        t2 = {
            "Alpha": {"Enum": {"adjacent": False, "variants": [["A", "Unit"], ["B", "Unit"]]}},
            "Beta": {"Struct": {"Named": [["x", {"Named": "u8"}]]}},
        }
        e2, _ = make_entry(
            11,
            {"Alpha": t2["Alpha"], "Beta": t2["Beta"]},
            [],
            t2,
            epoch_first=True,
            type_order=["Beta", "Alpha"],
            newline=True,
        )

        t3 = {"Beta": t2["Beta"], "Gamma": {"Enum": {"adjacent": False, "variants": [["G", "Unit"]]}}}
        e3, raw3 = make_entry(
            12,
            {"Gamma": t3["Gamma"]},
            ["Alpha"],
            t3,
            newline=True,
        )

        entries = {10: e1, 11: e2, 12: e3}
        got = sc.rebuild(12, entries.__getitem__, start=10)
        self.assertEqual(got, raw3)
        self.assertTrue(got.endswith(b"\n"))
        doc = json.loads(got.decode("utf-8"))
        self.assertEqual(doc["schema_version"], 12)
        self.assertEqual(list(doc["schema"]["types"].keys()), ["Beta", "Gamma"])

    def test_rebuild_from_base_file_cli(self):
        base_types = {"Alpha": {"Enum": {"adjacent": False, "variants": [["A", "Unit"]]}}}
        base_doc = {"schema": {"types": base_types}, "schema_version": 20}
        t21 = {
            "Alpha": base_types["Alpha"],
            "Beta": {"Enum": {"adjacent": True, "variants": [["One", "Unit"]]}},
        }
        e21, raw21 = make_entry(21, {"Beta": t21["Beta"]}, [], t21, newline=True)
        t22 = {"Beta": t21["Beta"]}
        e22, raw22 = make_entry(22, {}, ["Alpha"], t22, newline=True)
        want_sha = hashlib.sha256(raw22).hexdigest()

        here = Path(__file__).resolve().parent
        with tempfile.TemporaryDirectory(prefix=".test-schema-", dir=here) as tmp:
            root = Path(tmp)
            base_file = root / "schema-20.json"
            base_file.write_text(json.dumps(base_doc, indent=2, sort_keys=True) + "\n", encoding="utf-8")
            hist = root / "history"
            hist.mkdir()
            (hist / "21.json").write_text(json.dumps(e21), encoding="utf-8")
            (hist / "22.json").write_text(json.dumps(e22), encoding="utf-8")
            out = root / "schema-22.json"

            rc = sc.main([
                "--dir", str(hist),
                "--base", str(base_file),
                "--target", "22",
                "--out", str(out),
                "--sha256", want_sha,
            ])
            self.assertEqual(rc, 0)
            self.assertEqual(out.read_bytes(), raw22)
            self.assertEqual(hashlib.sha256(raw21).hexdigest(), e21["descriptor"]["sha256"])

    def test_step_sha_mismatch_fails(self):
        t1 = {"Alpha": {"Enum": {"adjacent": False, "variants": [["A", "Unit"]]}}}
        e1, _ = make_entry(1, t1, [], t1, newline=True)
        e1["descriptor"]["sha256"] = "0" * 64
        with self.assertRaisesRegex(ValueError, "sha256 mismatch"):
            sc.rebuild(1, {1: e1}.__getitem__, start=1)

    def test_output_sha_mismatch_fails_cli(self):
        t1 = {"Alpha": {"Enum": {"adjacent": False, "variants": [["A", "Unit"]]}}}
        e1, _ = make_entry(1, t1, [], t1, newline=True)
        here = Path(__file__).resolve().parent
        with tempfile.TemporaryDirectory(prefix=".test-schema-", dir=here) as tmp:
            root = Path(tmp)
            (root / "1.json").write_text(json.dumps(e1), encoding="utf-8")
            with self.assertRaises(SystemExit):
                sc.main([
                    "--dir", str(root),
                    "--start", "1",
                    "--target", "1",
                    "--out", str(root / "out.json"),
                    "--sha256", "0" * 64,
                ])


if __name__ == "__main__":
    unittest.main()
