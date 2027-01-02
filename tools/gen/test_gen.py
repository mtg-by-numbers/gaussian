#!/usr/bin/env python3
"""Tests for tools/gen: python3 -m unittest tools/gen/test_gen.py (or run this file).

The compile test wraps the generated Rust in a throwaway no_std crate under .spike/
and builds it with ~/.cargo/bin/rustc (or $RUSTC); the size and offset asserts in the
output make the build fail if any record's Rust layout differs from its TOML.
"""
import glob, os, re, shutil, subprocess, sys, tempfile, tomllib, unittest

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
import events, lanes, layouts, mutant_groups, sources  # noqa: E402

SPECS = os.path.join(ROOT, "docs/hld/layouts")
SPEC = os.path.join(ROOT, "docs/hld/spec")
RUSTC = os.environ.get("RUSTC") or os.path.expanduser("~/.cargo/bin/rustc")


def records():
    for p in sorted(glob.glob(os.path.join(SPECS, "*.toml"))):
        spec = layouts.load_toml(p)
        if "record" in spec:
            yield p, spec["record"]


class Layouts(unittest.TestCase):
    def test_every_record_size_matches_its_toml(self):
        files = layouts.generate(SPECS)
        text = "\n".join(files.values())
        n = 0
        for p, rec in records():
            members = layouts.plan(rec, p)
            self.assertEqual(sum(m["size"] for m in members), rec["size"], p)
            off = 0
            for m in members:  # contiguous, no padding
                self.assertEqual(m["off"], off, f"{p}: {m['ident']}")
                off += m["size"]
            name = layouts.camel(rec["name"])
            self.assertIn(f"size_of::<{name}>() == {rec['size']});", text, p)
            n += 1
        self.assertGreater(n, 0)

    def test_offset_modules_only_where_asked_and_match_the_plan(self):
        # `offsets = true` adds `pub mod <record>_at`; every other record's text is unchanged.
        n = 0
        for p, rec in records():
            rel = "docs/hld/layouts/" + os.path.basename(p)
            owner = layouts.OWNERS[layouts.prefix_of(p)][0]
            _, body = layouts.record_rs(p, rel, owner, "x")
            text = "\n".join(body)
            has = re.search(r"pub mod (\w+)_at \{", text)
            self.assertEqual(bool(has), bool(rec.get("offsets")), p)
            if not rec.get("offsets"):
                self.assertNotIn("_at {", text, p)
                continue
            n += 1
            consts = dict((k, int(v)) for k, v in re.findall(r"pub const (\w+): usize = (\d+);", text))
            self.assertEqual(consts.pop("SIZE"), rec["size"], p)
            # The plan names each constant, so a record's two `reserve`s stay distinct.
            expected = {}
            for m in layouts.plan(rec, rel):
                subs = m["subs"] if m["kind"] == "bits" else [dict(m, ident=m["ident"])]
                for s in subs:
                    expected[s["ident"].upper()] = m["off"]
            self.assertEqual(consts, expected, p)
        self.assertEqual(n, 7)  # slot, seat, counter cell (gx-state event::bytes), slot facts,
        # seat facts, the seat supply and the listing memo (05 "Incremental behaviour")

    def test_signature_keyword_bits_follow_the_toml(self):
        # L1 (02 "Keyword bits"): 48 rows, bits 0 to 47 once each, masks inside `keywords`.
        p = os.path.join(SPECS, "02-signature.toml")
        spec = layouts.load_toml(p)
        _, body = layouts.record_rs(p, "docs/hld/layouts/02-signature.toml", "02", "x")
        text = "\n".join(body)
        self.assertEqual(len(spec["keyword"]), 48)
        self.assertIn("pub const AT: u32 = 80;", text)
        for k in spec["keyword"]:
            self.assertIn(f"pub const {k['name'].upper()}: u64 = 1 << {k['bit']};", text)
        bad = dict(spec["record"])
        members = layouts.plan(bad, p)
        with self.assertRaises(SystemExit):
            layouts.keywords_rs(bad, members, [{"name": "x", "bit": 1, "cr": "", "cards": 0, "asks": 0, "reads": ""}], p)

    def test_every_spec_has_a_known_owner(self):
        for p in sorted(glob.glob(os.path.join(SPECS, "*.toml"))):
            self.assertIn(layouts.prefix_of(p), layouts.OWNERS)

    def test_unknown_prefix_fails(self):
        d = tempfile.mkdtemp(dir=spike())
        try:
            with open(os.path.join(d, "99-x.toml"), "w") as fh:
                fh.write('[record]\nname = "99-x"\ntitle = "x"\nsize = 1\nfields = [{ name = "a", bytes = 1 }]\n')
            with self.assertRaises(SystemExit):
                layouts.generate(d)
        finally:
            shutil.rmtree(d)

    def test_deterministic(self):
        self.assertEqual(layouts.generate(SPECS), layouts.generate(SPECS))
        a, b = tempfile.mkdtemp(dir=spike()), tempfile.mkdtemp(dir=spike())
        try:
            self.assertEqual(layouts.main(["--out", a]), 0)
            self.assertEqual(layouts.main(["--out", b]), 0)
            self.assertEqual(tree(a), tree(b))
            self.assertEqual(layouts.main(["--out", a, "--check"]), 0)
        finally:
            shutil.rmtree(a)
            shutil.rmtree(b)


