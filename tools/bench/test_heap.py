"""Unit tests for tools/bench/heap.py on pure fixtures.

  python3 -I -m unittest tools/bench/test_heap.py

No test invokes cargo, valgrind, ms_print, or writes to /tmp.
"""

import io
import json
import os
import sys
import tempfile
import unittest
import unittest.mock
from contextlib import redirect_stderr, redirect_stdout

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import heap as hp  # noqa: E402


# Tiny hand-written DHAT JSON fixture for `--games 0`.
DHAT_0_FIXTURE = {
    "dhatFileVersion": 2,
    "mode": "heap",
    "verb": "Allocated",
    "bklt": True,
    "bkacc": True,
    "tu": "instrs",
    "Mtu": "Minstr",
    "tuth": 500,
    "cmd": "xengine --seats 2 --decks pair --games 0",
    "pid": 1001,
    "te": 10_000_000,
    "tg": 7_500_000,
    "ftbl": [
        "[root]",
        "0x1001: alloc (library/alloc/src/alloc.rs:101)",
        "0x1002: <alloc::raw_vec::RawVec<gx_front::lower::Lowered>>::grow_one (library/alloc/src/raw_vec/mod.rs:188)",
        "0x1003: gx_front::inflate::gunzip (inflate.rs:312)",
        "0x1004: faces<gx_bench::real_cmdr::names::{impl#0}::load::{closure_env#2}> (ogram.rs:336)",
        "0x1005: load (names.rs:193)",
        "0x1006: gx_front::ogram::read (ogram.rs:143)",
        "0x1007: gx_front::lower::cached (lower.rs:575)",
        "0x1008: <alloc::vec::Vec<gx_front::lower::Lowered> as core::clone::Clone>::clone (library/alloc/src/vec/mod.rs:3823)",
        "0x1009: gx_front::lower::cached (lower.rs:576)",
        "0x100A: parse_verdicts (cache.rs:165)",
        "0x100B: verdicts (lower.rs:559)",
        "0x100C: <gx_front::ogram::Release>::source_index (ogram.rs:255)",
        "0x100D: legalities (ogram.rs:312)",
        "0x100E: load (link.rs:85)",
        "0x100F: load (link.rs:86)",
        "0x1010: insert (names.rs:235)",
        "0x1011: <gx_bench::real::RealBook>::of (real.rs:511)",
        "0x1012: xengine::run (xengine.rs:421)",
        "0x1013: xengine::format_digest_line (xengine.rs:388)",
        "0x1014: _dl_init (in /usr/lib/x86_64-linux-gnu/ld-linux-x86-64.so.2)",
        "0x1015: gx_core::control::step (mod.rs:700)",
    ],
    "pps": [
        # Names::load -> gunzip peak buffer
        {"tb": 600_000, "tbk": 2, "mb": 400_000, "mbk": 1, "gb": 400_000, "gbk": 1, "eb": 0, "ebk": 0, "fs": [1, 3, 4, 5]},
        # Names::load -> ogram::read compressed buffer
        {"tb": 30_000, "tbk": 1, "mb": 30_000, "mbk": 1, "gb": 30_000, "gbk": 1, "eb": 0, "ebk": 0, "fs": [1, 6, 5]},
        # Pool.lowered (skips RawVec<Lowered> frame to fold into gx_front::lower::cached)
        {"tb": 50_000, "tbk": 20, "mb": 20_000, "mbk": 10, "gb": 20_000, "gbk": 10, "eb": 0, "ebk": 0, "fs": [1, 2, 7]},
        # MEMO_LOWERED clone (lives to t-end)
        {"tb": 18_000, "tbk": 10, "mb": 18_000, "mbk": 10, "gb": 18_000, "gbk": 10, "eb": 18_000, "ebk": 10, "fs": [1, 8, 9]},
        # Pool.verdicts
        {"tb": 9_000, "tbk": 100, "mb": 9_000, "mbk": 100, "gb": 9_000, "gbk": 100, "eb": 0, "ebk": 0, "fs": [1, 10]},
        # MEMO_VERDICTS (lives to t-end)
        {"tb": 8_000, "tbk": 100, "mb": 8_000, "mbk": 100, "gb": 8_000, "gbk": 100, "eb": 8_000, "ebk": 100, "fs": [1, 11]},
        # SourceIndex memo (lives to t-end)
        {"tb": 15_000, "tbk": 50, "mb": 15_000, "mbk": 50, "gb": 15_000, "gbk": 50, "eb": 15_000, "ebk": 50, "fs": [1, 12]},
        # Pool.legal
        {"tb": 3_000, "tbk": 20, "mb": 3_000, "mbk": 20, "gb": 3_000, "gbk": 20, "eb": 0, "ebk": 0, "fs": [1, 13]},
        # Pool.by_id and Pool.by_name
        {"tb": 1_200, "tbk": 10, "mb": 1_200, "mbk": 10, "gb": 1_200, "gbk": 10, "eb": 0, "ebk": 0, "fs": [1, 14]},
        {"tb": 800, "tbk": 8, "mb": 800, "mbk": 8, "gb": 800, "gbk": 8, "eb": 0, "ebk": 0, "fs": [1, 15]},
        # Names tables (built post-gunzip so gb=0)
        {"tb": 12_000, "tbk": 40, "mb": 0, "mbk": 0, "gb": 0, "gbk": 0, "eb": 0, "ebk": 0, "fs": [1, 16]},
        # Linked book (built post-Names so gb=0)
        {"tb": 4_000, "tbk": 15, "mb": 0, "mbk": 0, "gb": 0, "gbk": 0, "eb": 0, "ebk": 0, "fs": [1, 17]},
        # Non-gaussian runtime frame (ftbl[20] == _dl_init)
        {"tb": 500, "tbk": 2, "mb": 500, "mbk": 2, "gb": 500, "gbk": 2, "eb": 500, "ebk": 2, "fs": [20]},
    ],
}

