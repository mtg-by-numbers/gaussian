#!/usr/bin/env python3
"""Unit tests for tools/decks/subs.py."""

import gzip
import io
import json
import shutil
import sqlite3
import subprocess
import sys
import unittest
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
FIXTURES = HERE / "fixtures"
SCRATCH = REPO / "target" / "decks-test"

if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import subs  # noqa: E402


def fid(n: int) -> str:
    return f"00000000-0000-4000-8000-{n:012d}"


def parse_txt_names_rs(text: str) -> list[tuple[int, str, str]]:
    """Mirror crates/gx-bench/src/real_cmdr/names.rs header and line parsing."""
    headers = {
        "commander": "commander",
        "commanders": "commander",
        "deck": "deck",
        "main": "deck",
        "mainboard": "deck",
        "main deck": "deck",
        "sideboard": None,
        "maybeboard": None,
        "considering": None,
    }
    out = []
    section = "deck"
    for raw in text.splitlines():
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        key = line.rstrip(":").strip().lower()
        if key in headers:
            section = headers[key]
            continue
        if section is None:
            continue
        parts = line.split(None, 1)
        if len(parts) == 2 and parts[0].rstrip("xX").isdigit():
            count, name = int(parts[0].rstrip("xX")), parts[1].strip()
        else:
            count, name = 1, line
        out.append((count, name, section))
    return out


def parse_ids_tsv(path: Path) -> list[tuple[int, str, str]]:
    out = []
    for raw in path.read_text(encoding="utf-8").splitlines():
        if not raw.strip():
            continue
        cnt, oid, sec = raw.split("\t")
        out.append((int(cnt), oid, sec))
    return out


def parse_swaps_tsv(path: Path) -> list[dict[str, str]]:
    lines = path.read_text(encoding="utf-8").splitlines()
    hdr = lines[0].split("\t")
    return [dict(zip(hdr, ln.split("\t"))) for ln in lines[1:] if ln.strip()]


def make_carddb(
    path: Path,
    support_rows: list[tuple[str, str, str, str, str | None, str, str | None]],
    meta_rows: list[tuple[str, str]] | None = None,
    create_support: bool = True,
) -> Path:
    con = sqlite3.connect(str(path))
    try:
        if create_support:
            con.execute(
                'CREATE TABLE "support" ('
                '"oracle_id" TEXT NOT NULL, '
                '"engine" TEXT NOT NULL, '
                '"status" TEXT NOT NULL, '
                '"pin" TEXT NOT NULL, '
                '"why" TEXT, '
                '"measured" TEXT NOT NULL, '
                '"writer" TEXT, '
                'PRIMARY KEY ("oracle_id", "engine")) WITHOUT ROWID'
            )
            con.executemany(
                "INSERT INTO support (oracle_id, engine, status, pin, why, measured, writer) "
                "VALUES (?, ?, ?, ?, ?, ?, ?)",
                support_rows,
            )
        if meta_rows is not None:
            con.execute(
                'CREATE TABLE "build_meta" ('
                '"key" TEXT NOT NULL, '
                '"value" TEXT NOT NULL, '
                'PRIMARY KEY ("key")) WITHOUT ROWID'
            )
            con.executemany("INSERT INTO build_meta (key, value) VALUES (?, ?)", meta_rows)
        con.commit()
    finally:
        con.close()
    return path