class Events(unittest.TestCase):
    def setUp(self):
        self.ev, self.fa, self.cf = events.load(SPEC)

    def test_write_sets_name_known_facets(self):
        names = {f["name"] for f in self.fa["facet"]}
        sets = self.ev.get("sets", {})
        for s, fs in sets.items():
            self.assertTrue(set(fs) <= names, s)
        for k in self.ev["kind"]:
            for w in k["writes"]:
                self.assertTrue(w in names or w in sets, f"{k['name']} writes {w}")

    def test_ordinals_and_limits(self):
        ords = [k["ordinal"] for k in self.ev["kind"]]
        self.assertEqual(len(ords), len(set(ords)))
        self.assertTrue(all(0 <= o < 256 for o in ords))
        ordinary = [k["ordinal"] for k in self.ev["kind"] if not k.get("deferred") and not k.get("internal")]
        self.assertLessEqual(len(ordinary), self.ev["row"]["max_used"])
        row = self.ev["row"]
        self.assertTrue(all(o < row["reserved_from"] or row["ordinary_from"] <= o <= row["ordinary_to"] for o in ordinary))
        self.assertTrue(all(k.get("deferred") for k in self.ev["kind"] if 96 <= k["ordinal"] < row["ordinary_from"] or row["ordinary_to"] < k["ordinal"] < 128))
        # D5: 128 up holds internal kinds only.
        self.assertTrue(all(k.get("internal") for k in self.ev["kind"] if k["ordinal"] >= 128))
        self.assertLessEqual(len(self.fa["facet"]), 64)
        self.assertLessEqual(len(self.cf["field"]), 16)

    def test_ordinary_kind_limit_fails_when_broken(self):
        # D24 and 03: at most 112 ordinary kinds, each below 96 or in 104 to 119. The live spec passes;
        # a 97th ordinary kind, or an ordinary kind at a reserved ordinal, fails.
        row = self.ev["row"]
        events.check_kinds(self.ev["kind"], row)
        allowed = set(range(row["reserved_from"])) | set(range(row["ordinary_from"], row["ordinary_to"] + 1))
        free = sorted(allowed - {k["ordinal"] for k in self.ev["kind"]})
        ordinary = [k for k in self.ev["kind"] if not k.get("deferred") and not k.get("internal")]
        extra = [dict(name=f"X{o}", ordinal=o) for o in free]
        over = ordinary + extra + [dict(name="Y", ordinal=200 + i) for i in range(row["max_used"] + 1 - len(ordinary) - len(extra))]
        self.assertGreater(len(over), row["max_used"])
        with self.assertRaises(SystemExit):
            events.check_kinds(over, row)
        with self.assertRaises(SystemExit):
            events.check_kinds(ordinary + [dict(name="Z", ordinal=row["ordinary_to"] + 1)], row)
        text = events.generate(SPEC)[events.OUT]
        self.assertIn("assert!((USED & !DEFERRED).count_ones() <= 112", text)
        self.assertIn("assert!(((USED & !DEFERRED) >> 96) & !(0xffffu128 << 8) == 0", text)

    def test_internal_kinds_have_no_mask_and_no_ordinary_slot(self):
        # D5: an internal kind is 128 to 255, never counted as ordinary, never deferred; any other kind
        # at 128 up, or an internal kind below it, fails.
        row = self.ev["row"]
        kinds = self.ev["kind"]
        one = dict(name="Mark", ordinal=130, internal=True, group="control", writes=["TALLY"], payload=[])
        events.check_kinds(kinds + [one], row)
        for bad in (dict(one, ordinal=127), dict(one, ordinal=256), dict(one, deferred="X"), dict(one, internal=False)):
            with self.assertRaises(SystemExit, msg=str(bad)):
                events.check_kinds(kinds + [bad], row)
        # Many internal kinds do not eat the ordinary budget.
        many = [dict(one, name=f"M{i}", ordinal=128 + i) for i in range(128)]
        events.check_kinds(kinds + many, row)

    def test_unlistened_new_kind_warns_and_the_catalogue_does_not(self):
        # #2841: a new kind below 128 without `listened = true` warns (report tier); existing kinds are exempt.
        row = self.ev["row"]
        kinds = self.ev["kind"]
        self.assertEqual(events.unlistened_warnings(kinds, row), [])
        new = dict(name="Fresh", ordinal=71, group="control", writes=["TALLY"], payload=[])
        warned = events.unlistened_warnings(kinds + [new], row)
        self.assertEqual(len(warned), 1)
        self.assertIn("internal = true", warned[0])
        self.assertEqual(events.unlistened_warnings(kinds + [dict(new, listened=False)], row), warned)
        self.assertEqual(events.unlistened_warnings(kinds + [dict(new, listened=True)], row), [])
        self.assertEqual(events.unlistened_warnings(kinds + [dict(new, ordinal=130, internal=True)], row), [])
        events.check_kinds(kinds + [new], row)  # a warning, never a failure

    def test_generated_internal_kind_has_an_empty_mask(self):
        spec = tempfile.mkdtemp(dir=spike())
        try:
            for n in ("events", "facets", "chars_fields"):
                shutil.copy(os.path.join(SPEC, n + ".toml"), spec)
            with open(os.path.join(spec, "events.toml"), "a") as fh:
                fh.write('\n[[kind]]\nordinal = 130\nname = "TestMark"\ngroup = "control"\nwrites = ["TALLY"]\n'
                         'payload = []\nnames = "test"\ninternal = true\n')
            text = events.generate(spec)[events.OUT]
        finally:
            shutil.rmtree(spec)
        self.assertIn("pub const WRITES: [facet::FacetSet; 256]", text)
        self.assertIn("w[130] = facet::TALLY; // TestMark", text)
        # TestMark's bit (130) beside the live internal kinds' (D5: bit i is ordinal 128 + i).
        used = 1 << 2 | sum(1 << (k["ordinal"] - 128) for k in self.ev["kind"] if k.get("internal"))
        self.assertIn(f"pub const INTERNAL_USED: u128 = {used:#x};", text)
        self.assertIn("None => 0,", text)
        self.assertIn("checked_shl(self as u32)", text)
        self.assertIn("TestMark = 130,", text)
        used = [l for l in text.splitlines() if l.startswith("pub const USED:")][0]
        self.assertEqual(int(used.split("=")[1].strip(" ;"), 16) >> 128, 0)

    def test_payload_widths_match_the_event_row(self):
        row = layouts.load_toml(os.path.join(SPECS, "03-event.toml"))["record"]
        width = {f["name"]: f.get("bits", 8 * f.get("bytes", 0)) for f in row["fields"]}
        for k in self.ev["kind"]:
            for p in k["payload"]:
                self.assertEqual(p["width"], width[p["operand"]], f"{k['name']}.{p['operand']}")

    def test_spec_matches_the_docs(self):
        sys.path.insert(0, os.path.join(ROOT, "tools/spike"))
        import spec_check
        self.assertEqual(spec_check.problems(ROOT), [])

    def test_deterministic(self):
        self.assertEqual(events.generate(SPEC), events.generate(SPEC))