# Hand-written DHAT JSON fixture for `--games 50`: identical start-up plus driver-only Vec and digest String.
DHAT_50_FIXTURE = {
    **DHAT_0_FIXTURE,
    "cmd": "xengine --seats 2 --decks pair --games 50",
    "pps": list(DHAT_0_FIXTURE["pps"]) + [
        # Driver per-game Vec<SeatDeck> in xengine::run
        {"tb": 4_000, "tbk": 50, "mb": 80, "mbk": 1, "gb": 0, "gbk": 0, "eb": 0, "ebk": 0, "fs": [1, 18]},
        # Driver per-game digest String in xengine::format_digest_line
        {"tb": 3_500, "tbk": 50, "mb": 70, "mbk": 1, "gb": 0, "gbk": 0, "eb": 0, "ebk": 0, "fs": [1, 19, 18]},
    ],
}


MS_PRINT_FIXTURE = """\
--------------------------------------------------------------------------------
Command:            xengine --seats 2 --decks pair --games 0
Massif arguments:   --pages-as-heap=no --depth=50 --massif-out-file=massif-g0.out
ms_print arguments: massif-g0.out
--------------------------------------------------------------------------------

Number of snapshots: 42
 Detailed snapshots: [4, 11, 25, 31 (peak), 40]

--------------------------------------------------------------------------------
  n        time(i)         total(B)   useful-heap(B) extra-heap(B)    stacks(B)
--------------------------------------------------------------------------------
 30      7,100,000      120,000,000      118,000,000     2,000,000            0
 31      7,500,000      510,000,000      505,500,000     4,500,000            0
99.12% (505,500,000B) (heap allocation functions) malloc/new/new[], --alloc-fns, etc.
->78.43% (400,000,000B) 0x4263D28: gx_front::inflate::gunzip (inflate.rs:312)
| ->78.43% (400,000,000B) 0x415AE93: load (names.rs:193)
->05.88% (30,000,000B) 0x426A54F: gx_front::ogram::read (ogram.rs:143)
->14.80% (75,500,000B) in 12 places, all below massif's threshold (1.00%)

--------------------------------------------------------------------------------
  n        time(i)         total(B)   useful-heap(B) extra-heap(B)    stacks(B)
--------------------------------------------------------------------------------
 32      8,000,000       90,000,000       88,000,000     2,000,000            0
"""