class TestSubs(unittest.TestCase):
    def setUp(self):
        self.work = SCRATCH / self._testMethodName
        if self.work.exists():
            shutil.rmtree(self.work)
        self.work.mkdir(parents=True, exist_ok=True)

    def tearDown(self):
        if self.work.exists():
            shutil.rmtree(self.work)

    def _run(self, argv: list[str], repo_root: Path | None = None) -> tuple[int, str, str]:
        out_buf = io.StringIO()
        err_buf = io.StringIO()
        with redirect_stdout(out_buf), redirect_stderr(err_buf):
            if repo_root is None:
                rc = subs.run(argv)
            else:
                rc = subs.run(argv, repo_root=repo_root)
        return rc, out_buf.getvalue(), err_buf.getvalue()

    def test_roles_from_minimal_ir(self):
        def role_of(primary: str, abilities: list) -> str:
            return subs.classify_role(primary, [abilities])

        self.assertEqual(role_of("Land", []), "land")
        self.assertEqual(
            role_of("Land", [{"args": {"operation": {"kind": "Draw", "args": {}}}}]),
            "land",
        )
        # Ramp: AddMana, Search mentioning Land, Move->Battlefield not Created mentioning Land
        self.assertEqual(
            role_of("Artifact", [{"args": {"operation": {"kind": "AddMana", "args": {}}}}]),
            "ramp",
        )
        self.assertEqual(
            role_of(
                "Sorcery",
                [
                    {
                        "args": {
                            "operation": {
                                "kind": "Search",
                                "args": {"filter": {"kind": "CardType", "args": "Land"}},
                            }
                        }
                    }
                ],
            ),
            "ramp",
        )
        self.assertEqual(
            role_of(
                "Sorcery",
                [
                    {
                        "args": {
                            "operation": {
                                "kind": "Move",
                                "args": {
                                    "destination": {"Battlefield": {}},
                                    "objects": {"kind": "Matching", "args": {"kind": "CardType", "args": "Land"}},
                                },
                            }
                        }
                    }
                ],
            ),
            "ramp",
        )
        # Move->Battlefield with objects.kind == Created is NOT ramp
        self.assertEqual(
            role_of(
                "Sorcery",
                [
                    {
                        "args": {
                            "operation": {
                                "kind": "Move",
                                "args": {
                                    "destination": {"Battlefield": {}},
                                    "objects": {"kind": "Created", "args": {"kind": "CardType", "args": "Land"}},
                                },
                            }
                        }
                    }
                ],
            ),
            "other",
        )
        # Removal ops
        for op in ("Destroy", "Counter", "DealDamage", "DealDamageFromEach", "FightEach"):
            self.assertEqual(
                role_of("Instant", [{"args": {"operation": {"kind": op, "args": {}}}}]),
                "removal",
                op,
            )
        for dest in ("Exile", "OwnersHand", "Library"):
            self.assertEqual(
                role_of(
                    "Instant",
                    [
                        {
                            "args": {
                                "operation": {
                                    "kind": "Move",
                                    "args": {
                                        "destination": {dest: {}},
                                        "objects": {"kind": "Targets", "args": 0},
                                    },
                                }
                            }
                        }
                    ],
                ),
                "removal",
                dest,
            )
            # Move to Exile without Targets is not removal
            self.assertEqual(
                role_of(
                    "Instant",
                    [
                        {
                            "args": {
                                "operation": {
                                    "kind": "Move",
                                    "args": {
                                        "destination": {dest: {}},
                                        "objects": {"kind": "One", "args": {}},
                                    },
                                }
                            }
                        }
                    ],
                ),
                "other",
                dest,
            )
        # Draw ops
        for op in ("Draw", "DrawUpTo", "DrawThenDiscard"):
            self.assertEqual(
                role_of("Sorcery", [{"args": {"operation": {"kind": op, "args": {}}}}]),
                "draw",
                op,
            )
        # Tokens
        self.assertEqual(
            role_of("Enchantment", [{"args": {"operation": {"kind": "CreateTokens", "args": {}}}}]),
            "tokens",
        )
        # Priority: ramp beats removal beats draw beats tokens
        self.assertEqual(
            role_of(
                "Creature",
                [
                    {"args": {"operation": {"kind": "CreateTokens", "args": {}}}},
                    {"args": {"operation": {"kind": "Draw", "args": {}}}},
                    {"args": {"operation": {"kind": "Destroy", "args": {}}}},
                ],
            ),
            "removal",
        )
        # Multi-face IR aggregation
        self.assertEqual(
            subs.classify_role("Creature", [[], [{"args": {"operation": {"kind": "Draw", "args": {}}}}]]),
            "draw",
        )
        # Other
        self.assertEqual(role_of("Creature", []), "other")

    def test_chance_and_gap_detection(self):
        cards = subs.load_release(FIXTURES, {fid(i) for i in range(64)})
        # Chance: IR kind Search (34), keyword Cascade (44), random: true (45), "Random" str (46)
        self.assertTrue(cards[fid(34)].chance)
        self.assertEqual(cards[fid(34)].role, "ramp")
        self.assertTrue(cards[fid(44)].chance)
        self.assertTrue(cards[fid(45)].chance)
        self.assertTrue(cards[fid(46)].chance)
        self.assertFalse(cards[fid(32)].chance)
        # Gap: hybrid mana cost (47), Morph keyword (48), face 2 Phyrexian mana cost (60)
        self.assertTrue(cards[fid(47)].gap)
        self.assertTrue(cards[fid(48)].gap)
        self.assertTrue(cards[fid(60)].gap)
        self.assertFalse(cards[fid(32)].gap)
        # Created Move is not ramp
        self.assertEqual(cards[fid(61)].role, "other")

        # --allow-chance and --allow-gaps keep cards 44 and 48 in mono list
        out_strict = self.work / "strict"
        rc, _, err = self._run(
            [
                "--lists", str(FIXTURES),
                "--stems", "mono",
                "--out", str(out_strict),
                "--release", str(FIXTURES),
                "--compiled", str(FIXTURES / "compiled.ids"),
            ]
        )
        self.assertEqual(rc, 0, err)
        swaps_strict = {s["from"]: s for s in parse_swaps_tsv(out_strict / "mono-sub.swaps.tsv")}
        self.assertIn(fid(44), swaps_strict)
        self.assertEqual(swaps_strict[fid(44)]["why"], "chance")
        self.assertIn(fid(48), swaps_strict)
        self.assertEqual(swaps_strict[fid(48)]["why"], "gap")

        out_relaxed = self.work / "relaxed"
        rc, stdout_relaxed, err = self._run(
            [
                "--lists", str(FIXTURES),
                "--stems", "mono",
                "--out", str(out_relaxed),
                "--release", str(FIXTURES),
                "--compiled", str(FIXTURES / "compiled.ids"),
                "--allow-chance",
                "--allow-gaps",
            ]
        )
        self.assertEqual(rc, 0, err)
        swaps_relaxed = {s["from"]: s for s in parse_swaps_tsv(out_relaxed / "mono-sub.swaps.tsv")}
        self.assertNotIn(fid(44), swaps_relaxed)
        self.assertNotIn(fid(48), swaps_relaxed)
        self.assertIn("chance=off", stdout_relaxed)
        self.assertIn("gap=off", stdout_relaxed)

    def test_mono_and_pair_full_rules(self):
        out_dir = self.work / "out"
        rc, stdout, err = self._run(
            [
                "--lists", str(FIXTURES),
                "--stems", "mono,pair",
                "--out", str(out_dir),
                "--release", str(FIXTURES),
                "--compiled", str(FIXTURES / "compiled.ids"),
            ]
        )
        self.assertEqual(rc, 0, err)
        self.assertIn("provenance:", stdout)
        self.assertIn("chance=on", stdout)
        self.assertIn("gap=on", stdout)
        self.assertIn("mono-sub:", stdout)
        self.assertIn("pair-sub:", stdout)

        # Mono checks:
        mono_ids = parse_ids_tsv(out_dir / "mono-sub.ids.tsv")
        self.assertEqual(sum(c for c, _, _ in mono_ids), 100)
        # Commander: Elf is theme subtype -> 12 beats 11 with rung commander-theme
        self.assertEqual(mono_ids[0], (1, fid(12), "commander"))
        mono_swaps = {s["from"]: s for s in parse_swaps_tsv(out_dir / "mono-sub.swaps.tsv")}
        self.assertEqual(mono_swaps[fid(10)]["to"], fid(12))
        self.assertEqual(mono_swaps[fid(10)]["rung"], "commander-theme")
        # Lands: 20 -> 05 (land-basic), 21 -> 05 (land-basic, idshift)
        self.assertEqual(mono_swaps[fid(20)]["to"], fid(5))
        self.assertEqual(mono_swaps[fid(20)]["rung"], "land-basic")
        self.assertEqual(mono_swaps[fid(21)]["to"], fid(5))
        self.assertEqual(mono_swaps[fid(21)]["rung"], "land-basic")
        self.assertIn("idshift", mono_swaps[fid(21)]["flags"])
        # Two blocked ramp creatures wanting the same card get two different cards
        self.assertEqual(mono_swaps[fid(30)]["to"], fid(32))
        self.assertEqual(mono_swaps[fid(31)]["to"], fid(33))
        self.assertEqual(mono_swaps[fid(30)]["rung"], "role")
        self.assertEqual(mono_swaps[fid(31)]["rung"], "role")
        # Draw sorcery matched by role
        self.assertEqual(mono_swaps[fid(38)]["to"], fid(39))
        self.assertEqual(mono_swaps[fid(38)]["rung"], "role")
        # Planeswalker has no candidate -> fallback-basic (05)
        self.assertEqual(mono_swaps[fid(43)]["to"], fid(5))
        self.assertEqual(mono_swaps[fid(43)]["rung"], "fallback-basic")

        # Pair checks:
        pair_ids = parse_ids_tsv(out_dir / "pair-sub.ids.tsv")
        self.assertEqual(sum(c for c, _, _ in pair_ids), 100)
        # Commander: no W/G candidate has theme Druid -> 15 shares 2 subtypes vs 14's 1 -> rung commander, mv>1
        self.assertEqual(pair_ids[0], (1, fid(15), "commander"))
        pair_swaps = {s["from"]: s for s in parse_swaps_tsv(out_dir / "pair-sub.swaps.tsv")}
        self.assertEqual(pair_swaps[fid(13)]["to"], fid(15))
        self.assertEqual(pair_swaps[fid(13)]["rung"], "commander")
        self.assertIn("mv>1", pair_swaps[fid(13)]["flags"])
        # Land: W has more mana symbols than G -> 01 Meadow (skipping Snow basic 00!)
        self.assertEqual(pair_swaps[fid(20)]["to"], fid(1))
        self.assertEqual(pair_swaps[fid(20)]["rung"], "land-basic")
        # Removal & tokens matched by role
        self.assertEqual(pair_swaps[fid(35)]["to"], fid(36))
        self.assertEqual(pair_swaps[fid(40)]["to"], fid(41))

    def test_colorless_basic_and_multicolour_tie_order(self):
        lists_dir = self.work / "lists"
        lists_dir.mkdir()
        # Colorless commander (62) with a blocked land (20) -> basic land 06 (empty identity)
        (lists_dir / "c0.ids.tsv").write_text(
            f"1\t{fid(62)}\tcommander\n1\t{fid(20)}\tdeck\n98\t{fid(6)}\tdeck\n",
            encoding="utf-8",
        )
        # W/G commander (15) with equal W and G symbols (1W, 1G from cmdr {4}{W}{G} + 1W, 1G from split 50)
        # Tie breaks in W, U, B, R, G order -> W (01)
        (lists_dir / "tie.ids.tsv").write_text(
            f"1\t{fid(15)}\tcommander\n1\t{fid(20)}\tdeck\n1\t{fid(50)}\tdeck\n97\t{fid(5)}\tdeck\n",
            encoding="utf-8",
        )
        out_dir = self.work / "out"
        rc, _, err = self._run(
            [
                "--lists", str(lists_dir),
                "--stems", "c0,tie",
                "--out", str(out_dir),
                "--release", str(FIXTURES),
                "--compiled", str(FIXTURES / "compiled.ids"),
            ]
        )
        self.assertEqual(rc, 0, err)
        c0_swaps = parse_swaps_tsv(out_dir / "c0-sub.swaps.tsv")
        self.assertEqual(c0_swaps[0]["to"], fid(6))
        tie_swaps = parse_swaps_tsv(out_dir / "tie-sub.swaps.tsv")
        self.assertEqual(tie_swaps[0]["to"], fid(1))

    def test_multi_copy_blocked_line(self):
        lists_dir = self.work / "lists"
        lists_dir.mkdir()
        # 2 copies of blocked ramp creature 30 -> splits into 2 distinct lines (32 and 33)
        (lists_dir / "dup.ids.tsv").write_text(
            f"1\t{fid(12)}\tcommander\n2\t{fid(30)}\tdeck\n97\t{fid(5)}\tdeck\n",
            encoding="utf-8",
        )
        out_dir = self.work / "out"
        rc, _, err = self._run(
            [
                "--lists", str(lists_dir),
                "--stems", "dup",
                "--out", str(out_dir),
                "--release", str(FIXTURES),
                "--compiled", str(FIXTURES / "compiled.ids"),
            ]
        )
        self.assertEqual(rc, 0, err)
        ids = parse_ids_tsv(out_dir / "dup-sub.ids.tsv")
        self.assertEqual(ids, [(1, fid(12), "commander"), (1, fid(32), "deck"), (1, fid(33), "deck"), (97, fid(5), "deck")])
        swaps = parse_swaps_tsv(out_dir / "dup-sub.swaps.tsv")
        self.assertEqual(len(swaps), 2)
        self.assertEqual([s["to"] for s in swaps], [fid(32), fid(33)])
        self.assertEqual([s["slot"] for s in swaps], ["2", "3"])

    def test_allow_intersects(self):
        lists_dir = self.work / "lists"
        lists_dir.mkdir()
        # W/G commander (15) with blocked W removal (35) and W druid (53)
        (lists_dir / "al.ids.tsv").write_text(
            f"1\t{fid(15)}\tcommander\n1\t{fid(35)}\tdeck\n1\t{fid(53)}\tdeck\n97\t{fid(1)}\tdeck\n",
            encoding="utf-8",
        )
        # eng1 allows 15, 36, 37, 53, 54; eng2 allows 15, 37, 54 (so 36 and 53 fail eng2!)
        eng1 = self.work / "eng1.ids"
        eng2 = self.work / "eng2.ids"
        eng1.write_text("\n".join([fid(15), fid(36), fid(37), fid(53), fid(54)]) + "\n", encoding="utf-8")
        eng2.write_text("\n".join([fid(15), fid(37), fid(54)]) + "\n", encoding="utf-8")
        out_dir = self.work / "out"
        rc, stdout, err = self._run(
            [
                "--lists", str(lists_dir),
                "--stems", "al",
                "--out", str(out_dir),
                "--release", str(FIXTURES),
                "--compiled", str(FIXTURES / "compiled.ids"),
                "--allow", f"eng1={eng1}",
                "--allow", f"eng2={eng2}",
            ]
        )
        self.assertEqual(rc, 0, err)
        self.assertIn("allow=eng1:5,eng2:3", stdout)
        swaps = {s["from"]: s for s in parse_swaps_tsv(out_dir / "al-sub.swaps.tsv")}
        # 35 gets 37 (since 36 is not in eng2); why includes compiled+allow:eng1+allow:eng2
        self.assertEqual(swaps[fid(35)]["to"], fid(37))
        self.assertEqual(swaps[fid(35)]["why"], "compiled+allow:eng1+allow:eng2")
        # 53 is in compiled and eng1, but not eng2 -> replaced by 54 with why=allow:eng2
        self.assertEqual(swaps[fid(53)]["to"], fid(54))
        self.assertEqual(swaps[fid(53)]["why"], "allow:eng2")

    def test_determinism_and_shuffled_input_order(self):
        out1 = self.work / "run1"
        out2 = self.work / "run2"
        args_base = [
            "--lists", str(FIXTURES),
            "--stems", "mono",
            "--release", str(FIXTURES),
            "--compiled", str(FIXTURES / "compiled.ids"),
        ]
        rc1, s1, e1 = self._run(args_base + ["--out", str(out1)])
        rc2, s2, e2 = self._run(args_base + ["--out", str(out2)])
        self.assertEqual(rc1, 0, e1)
        self.assertEqual(rc2, 0, e2)
        self.assertEqual(s1, s2)
        self.assertEqual((out1 / "mono-sub.ids.tsv").read_bytes(), (out2 / "mono-sub.ids.tsv").read_bytes())
        self.assertEqual((out1 / "mono-sub.swaps.tsv").read_bytes(), (out2 / "mono-sub.swaps.tsv").read_bytes())

        # Shuffled input line order (commander at end, 31 before 30) gives same substitutes & stdout
        shuf_dir = self.work / "shuf_lists"
        shuf_dir.mkdir()
        orig_lines = (FIXTURES / "mono.ids.tsv").read_text(encoding="utf-8").splitlines()
        rev_lines = list(reversed(orig_lines))
        (shuf_dir / "mono.ids.tsv").write_text("\n".join(rev_lines) + "\n", encoding="utf-8")
        out3 = self.work / "run3"
        rc3, s3, e3 = self._run(
            [
                "--lists", str(shuf_dir),
                "--stems", "mono",
                "--out", str(out3),
                "--release", str(FIXTURES),
                "--compiled", str(FIXTURES / "compiled.ids"),
            ]
        )
        self.assertEqual(rc3, 0, e3)
        self.assertEqual(s1, s3)
        # Same multiset of cards in ids.tsv and same swap decisions (ignoring slot)
        self.assertEqual(sorted(parse_ids_tsv(out1 / "mono-sub.ids.tsv")), sorted(parse_ids_tsv(out3 / "mono-sub.ids.tsv")))
        sw1 = sorted((r["section"], r["from"], r["to"], r["why"], r["rung"], r["flags"]) for r in parse_swaps_tsv(out1 / "mono-sub.swaps.tsv"))
        sw3 = sorted((r["section"], r["from"], r["to"], r["why"], r["rung"], r["flags"]) for r in parse_swaps_tsv(out3 / "mono-sub.swaps.tsv"))
        self.assertEqual(sw1, sw3)

    def test_names_out_txt_and_json_roundtrip(self):
        out_dir = self.work / "out"
        names_dir = self.work / "names_out"
        fake_repo = self.work / "fake_repo"
        fake_repo.mkdir()
        rc, _, err = self._run(
            [
                "--lists", str(FIXTURES),
                "--stems", "pair",
                "--out", str(out_dir),
                "--names-out", str(names_dir),
                "--release", str(FIXTURES),
                "--compiled", str(FIXTURES / "compiled.ids"),
            ],
            repo_root=fake_repo,
        )
        self.assertEqual(rc, 0, err)

        ids = parse_ids_tsv(out_dir / "pair-sub.ids.tsv")
        txt = (names_dir / "pair-sub.txt").read_text(encoding="utf-8")
        parsed_txt = parse_txt_names_rs(txt)
        doc = json.loads((names_dir / "pair-sub.json").read_text(encoding="utf-8"))

        cards = subs.load_release(FIXTURES, {oid for _, oid, _ in ids})
        expected_pairs = [(cnt, subs.display_name(cards[oid]), sec) for cnt, oid, sec in ids]
        self.assertEqual(parsed_txt, expected_pairs)
        self.assertEqual(doc["name"], "pair-sub")
        self.assertEqual(doc["format"], "commander")
        self.assertEqual(doc["commander"], expected_pairs[0][1])
        self.assertEqual(
            [(c["count"], c["name"]) for c in doc["cards"]],
            [(cnt, name) for cnt, name, _ in expected_pairs],
        )
        self.assertEqual(sum(c["count"] for c in doc["cards"]), 100)
        # Split card keeps " // "; transform DFC uses front face before " // "
        names_list = [name for _, name, _ in expected_pairs]
        self.assertIn("Fx Split Alpha // Fx Split Beta", names_list)
        self.assertIn("Fx Dfc Front", names_list)
        self.assertNotIn("Fx Dfc Front // Fx Dfc Back", names_list)

    def test_names_out_refused_in_repo_and_tmp(self):
        out_dir = self.work / "out"
        in_repo = self.work / "names_inside_repo"
        for bad in (str(in_repo), "/tmp/subs-bad-names"):
            p = subprocess.run(
                [
                    sys.executable, "-I", str(HERE / "subs.py"),
                    "--lists", str(FIXTURES),
                    "--stems", "mono",
                    "--out", str(out_dir),
                    "--names-out", bad,
                    "--release", str(FIXTURES),
                    "--compiled", str(FIXTURES / "compiled.ids"),
                ],
                capture_output=True,
                text=True,
            )
            self.assertEqual(p.returncode, 2, f"expected exit 2 for --names-out {bad}, got {p.returncode}: {p.stderr}")
            self.assertFalse(in_repo.exists())

    def test_gzip_release_supported(self):
        gz_rel = self.work / "gz_rel"
        gz_rel.mkdir()
        for name in ("oracle-source.jsonl", "faces.jsonl"):
            with gzip.open(gz_rel / f"{name}.gz", "wt", encoding="utf-8") as fh:
                fh.write((FIXTURES / name).read_text(encoding="utf-8"))
        out_plain = self.work / "plain"
        out_gz = self.work / "gz"
        rc1, _, e1 = self._run(
            ["--lists", str(FIXTURES), "--stems", "mono", "--out", str(out_plain), "--release", str(FIXTURES), "--compiled", str(FIXTURES / "compiled.ids")]
        )
        rc2, _, e2 = self._run(
            ["--lists", str(FIXTURES), "--stems", "mono", "--out", str(out_gz), "--release", str(gz_rel), "--compiled", str(FIXTURES / "compiled.ids")]
        )
        self.assertEqual(rc1, 0, e1)
        self.assertEqual(rc2, 0, e2)
        self.assertEqual((out_plain / "mono-sub.ids.tsv").read_bytes(), (out_gz / "mono-sub.ids.tsv").read_bytes())

    def test_no_commander_candidate_exits_1(self):
        lists_dir = self.work / "lists"
        lists_dir.mkdir()
        # Blocked mono-G commander (10) with compiled.ids containing NO G legendary creature
        comp = self.work / "comp.ids"
        comp.write_text(f"{fid(5)}\n", encoding="utf-8")
        (lists_dir / "nocmd.ids.tsv").write_text(
            f"1\t{fid(10)}\tcommander\n99\t{fid(5)}\tdeck\n",
            encoding="utf-8",
        )
        out_dir = self.work / "out"
        rc, _, err = self._run(
            ["--lists", str(lists_dir), "--stems", "nocmd", "--out", str(out_dir), "--release", str(FIXTURES), "--compiled", str(comp)]
        )
        self.assertEqual(rc, 1)
        self.assertIn("nocmd", err)

    def test_type_rung_when_role_differs_and_missing_input_exits_2(self):
        lists_dir = self.work / "lists"
        lists_dir.mkdir()
        # Blocked tokens enchantment (40), allow list has only other enchantment (42) and cmdr (15)
        (lists_dir / "ty.ids.tsv").write_text(
            f"1\t{fid(15)}\tcommander\n1\t{fid(40)}\tdeck\n98\t{fid(1)}\tdeck\n",
            encoding="utf-8",
        )
        allow = self.work / "only_other_ench.ids"
        allow.write_text(f"{fid(15)}\n{fid(42)}\n", encoding="utf-8")
        out_dir = self.work / "out"
        rc, stdout, err = self._run(
            [
                "--lists", str(lists_dir),
                "--stems", "ty",
                "--out", str(out_dir),
                "--release", str(FIXTURES),
                "--compiled", str(FIXTURES / "compiled.ids"),
                "--allow", f"lim={allow}",
            ]
        )
        self.assertEqual(rc, 0, err)
        swaps = parse_swaps_tsv(out_dir / "ty-sub.swaps.tsv")
        self.assertEqual(len(swaps), 1)
        self.assertEqual(swaps[0]["to"], fid(42))
        self.assertEqual(swaps[0]["rung"], "type")
        self.assertEqual(swaps[0]["role_from"], "tokens")
        self.assertEqual(swaps[0]["role_to"], "other")
        self.assertIn("idshift", swaps[0]["flags"])
        self.assertIn("rungs type=1", stdout)

        # Missing input stem exits 2
        rc_miss, _, _ = self._run(
            [
                "--lists", str(lists_dir),
                "--stems", "does-not-exist",
                "--out", str(out_dir),
                "--release", str(FIXTURES),
                "--compiled", str(FIXTURES / "compiled.ids"),
            ]
        )
        self.assertEqual(rc_miss, 2)

    def test_check_list_invariants(self):
        all_ids = {fid(i) for i in range(64)}
        cards = subs.load_release(FIXTURES, all_ids)
        compiled = subs.read_id_set(FIXTURES / "compiled.ids")
        pool = subs.build_pool(cards, compiled, [], allow_chance=False, allow_gaps=False)

        # Valid 100-card list passes
        good = [(1, fid(12), "commander"), (1, fid(16), "deck"), (98, fid(5), "deck")]
        subs.check_list("good", good, cards, pool)

        # 99 cards rejected
        with self.assertRaises(subs.ListError):
            subs.check_list("short", [(1, fid(12), "commander"), (98, fid(5), "deck")], cards, pool)

        # Second copy of a non-basic rejected (count=2 and two lines of count=1)
        with self.assertRaises(subs.ListError):
            subs.check_list("dup1", [(1, fid(12), "commander"), (2, fid(16), "deck"), (97, fid(5), "deck")], cards, pool)
        with self.assertRaises(subs.ListError):
            subs.check_list(
                "dup2",
                [(1, fid(12), "commander"), (1, fid(16), "deck"), (1, fid(16), "deck"), (97, fid(5), "deck")],
                cards,
                pool,
            )
        # Commander duplicated in deck rejected
        with self.assertRaises(subs.ListError):
            subs.check_list("dup_cmd", [(1, fid(12), "commander"), (1, fid(12), "deck"), (98, fid(5), "deck")], cards, pool)

        # Off-identity card rejected (Red creature 58 in mono-G)
        with self.assertRaises(subs.ListError):
            subs.check_list("off_id", [(1, fid(12), "commander"), (1, fid(58), "deck"), (98, fid(5), "deck")], cards, pool)

        # Non-legendary commander rejected
        with self.assertRaises(subs.ListError):
            subs.check_list("non_leg", [(1, fid(16), "commander"), (99, fid(5), "deck")], cards, pool)

        # Card outside pool and not basic rejected (30 is not compiled)
        with self.assertRaises(subs.ListError):
            subs.check_list("out_pool", [(1, fid(12), "commander"), (1, fid(30), "deck"), (98, fid(5), "deck")], cards, pool)

    def test_carddb_matches_allow_and_reports_pins(self):
        lists_dir = self.work / "lists"
        lists_dir.mkdir()
        # W/G commander (15) with blocked W removal (35), W druid (53), and unrowed card (55)
        (lists_dir / "cdb.ids.tsv").write_text(
            f"1\t{fid(15)}\tcommander\n"
            f"1\t{fid(35)}\tdeck\n"
            f"1\t{fid(53)}\tdeck\n"
            f"1\t{fid(55)}\tdeck\n"
            f"96\t{fid(1)}\tdeck\n",
            encoding="utf-8",
        )
        gorge_supported = [fid(15), fid(36), fid(37), fid(53), fid(54), fid(55)]
        dirac_supported = [fid(15), fid(37), fid(54)]
        support_rows = [
            # gorge has two pins and two measured dates to test sorted comma-join + latest
            (fid(15), "gorge", "supported", "pin-b", None, "2026-11-27", "w"),
            (fid(36), "gorge", "supported", "pin-a", None, "2026-11-28", "w"),
            (fid(37), "gorge", "supported", "pin-a", None, "2026-11-28", "w"),
            (fid(53), "gorge", "supported", "pin-b", None, "2026-11-27", "w"),
            (fid(54), "gorge", "supported", "pin-a", None, "2026-11-28", "w"),
            (fid(55), "gorge", "supported", "pin-a", None, "2026-11-28", "w"),
            # non-supported rows must NOT enter the allow list
            (fid(35), "gorge", "missing", "pin-z", "absent", "2026-11-29", "w"),
            # dirac rows (53 is refused, 55 has no row -> neither supported)
            (fid(15), "dirac", "supported", "dpin-1", None, "2026-11-26", "w"),
            (fid(37), "dirac", "supported", "dpin-1", None, "2026-11-28", "w"),
            (fid(54), "dirac", "supported", "dpin-1", None, "2026-11-27", "w"),
            (fid(36), "dirac", "not_lowered", "dpin-1", "gap", "2026-11-28", "w"),
            (fid(53), "dirac", "refused", "dpin-1", "unsupported", "2026-11-28", "w"),
        ]
        db_path = make_carddb(
            self.work / "carddb.sqlite",
            support_rows=support_rows,
            meta_rows=[("gorge_pin", "gpin-999"), ("schema_version", "1")],
        )

        gorge_allow = self.work / "gorge.ids"
        dirac_allow = self.work / "dirac.ids"
        gorge_allow.write_text("\n".join(gorge_supported) + "\n", encoding="utf-8")
        dirac_allow.write_text("\n".join(dirac_supported) + "\n", encoding="utf-8")

        out_db = self.work / "out_db"
        out_allow = self.work / "out_allow"
        rc_db, stdout_db, err_db = self._run(
            [
                "--lists", str(lists_dir),
                "--stems", "cdb",
                "--out", str(out_db),
                "--release", str(FIXTURES),
                "--compiled", str(FIXTURES / "compiled.ids"),
                "--carddb", str(db_path),
                "--engines", "gorge,dirac",
            ]
        )
        rc_al, _, err_al = self._run(
            [
                "--lists", str(lists_dir),
                "--stems", "cdb",
                "--out", str(out_allow),
                "--release", str(FIXTURES),
                "--compiled", str(FIXTURES / "compiled.ids"),
                "--allow", f"gorge={gorge_allow}",
                "--allow", f"dirac={dirac_allow}",
            ]
        )
        self.assertEqual(rc_db, 0, err_db)
        self.assertEqual(rc_al, 0, err_al)
        self.assertEqual(
            (out_db / "cdb-sub.ids.tsv").read_bytes(),
            (out_allow / "cdb-sub.ids.tsv").read_bytes(),
        )
        self.assertEqual(
            (out_db / "cdb-sub.swaps.tsv").read_bytes(),
            (out_allow / "cdb-sub.swaps.tsv").read_bytes(),
        )
        self.assertIn("carddb gorge: supported=6 pin=pin-a,pin-b measured=2026-11-28", stdout_db)
        self.assertIn("carddb dirac: supported=3 pin=dpin-1 measured=2026-11-28", stdout_db)
        self.assertIn("carddb: gorge_pin=gpin-999", stdout_db)
        prov_line = next(ln for ln in stdout_db.splitlines() if ln.startswith("provenance:"))
        self.assertIn("pin-a", prov_line)
        self.assertIn("pin-b", prov_line)
        self.assertIn("dpin-1", prov_line)
        self.assertIn("gpin-999", prov_line)

    def test_carddb_errors_exit_2(self):
        base = [
            "--lists", str(FIXTURES),
            "--stems", "mono",
            "--out", str(self.work / "out"),
            "--release", str(FIXTURES),
            "--compiled", str(FIXTURES / "compiled.ids"),
        ]
        # Missing support table -> exit 2
        no_support = make_carddb(
            self.work / "no_support.sqlite",
            support_rows=[],
            meta_rows=[("gorge_pin", "gp0")],
            create_support=False,
        )
        rc, _, err = self._run(base + ["--carddb", str(no_support), "--engines", "gorge"])
        self.assertEqual(rc, 2)
        self.assertIn("missing support table", err.lower())

        # Engine with zero supported rows (only non-supported row or absent) -> exit 2
        zero_eng = make_carddb(
            self.work / "zero_eng.sqlite",
            support_rows=[
                (fid(12), "gorge", "supported", "p1", None, "2026-11-28", "w"),
                (fid(12), "dirac", "refused", "p2", "nope", "2026-11-28", "w"),
            ],
            meta_rows=[("gorge_pin", "gp1")],
        )
        for eng in ("dirac", "unknown_eng"):
            rc2, _, err2 = self._run(base + ["--carddb", str(zero_eng), "--engines", f"gorge,{eng}"])
            self.assertEqual(rc2, 2)
            self.assertIn(eng, err2)
            self.assertIn("zero supported", err2.lower())

        # --carddb without --engines and --engines without --carddb -> exit 2
        rc3, _, err3 = self._run(base + ["--carddb", str(zero_eng)])
        self.assertEqual(rc3, 2)
        self.assertNotIn("unrecognized arguments", err3)
        rc4, _, err4 = self._run(base + ["--engines", "gorge"])
        self.assertEqual(rc4, 2)
        self.assertNotIn("unrecognized arguments", err4)

    def test_exclude_name_folded_id_face_and_lowest_tie(self):
        rel = self.work / "rel"
        rel.mkdir()
        extra_cards = [
            {
                "oracle_id": fid(70),
                "name": "Fx \u00c9lf\u2019s \u201cCa\u00f1\u00f3n\u201d Guard",
                "layout": "normal",
                "type_line": "Creature \u2014 Elf",
                "cmc": 2.0,
                "color_identity": ["G"],
                "legalities": {"commander": "legal"},
                "keywords": [],
                "mana_cost": "{1}{G}",
            },
            # Two cards sharing a folded name: lowest oracle_id (71) must win over (72)
            {
                "oracle_id": fid(71),
                "name": "Fx Twin  Scout",
                "layout": "normal",
                "type_line": "Creature \u2014 Elf",
                "cmc": 2.0,
                "color_identity": ["G"],
                "legalities": {"commander": "legal"},
                "keywords": [],
                "mana_cost": "{1}{G}",
            },
            {
                "oracle_id": fid(72),
                "name": "fx twin scout",
                "layout": "normal",
                "type_line": "Creature \u2014 Elf",
                "cmc": 2.0,
                "color_identity": ["G"],
                "legalities": {"commander": "legal"},
                "keywords": [],
                "mana_cost": "{1}{G}",
            },
        ]
        base_source = (FIXTURES / "oracle-source.jsonl").read_text(encoding="utf-8")
        (rel / "oracle-source.jsonl").write_text(
            base_source + "".join(json.dumps(c) + "\n" for c in extra_cards),
            encoding="utf-8",
        )
        shutil.copy2(FIXTURES / "faces.jsonl", rel / "faces.jsonl")

        compiled = self.work / "compiled.ids"
        compiled.write_text(
            (FIXTURES / "compiled.ids").read_text(encoding="utf-8")
            + f"{fid(70)}\n{fid(71)}\n{fid(72)}\n",
            encoding="utf-8",
        )

        # Two lists: both hold the cards excluded below, even though refusals name '*' or 'other-deck'
        lists_dir = self.work / "lists"
        lists_dir.mkdir()
        deck_body = (
            f"1\t{fid(12)}\tcommander\n"
            f"1\t{fid(16)}\tdeck\n"   # exact name: Fx Pool NonLegend Elf
            f"1\t{fid(70)}\tdeck\n"   # folded name
            f"1\t{fid(51)}\tdeck\n"   # oracle id
            f"1\t{fid(49)}\tdeck\n"   # face name: Fx Dfc Back
            f"1\t{fid(71)}\tdeck\n"   # duplicate folded name (lowest id 71)
            f"1\t{fid(72)}\tdeck\n"   # duplicate folded name (higher id 72 - should stay!)
            f"93\t{fid(5)}\tdeck\n"
        )
        (lists_dir / "ex1.ids.tsv").write_text(deck_body, encoding="utf-8")
        (lists_dir / "ex2.ids.tsv").write_text(deck_body, encoding="utf-8")

        ref_a = self.work / "dirac.tsv"
        ref_a.write_text(
            "*\tFx Pool NonLegend Elf\tdirac\trefused\n"
            'other-deck\tfx  elf\'s  "canon" guard\tdirac\trefused\n'
            f"ex1\t{fid(51)}\tdirac\tbad_id\n",
            encoding="utf-8",
        )
        ref_b = self.work / "third.tsv"
        ref_b.write_text(
            "*\tFx Dfc Back\tthird_party\tdfc_unsupported\n"
            "*\tFX TWIN SCOUT\tthird_party\tdup_test\n",
            encoding="utf-8",
        )
        ref_empty = self.work / "empty.tsv"
        ref_empty.write_text("", encoding="utf-8")

        out_dir = self.work / "out"
        rc, stdout, err = self._run(
            [
                "--lists", str(lists_dir),
                "--stems", "ex1,ex2",
                "--out", str(out_dir),
                "--release", str(rel),
                "--compiled", str(compiled),
                "--exclude", str(ref_a),
                "--exclude", str(ref_b),
                "--exclude", str(ref_empty),
            ]
        )
        self.assertEqual(rc, 0, err)

        # Provenance names every --exclude file with its line count
        prov_line = next(ln for ln in stdout.splitlines() if ln.startswith("provenance:"))
        self.assertIn("dirac.tsv:3", prov_line)
        self.assertIn("third.tsv:2", prov_line)
        self.assertIn("empty.tsv:0", prov_line)

        # Both lists (including ex2) have all 5 excluded cards replaced, while fid(72) stays
        for stem in ("ex1", "ex2"):
            ids_set = {oid for _, oid, _ in parse_ids_tsv(out_dir / f"{stem}-sub.ids.tsv")}
            for excluded_id in (fid(16), fid(70), fid(51), fid(49), fid(71)):
                self.assertNotIn(excluded_id, ids_set, f"{stem} still contains {excluded_id}")
            self.assertIn(fid(72), ids_set)

            swaps = {s["from"]: s for s in parse_swaps_tsv(out_dir / f"{stem}-sub.swaps.tsv")}
            self.assertEqual(swaps[fid(16)]["why"], "excluded:dirac")
            self.assertEqual(swaps[fid(70)]["why"], "excluded:dirac")
            self.assertEqual(swaps[fid(51)]["why"], "excluded:dirac")
            self.assertEqual(swaps[fid(49)]["why"], "excluded:third_party")
            self.assertEqual(swaps[fid(71)]["why"], "excluded:third_party")

    def test_exclude_unresolved_name_exits_2(self):
        ref = self.work / "bad.tsv"
        ref.write_text(
            "*\tFx No Such Card One\tdirac\trefused\n"
            "*\tFx No Such Card Two\tdirac\trefused\n",
            encoding="utf-8",
        )
        rc, stdout, err = self._run(
            [
                "--lists", str(FIXTURES),
                "--stems", "mono",
                "--out", str(self.work / "out"),
                "--release", str(FIXTURES),
                "--compiled", str(FIXTURES / "compiled.ids"),
                "--exclude", str(ref),
            ]
        )
        self.assertEqual(rc, 2)
        self.assertEqual(stdout, "")
        self.assertIn("2", err)
        self.assertIn("Fx No Such Card One", err)
        self.assertIn("Fx No Such Card Two", err)

    def test_exclude_chosen_sub_prev_round_and_determinism(self):
        lists_dir = self.work / "lists"
        lists_dir.mkdir()
        # Commander 12 (G), blocked ramp creature 30 (picks 32 first, then 33),
        # plus kept pool creature 51 (later excluded directly).
        (lists_dir / "rd.ids.tsv").write_text(
            f"1\t{fid(12)}\tcommander\n"
            f"1\t{fid(30)}\tdeck\n"
            f"1\t{fid(51)}\tdeck\n"
            f"97\t{fid(5)}\tdeck\n",
            encoding="utf-8",
        )
        db_path = make_carddb(
            self.work / "carddb.sqlite",
            support_rows=[
                (fid(i), "gorge", "supported", "gp-1", None, "2026-11-28", "w")
                for i in (5, 12, 16, 32, 33, 51, 56, 57)
            ],
            meta_rows=[("gorge_pin", "gm-1")],
        )

        # Round 1: --prev points to nonexistent dir -> changed=new
        out_r1 = self.work / "r1"
        rc1, stdout1, err1 = self._run(
            [
                "--lists", str(lists_dir),
                "--stems", "rd",
                "--out", str(out_r1),
                "--prev", str(self.work / "no_prev"),
                "--release", str(FIXTURES),
                "--compiled", str(FIXTURES / "compiled.ids"),
                "--carddb", str(db_path),
                "--engines", "gorge",
            ]
        )
        self.assertEqual(rc1, 0, err1)
        self.assertIn("rd-sub: changed=new (round)", stdout1)
        swaps_r1 = {s["from"]: s for s in parse_swaps_tsv(out_r1 / "rd-sub.swaps.tsv")}
        self.assertEqual(swaps_r1[fid(30)]["to"], fid(32))
        self.assertNotIn(fid(51), swaps_r1)

        # Round 2: exclude previously chosen substitute 32 (dirac) AND original list card 51 (third_party)
        ref_r2 = self.work / "ref_r2.tsv"
        ref_r2.write_text(
            f"rd\t{fid(32)}\tdirac\trefused_sub\n"
            "rd\tFx Pool Other Elf 1\tthird_party\trefused_orig\n",
            encoding="utf-8",
        )
        out_r2a = self.work / "r2a"
        out_r2b = self.work / "r2b"
        r2_args = [
            "--lists", str(lists_dir),
            "--stems", "rd",
            "--prev", str(out_r1),
            "--release", str(FIXTURES),
            "--compiled", str(FIXTURES / "compiled.ids"),
            "--carddb", str(db_path),
            "--engines", "gorge",
            "--exclude", str(ref_r2),
        ]
        rc2a, stdout2a, err2a = self._run(r2_args + ["--out", str(out_r2a)])
        rc2b, stdout2b, err2b = self._run(r2_args + ["--out", str(out_r2b)])
        self.assertEqual(rc2a, 0, err2a)
        self.assertEqual(rc2b, 0, err2b)

        # Byte-equal determinism with same inputs
        self.assertEqual(stdout2a, stdout2b)
        self.assertEqual(
            (out_r2a / "rd-sub.ids.tsv").read_bytes(),
            (out_r2b / "rd-sub.ids.tsv").read_bytes(),
        )
        self.assertEqual(
            (out_r2a / "rd-sub.swaps.tsv").read_bytes(),
            (out_r2b / "rd-sub.swaps.tsv").read_bytes(),
        )

        # Slot 30 picked next candidate 33 (32 never chosen); slot 51 replaced with why=excluded:third_party
        swaps_r2 = {s["from"]: s for s in parse_swaps_tsv(out_r2a / "rd-sub.swaps.tsv")}
        self.assertEqual(swaps_r2[fid(30)]["to"], fid(33))
        self.assertIn(fid(51), swaps_r2)
        self.assertEqual(swaps_r2[fid(51)]["why"], "excluded:third_party")
        ids_r2 = {oid for _, oid, _ in parse_ids_tsv(out_r2a / "rd-sub.ids.tsv")}
        self.assertNotIn(fid(32), ids_r2)
        self.assertNotIn(fid(51), ids_r2)
        self.assertIn("rd-sub: changed=2 (round)", stdout2a)

        # Round 3: identical inputs against r2 -> changed=0
        out_r3 = self.work / "r3"
        rc3, stdout3, err3 = self._run(
            [
                "--lists", str(lists_dir),
                "--stems", "rd",
                "--out", str(out_r3),
                "--prev", str(out_r2a),
                "--release", str(FIXTURES),
                "--compiled", str(FIXTURES / "compiled.ids"),
                "--carddb", str(db_path),
                "--engines", "gorge",
                "--exclude", str(ref_r2),
            ]
        )
        self.assertEqual(rc3, 0, err3)
        self.assertIn("rd-sub: changed=0 (round)", stdout3)

    def test_prev_equal_to_out_counts_against_the_old_file(self):
        # #1240 item 5: updating one directory in place between refusal rounds.
        lists_dir = self.work / "lists"
        lists_dir.mkdir()
        (lists_dir / "rd.ids.tsv").write_text(
            f"1\t{fid(12)}\tcommander\n"
            f"1\t{fid(30)}\tdeck\n"
            f"1\t{fid(51)}\tdeck\n"
            f"97\t{fid(5)}\tdeck\n",
            encoding="utf-8",
        )
        db_path = make_carddb(
            self.work / "carddb.sqlite",
            support_rows=[
                (fid(i), "gorge", "supported", "gp-1", None, "2026-11-28", "w")
                for i in (5, 12, 16, 32, 33, 51, 56, 57)
            ],
            meta_rows=[("gorge_pin", "gm-1")],
        )
        ref = self.work / "ref.tsv"
        ref.write_text(
            f"rd\t{fid(32)}\tdirac\trefused_sub\n"
            "rd\tFx Pool Other Elf 1\tthird_party\trefused_orig\n",
            encoding="utf-8",
        )
        out = self.work / "out"
        args = [
            "--lists", str(lists_dir),
            "--stems", "rd",
            "--out", str(out),
            "--prev", str(out),
            "--release", str(FIXTURES),
            "--compiled", str(FIXTURES / "compiled.ids"),
            "--carddb", str(db_path),
            "--engines", "gorge",
        ]
        rc1, stdout1, err1 = self._run(args)
        self.assertEqual(rc1, 0, err1)
        rc2, stdout2, err2 = self._run(args + ["--exclude", str(ref)])
        self.assertEqual(rc2, 0, err2)
        self.assertIn("rd-sub: changed=2 (round)", stdout2)
        # The first run had no previous file in the directory.
        self.assertIn("rd-sub: changed=new (round)", stdout1)
        ids = {oid for _, oid, _ in parse_ids_tsv(out / "rd-sub.ids.tsv")}
        self.assertNotIn(fid(32), ids)
        self.assertNotIn(fid(51), ids)

    def test_a_melded_card_is_outside_the_pool(self):
        """CR 701.42a, 712.1: a card only a meld makes is in no deck, whatever else it is."""
        card = subs.Card(
            oracle_id="id", name="n", layout="meld", primary="Creature", types=frozenset(),
            supertypes=frozenset(), subtypes=frozenset(), legendary=False, basic=False, mv=0.0,
            identity=frozenset(), legal=True, mana_cost_text="", role="other", chance=False,
            gap=False, meld_result=True,
        )
        why = subs.reasons_outside_pool(card, {"id"}, [], True, True)
        self.assertEqual(why, ("meld_result",))


if __name__ == "__main__":
    unittest.main()