def rustc_found():
    return os.path.exists(RUSTC) or shutil.which(RUSTC) is not None


class Compiles(unittest.TestCase):
    def test_generated_rust_builds_no_std(self):
        if not rustc_found():
            # CI=true (set by GitHub Actions; the convention tools/bench uses) must not pass
            # without compiling (slip rule R9); a local run says why it skipped.
            if os.environ.get("CI") == "true":
                self.fail(f"no rustc at {RUSTC}: the compile check cannot run (CI=true)")
            self.skipTest(f"SKIP compile check (no rustc at {RUSTC}; CI=true makes this a failure)")
        d = tempfile.mkdtemp(dir=spike())
        try:
            out = os.path.join(d, "gen")
            self.assertEqual(layouts.main(["--out", out]), 0)
            self.assertEqual(events.main(["--out", out]), 0)
            srcs = sorted(os.path.relpath(p, d) for p in glob.glob(os.path.join(out, "*", "*.rs")))
            lib = ["#![no_std]", "#![deny(warnings)]"]
            for i, rel in enumerate(srcs):
                lib += [f"pub mod m{i} {{", f'    include!("{rel}");', "}"]
            with open(os.path.join(d, "lib.rs"), "w") as fh:
                fh.write("\n".join(lib) + "\n")
            r = subprocess.run([RUSTC, "--edition", "2024", "--crate-type", "lib", "--crate-name", "gx_gen_check",
                                "--out-dir", d, os.path.join(d, "lib.rs")], capture_output=True, text=True)
            self.assertEqual(r.returncode, 0, r.stderr[-4000:])
        finally:
            shutil.rmtree(d)