TYPE_SIZES_FIXTURE = """\
print-type-size type: `lower::Lowered`: 240 bytes, alignment: 8 bytes
print-type-size     field `.oracle_id`: 24 bytes
print-type-size     field `.name`: 24 bytes
print-type-size     field `.card`: 136 bytes
print-type-size     field `.levels`: 24 bytes
print-type-size     field `.kinds`: 24 bytes
print-type-size     field `.layout`: 1 bytes
print-type-size     end padding: 7 bytes
print-type-size type: `card::Card`: 136 bytes, alignment: 8 bytes
print-type-size     field `.types`: 24 bytes
print-type-size     field `.supertypes`: 24 bytes
print-type-size     field `.subtypes`: 24 bytes
print-type-size     field `.abilities`: 24 bytes
print-type-size     field `.pt`: 6 bytes
print-type-size     field `.cost`: 33 bytes
print-type-size     end padding: 1 bytes
print-type-size type: `control::Decision`: 12 bytes, alignment: 4 bytes
print-type-size     field `.tag`: 4 bytes
print-type-size     field `.frame`: 2 bytes
print-type-size     field `.count`: 2 bytes
print-type-size     field `.seat`: 1 bytes
print-type-size     field `.answerer`: 1 bytes
print-type-size     field `.topic`: 1 bytes
print-type-size     field `.kind`: 1 bytes
"""