class CompileNeedsRustc(unittest.TestCase):
    def run_with(self, ci):
        global RUSTC
        old_rustc, old_ci = RUSTC, os.environ.get("CI")
        RUSTC = "/nonexistent/rustc-for-test"
        if ci:
            os.environ["CI"] = "true"
        else:
            os.environ.pop("CI", None)
        try:
            res = unittest.TestResult()
            Compiles("test_generated_rust_builds_no_std").run(res)
        finally:
            RUSTC = old_rustc
            if old_ci is None:
                os.environ.pop("CI", None)
            else:
                os.environ["CI"] = old_ci
        return res

    def test_missing_rustc_fails_under_ci(self):
        res = self.run_with(True)
        self.assertEqual(len(res.failures), 1)
        self.assertEqual(res.skipped, [])

    def test_missing_rustc_skips_locally_with_a_reason(self):
        res = self.run_with(False)
        self.assertEqual(res.failures, [])
        self.assertEqual(len(res.skipped), 1)
        self.assertIn("SKIP compile check", res.skipped[0][1])


class Sources(unittest.TestCase):
    def test_scan_names_sort_and_exclusions(self):
        d = tempfile.mkdtemp(dir=spike())
        try:
            for rel in ["src/lib.rs", "src/b.rs", "src/a.rs", "src/lower/z.rs", "src/lower/x.rs",
                        "src/bin/t.rs", "src/notes.txt", "data.toml"]:
                os.makedirs(os.path.dirname(os.path.join(d, rel)), exist_ok=True)
                open(os.path.join(d, rel), "w").write("x")
            paths = sources.scan(d, ["src"], ["data.toml"], ["src/lib.rs", "src/bin"])
            self.assertEqual(paths, ["data.toml", "src/a.rs", "src/b.rs", "src/lower/x.rs", "src/lower/z.rs"])
            names = [n for n, _ in sorted((os.path.relpath(p, "src/lower"), p) for p in paths)]
            self.assertEqual(names, ["../../data.toml", "../a.rs", "../b.rs", "x.rs", "z.rs"])
            text = sources.render(paths, "src/lower")
            self.assertEqual(text, sources.render(list(reversed(paths)), "src/lower"))
            self.assertIn('("../a.rs", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/a.rs"))),', text)
        finally:
            shutil.rmtree(d)


class Lanes(unittest.TestCase):
    def test_order_first_then_unlisted_sorted(self):
        d = tempfile.mkdtemp(dir=spike())
        self.addCleanup(shutil.rmtree, d)
        os.makedirs(os.path.join(d, "lanes"))
        for f in ["b.rs", "a.rs", "z.rs", "m.rs", "notes.txt"]:
            open(os.path.join(d, "lanes", f), "w").write("x")
        open(os.path.join(d, "ORDER"), "w").write("z\n# c\n\nb  # why\n")
        found = set(lanes.scan(d, "lanes"))
        self.assertEqual(found, {"a", "b", "m", "z"})
        names = lanes.arrange(found, lanes.read_order(os.path.join(d, "ORDER")))
        self.assertEqual(names, ["z", "b", "a", "m"])  # a name not in ORDER is appended
        text = lanes.render(names, lambda n: "p/" + n + ".rs")
        self.assertIn('#[path = "p/a.rs"]\npub mod a;', text)
        self.assertLess(text.index('name: "z"'), text.index('name: "a"'))

    def test_lane_files_are_found_when_the_tree_or_the_output_is_reached_through_a_link(self):
        d = tempfile.mkdtemp(dir=spike())
        self.addCleanup(shutil.rmtree, d)
        os.makedirs(os.path.join(d, "disk/deep/pkg/lanes"))
        open(os.path.join(d, "disk/deep/pkg/lanes/a.rs"), "w").close()
        open(os.path.join(d, "disk/deep/pkg/ORDER"), "w").close()
        os.symlink("disk/deep", os.path.join(d, "link"))
        for pkg, out in (("disk/deep/pkg", "link/out"), ("link/pkg", "disk/deep/out"), ("link/pkg", "plain/out")):
            out = os.path.join(d, out, "lanes.rs")
            subprocess.run([sys.executable, os.path.join(HERE, "lanes.py"), "--pkg", os.path.join(d, pkg),
                            "--dir", "lanes", "--order", "ORDER", "--out", out], check=True)
            with open(out) as f:
                path = re.search(r'#\[path = "(.*)"\]', f.read()).group(1)
            # Opened as the compiler does: `..` and links are followed by the system, not by text.
            self.assertTrue(os.path.isfile(f"{os.path.dirname(out)}/{path}"), (pkg, path))

    def test_a_missing_or_repeated_name_in_order_fails(self):
        for order in (["a", "gone"], ["a", "a"]):
            with self.assertRaises(SystemExit):
                lanes.arrange({"a"}, order)


class MutantGroups(unittest.TestCase):
    def mk(self, files, order):
        d = tempfile.mkdtemp(dir=spike())
        self.addCleanup(shutil.rmtree, d)
        os.makedirs(os.path.join(d, "m"))
        for f, body in files.items():
            open(os.path.join(d, "m", f), "w").write(body)
        open(os.path.join(d, "ORDER"), "w").write(order)
        return d

    def test_order_first_then_declared_files_sorted(self):
        d = self.mk(
            {"z.rs": "// group: Z + HOMES\n", "b.rs": "// group: B\n", "a.rs": "// group: A + SCOPED + PLAN\n",
             "hooks.rs": "// no header\n"},
            "z::Z + HOMES  # why\n\n# c\nb::B\n",
        )
        found = mutant_groups.scan(d, "m")
        self.assertEqual(sorted(found), ["a", "b", "z"])  # a file with no header is no group
        order = mutant_groups.read_order(os.path.join(d, "ORDER"))
        entries = mutant_groups.arrange(found, order, {"a", "b", "z", "hooks"})
        self.assertEqual(entries, ["z::Z + HOMES", "b::B", "a::A + SCOPED + PLAN"])  # a is appended
        text = mutant_groups.render(entries, lambda n: "p/" + n + ".rs")
        self.assertIn('"p/a.rs" a::A + SCOPED + PLAN,', text)
        self.assertLess(text.index("z::Z"), text.index("a::A"))

    def test_a_missing_or_repeated_name_in_order_fails(self):
        for order in (["a::A", "gone::G"], ["a::A", "a::A"]):
            with self.assertRaises(SystemExit):
                mutant_groups.arrange({"a": "a::A"}, order, {"a"})

    def test_a_group_file_the_registry_leaves_out_is_named(self):
        texts = {
            "a": "group! {\n    A;\n}\npub const HOMES: &[u8] = &[];\npub const POINTS: &[u8] = &[];\n",
            "b": "//! no header\ngroup! {\n    B;\n}\n",
            "hooks": "pub fn plan() {}\n",
        }
        left = mutant_groups.unregistered(["a::A + HOMES"], texts)
        self.assertEqual([x.split(" ")[0] for x in left], ["a.rs", "b.rs"])
        self.assertIn("POINTS", left[0])
        self.assertEqual(mutant_groups.unregistered(["a::A + HOMES + POINTS", "b::B"], texts), [])


def spike():
    d = os.path.join(ROOT, ".spike")
    os.makedirs(d, exist_ok=True)
    return d


def tree(d):
    out = {}
    for p in sorted(glob.glob(os.path.join(d, "**", "*"), recursive=True)):
        if os.path.isfile(p):
            out[os.path.relpath(p, d)] = open(p, "rb").read()
    return out


if __name__ == "__main__":
    unittest.main()