class DhatParsingAndFoldingTests(unittest.TestCase):
    def test_first_gaussian_frame_skips_alloc_and_std_wrappers(self):
        # RawVec<gx_front::lower::Lowered> is in library/alloc and must be skipped.
        frames = [
            "0x1001: alloc (library/alloc/src/alloc.rs:101)",
            "0x1002: <alloc::raw_vec::RawVec<gx_front::lower::Lowered>>::grow_one (library/alloc/src/raw_vec/mod.rs:188)",
            "0x1007: gx_front::lower::cached (lower.rs:575)",
        ]
        self.assertEqual(hp.first_gaussian_frame(frames), ("gx_front", "gx_front::lower::cached"))

    def test_first_gaussian_frame_handles_inlined_short_names(self):
        frames = [
            "0x1001: alloc (library/alloc/src/alloc.rs:101)",
            "0x100E: load (link.rs:85)",
        ]
        self.assertEqual(hp.first_gaussian_frame(frames), ("gx_bench", "gx_bench::link::load"))
        self.assertEqual(
            hp.first_gaussian_frame(["0x2001: run_one_game (xengine.rs:487)"]),
            ("xengine", "xengine::run_one_game"),
        )
        self.assertEqual(
            hp.first_gaussian_frame(["0x2002: gx_oracle::canon::start::StartGame::write::<alloc::string::String> (start.rs:10)"]),
            ("gx_oracle", "gx_oracle::canon::start::StartGame::write"),
        )

    def test_first_gaussian_frame_fallback_non_gaussian(self):
        frames = ["0x1014: _dl_init (in /usr/lib/x86_64-linux-gnu/ld-linux-x86-64.so.2)"]
        self.assertEqual(hp.first_gaussian_frame(frames), ("(non-gaussian)", "_dl_init"))

    def test_parse_dhat_totals_and_folding(self):
        parsed = hp.parse_dhat_doc(DHAT_0_FIXTURE, top_n=20)
        self.assertEqual(parsed["total_bytes"], 751_500)
        self.assertEqual(parsed["total_blocks"], 378)
        self.assertEqual(parsed["peak_bytes"], 505_500)
        self.assertEqual(parsed["peak_blocks"], 312)
        self.assertEqual(parsed["end_bytes"], 41_500)
        self.assertEqual(parsed["end_blocks"], 162)

        top = parsed["top_peak_sites"]
        # Top site is gx_front::inflate::gunzip at 400,000 B.
        self.assertEqual(top[0]["crate"], "gx_front")
        self.assertEqual(top[0]["function"], "gx_front::inflate::gunzip")
        self.assertEqual(top[0]["peak_bytes"], 400_000)

        # Both `lower.rs:575` and `lower.rs:576` fold into `gx_front::lower::cached` (20k + 18k = 38k).
        by_fn = {r["function"]: r for r in top}
        self.assertEqual(by_fn["gx_front::lower::cached"]["peak_bytes"], 38_000)
        self.assertEqual(by_fn["gx_front::lower::cached"]["peak_blocks"], 20)
        # Both `link.rs:85` and `link.rs:86` fold into `gx_bench::link::load` (1200 + 800 = 2000).
        self.assertEqual(by_fn["gx_bench::link::load"]["peak_bytes"], 2_000)

    def test_attribute_parts_and_per_card(self):
        parts = hp.attribute_parts(DHAT_0_FIXTURE, lowered_cards=100)
        by_key = {r["key"]: r for r in parts["parts"]}
        self.assertEqual(by_key["memo_lowered"]["peak_bytes"], 18_000)
        self.assertEqual(by_key["pool_lowered"]["peak_bytes"], 20_000)
        self.assertEqual(by_key["memo_verdicts"]["peak_bytes"], 8_000)
        self.assertEqual(by_key["pool_verdicts"]["peak_bytes"], 9_000)
        self.assertEqual(by_key["source_index_memo"]["peak_bytes"], 15_000)
        self.assertEqual(by_key["pool_legal"]["peak_bytes"], 3_000)
        self.assertEqual(by_key["pool_maps"]["peak_bytes"], 2_000)
        self.assertEqual(parts["pool_maps_split"], {"by_id_peak_bytes": 1_200, "by_name_peak_bytes": 800})
        self.assertEqual(by_key["names_gunzip"]["peak_bytes"], 400_000)
        self.assertEqual(by_key["names_read"]["peak_bytes"], 30_000)
        self.assertEqual(by_key["names_maps"]["total_bytes"], 12_000)
        self.assertEqual(by_key["linked_book"]["total_bytes"], 4_000)
        self.assertEqual(by_key["other"]["peak_bytes"], 500)

        # Sum of peak_bytes across all parts must equal total t-gmax exactly.
        self.assertEqual(sum(r["peak_bytes"] for r in parts["parts"]), parts["total_peak_bytes"])
        self.assertAlmostEqual(parts["per_card"]["memo_lowered_bytes_per_card"], 180.0)
        self.assertAlmostEqual(parts["per_card"]["pool_lowered_bytes_per_card"], 200.0)
        self.assertAlmostEqual(parts["per_card"]["both_copies_bytes_per_card"], 380.0)


class DiffZeroToFiftyTests(unittest.TestCase):
    def test_diff_separates_driver_from_zero_engine_delta(self):
        p0 = hp.parse_dhat_doc(DHAT_0_FIXTURE)
        p50 = hp.parse_dhat_doc(DHAT_50_FIXTURE)
        diff = hp.diff_dhat_runs(p0, p50, games=50)

        self.assertEqual(diff["summary"]["delta_total_bytes"], 7_500)
        self.assertEqual(diff["summary"]["delta_total_blocks"], 100)
        self.assertEqual(diff["summary"]["delta_peak_bytes"], 0)
        self.assertEqual(diff["summary"]["delta_end_bytes"], 0)
        self.assertAlmostEqual(diff["summary"]["delta_total_bytes_per_game"], 150.0)

        self.assertEqual(diff["engine_delta_total_bytes"], 0)
        self.assertEqual(diff["engine_sites"], [])
        self.assertEqual(diff["driver_delta_total_bytes"], 7_500)
        driver_fns = {r["function"]: r["delta_total_bytes"] for r in diff["driver_sites"]}
        self.assertEqual(driver_fns["xengine::run"], 4_000)
        self.assertEqual(driver_fns["xengine::format_digest_line"], 3_500)

    def test_diff_flags_core_engine_allocation_if_present(self):
        leaky_50 = {
            **DHAT_50_FIXTURE,
            "pps": list(DHAT_50_FIXTURE["pps"]) + [
                {"tb": 256, "tbk": 4, "mb": 64, "mbk": 1, "gb": 0, "gbk": 0, "eb": 0, "ebk": 0, "fs": [1, 21]},
            ],
        }
        diff = hp.diff_dhat_runs(hp.parse_dhat_doc(DHAT_0_FIXTURE), hp.parse_dhat_doc(leaky_50), games=50)
        self.assertEqual(diff["engine_delta_total_bytes"], 256)
        self.assertEqual(len(diff["engine_sites"]), 1)
        self.assertEqual(diff["engine_sites"][0]["crate"], "gx_core")


class MassifRssAndTypeSizesTests(unittest.TestCase):
    def test_parse_ms_print_peak_snapshot(self):
        parsed = hp.parse_ms_print(MS_PRINT_FIXTURE)
        self.assertIsNotNone(parsed)
        self.assertEqual(parsed["snapshot_count"], 42)
        self.assertEqual(parsed["peak_snapshot"], 31)
        self.assertEqual(parsed["time_i"], 7_500_000)
        self.assertEqual(parsed["total_bytes"], 510_000_000)
        self.assertEqual(parsed["useful_heap_bytes"], 505_500_000)
        self.assertEqual(parsed["extra_heap_bytes"], 4_500_000)
        self.assertEqual(parsed["stacks_bytes"], 0)
        self.assertGreaterEqual(len(parsed["top_tree"]), 2)
        self.assertEqual(parsed["top_tree"][0]["bytes"], 400_000_000)

    def test_parse_rss_kb(self):
        self.assertEqual(hp.parse_rss_kb("380540\n"), 380540)
        self.assertIsNone(hp.parse_rss_kb(""))

    def test_parse_print_type_sizes(self):
        parsed = hp.parse_print_type_sizes(
            TYPE_SIZES_FIXTURE, ["lower::Lowered", "card::Card", "control::Decision"]
        )
        self.assertEqual(parsed["lower::Lowered"]["size_bytes"], 240)
        self.assertEqual(parsed["lower::Lowered"]["end_padding_bytes"], 7)
        self.assertEqual(parsed["card::Card"]["size_bytes"], 136)
        self.assertEqual(parsed["card::Card"]["end_padding_bytes"], 1)
        self.assertEqual(parsed["control::Decision"]["size_bytes"], 12)
        self.assertEqual(parsed["control::Decision"]["end_padding_bytes"], 0)

    def test_count_lowered_cache_file(self):
        base = hp.scratch_dir()
        with tempfile.TemporaryDirectory(dir=base, prefix="test-heap-") as td:
            p = os.path.join(td, "lowered-deadbeef01234567.jsonl")
            with open(p, "w", encoding="utf-8") as f:
                f.write("gx-cache 1 3 " + "0" * 64 + "\n")
                f.write('{"a":1}\n{"a":2}\n{"a":3}\n')
            info = hp.count_lowered_cache_file(p)
            self.assertEqual(info["lowered_cards"], 3)
            self.assertEqual(info["body_lines"], 3)


class LoweredCacheVanishTests(unittest.TestCase):
    def test_file_deleted_between_listing_and_stat_is_skipped(self):
        base = hp.scratch_dir()
        with tempfile.TemporaryDirectory(dir=base, prefix="test-heap-vanish-") as td:
            for key, n in (("0000000000000001", 1), ("0000000000000002", 2)):
                with open(os.path.join(td, f"lowered-{key}.jsonl"), "w", encoding="utf-8") as f:
                    f.write("gx-cache 1 %d %s\n" % (n, "0" * 64) + '{"a":1}\n' * n)
            real_listdir = os.listdir

            def listdir_then_delete(path):
                names = real_listdir(path)
                # the cache's eviction (or another job) removes a listed file
                os.remove(os.path.join(td, "lowered-0000000000000001.jsonl"))
                return names

            with unittest.mock.patch.object(hp.os, "listdir", side_effect=listdir_then_delete):
                info = hp.detect_lowered_cache(None, None, 2, td)
            self.assertEqual(info["file_name"], "lowered-0000000000000002.jsonl")

    def test_all_files_deleted_gives_none(self):
        base = hp.scratch_dir()
        with tempfile.TemporaryDirectory(dir=base, prefix="test-heap-vanish-") as td:
            p = os.path.join(td, "lowered-0000000000000001.jsonl")
            with open(p, "w", encoding="utf-8") as f:
                f.write("x\n")
            real_listdir = os.listdir

            def listdir_then_delete(path):
                names = real_listdir(path)
                os.remove(p)
                return names

            with unittest.mock.patch.object(hp.os, "listdir", side_effect=listdir_then_delete):
                self.assertIsNone(hp.detect_lowered_cache(None, None, 2, td))


class LoudSkipWithoutValgrindTests(unittest.TestCase):
    def test_loud_skip_when_valgrind_missing(self):
        base = hp.scratch_dir()
        with tempfile.TemporaryDirectory(dir=base, prefix="test-heap-skip-") as td:
            decks = os.path.join(td, "decks")
            os.makedirs(decks)
            json_out = os.path.join(td, "out.json")
            fake_bin = os.path.join(td, "xengine")
            with open(fake_bin, "wb") as f:
                f.write(b"ELF")

            def fake_tool(name):
                if name in ("valgrind", "ms_print", "strace"):
                    return None
                return None

            fake_build = {
                "name": "release+line-tables-only",
                "profile": "release (fat LTO, 1 codegen unit, CARGO_PROFILE_RELEASE_DEBUG=line-tables-only)",
                "path": fake_bin,
                "sha256": "a" * 64,
                "size_bytes": 3,
            }

            stdout_buf = io.StringIO()
            stderr_buf = io.StringIO()
            with (
                unittest.mock.patch.object(hp, "tool_path", side_effect=fake_tool),
                unittest.mock.patch.object(hp, "build_xengine", return_value=fake_build),
                redirect_stdout(stdout_buf),
                redirect_stderr(stderr_buf),
            ):
                rc = hp.main([
                    "--decks", decks,
                    "--scratch", td,
                    "--no-build",
                    "--skip-rss",
                    "--skip-type-sizes",
                    "--json", json_out,
                ])

            self.assertEqual(rc, 0)
            err = stderr_buf.getvalue()
            out = stdout_buf.getvalue()
            self.assertIn("SKIP", err)
            self.assertIn("valgrind", err)
            self.assertIn("SKIP", out)
            self.assertIn("not measured", out)

            with open(json_out, encoding="utf-8") as f:
                doc = json.load(f)
            self.assertTrue(doc["dhat_0"]["skipped"])
            self.assertTrue(doc["dhat_50"]["skipped"])
            self.assertTrue(doc["massif_0"]["skipped"])
            self.assertEqual(doc["type_sizes"]["status"], "not measured")


if __name__ == "__main__":
    unittest.main()
