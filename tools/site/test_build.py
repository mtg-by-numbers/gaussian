#!/usr/bin/env python3
"""Tests for the docs-site build check (tools/site/build.py --check) and bare-count rejection.

    python3 -m unittest tools/site/test_build.py
"""
import glob
import importlib.util
import io
import os
import re
import subprocess
import sys
import tempfile
import unittest
from contextlib import redirect_stdout
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
SPIKE = os.path.join(ROOT, ".spike")

sys.path.insert(0, os.path.join(ROOT, "tools", "bench"))
import manifest  # noqa: E402


def _pinned_markdown_version():
    req = os.path.join(HERE, "requirements.txt")
    with open(req, encoding="utf-8") as fh:
        for line in fh:
            m = re.match(r"^markdown==([^\s\\]+)", line.strip())
            if m:
                return m.group(1)
    return ""


SITE_PY = ""  # the PYTHONPATH directory an earlier resolve had to add ("" when the interpreter has markdown)


def _resolve_markdown_path():
    """Return a PYTHONPATH directory that provides markdown, '' if already importable, or None.

    A second call finds markdown importable only because the first one added `SITE_PY` to this
    process's `sys.path`; it returns that directory again, so a subprocess the tests spawn
    (the CLI check) gets markdown too.
    """
    global SITE_PY
    if importlib.util.find_spec("markdown") is not None:
        return SITE_PY
    gx_tools = os.environ.get("GX_TOOLS") or os.path.expanduser("~/.cache/gaussian/tools")
    for cand in sorted(glob.glob(os.path.join(gx_tools, "site-py-*"))):
        if os.path.isdir(os.path.join(cand, "markdown")):
            SITE_PY = cand
            return cand
    dist = "/usr/lib/python3/dist-packages"
    if os.path.isdir(os.path.join(dist, "markdown")):
        want = _pinned_markdown_version()
        p = subprocess.run(
            [sys.executable, "-c", "import markdown; print(markdown.__version__)"],
            env={**os.environ, "PYTHONPATH": dist},
            capture_output=True, text=True,
        )
        if p.returncode == 0 and (not want or p.stdout.strip() == want):
            SITE_PY = dist
            return dist
    return None


def _load_build():
    """Import tools/site/build.py, resolving markdown from cache or system packages if needed."""
    extra = _resolve_markdown_path()
    if extra is None:
        return None, None
    if extra and extra not in sys.path:
        sys.path.insert(0, extra)
    if HERE not in sys.path:
        sys.path.insert(0, HERE)
    import build as site_build  # noqa: E402
    return site_build, extra


class BareCountCheck(unittest.TestCase):
    """A docs page with an un-attributed instruction count fails the check (red-first)."""

    @classmethod
    def setUpClass(cls):
        os.makedirs(SPIKE, exist_ok=True)

    def test_bare_count_fails_manifest_check_and_attribution_clears_it(self):
        with tempfile.TemporaryDirectory(dir=SPIKE) as d:
            page = os.path.join(d, "hld", "sample.md")
            os.makedirs(os.path.dirname(page), exist_ok=True)
            with open(page, "w", encoding="utf-8") as fh:
                fh.write("# Sample\n\nThe pass loop takes 98,765 instructions.\n")
            bad = manifest.violations(root=d)
            self.assertTrue(bad, "expected a bare un-attributed count to fail")
            self.assertEqual(bad[0][2], "98,765")

            with open(page, "w", encoding="utf-8") as fh:
                fh.write("# Sample\n\nThe pass loop takes 98,765 instructions, measured at `921ff6e8f4`.\n")
            self.assertEqual(manifest.violations(root=d), [])


class SiteBuildCheck(unittest.TestCase):
    """End-to-end checks for tools/site/build.py --check."""

    @classmethod
    def setUpClass(cls):
        os.makedirs(SPIKE, exist_ok=True)
        cls.build, cls.extra_py = _load_build()

    def _require_markdown(self):
        if self.build is None:
            self.skipTest("markdown package unavailable in this Python environment")

    def test_build_check_fails_on_bare_count_in_docs(self):
        self._require_markdown()
        bm = self.build.bench_page.manifest
        orig_violations = bm.violations
        with tempfile.TemporaryDirectory(dir=SPIKE) as d:
            page = os.path.join(d, "hld", "sample.md")
            os.makedirs(os.path.dirname(page), exist_ok=True)
            with open(page, "w", encoding="utf-8") as fh:
                fh.write("# Sample\n\nThe pass loop runs in 98,765 instructions.\n")
            with mock.patch.object(bm, "violations", side_effect=lambda doc=None: orig_violations(doc, root=d)), \
                    mock.patch.object(bm, "ALLOW", os.path.join(d, "allow.txt")):
                with self.assertRaises(SystemExit) as ctx:
                    self.build.Site(offline=True).check()
            self.assertIn("98,765", str(ctx.exception))
            self.assertIn("bench-manifest.json", str(ctx.exception))

    def test_build_check_fails_on_broken_link_and_missing_anchor(self):
        self._require_markdown()
        with tempfile.TemporaryDirectory(dir=SPIKE) as d:
            os.makedirs(os.path.join(d, "hld"), exist_ok=True)
            with open(os.path.join(d, "hld", "a.md"), "w", encoding="utf-8") as fh:
                fh.write("# Page A\n\nSee [missing](nope.md) and [bad anchor](#no-such-heading).\n")
            out = io.StringIO()
            with mock.patch.object(self.build, "DOCS", d), \
                    mock.patch.object(self.build.bench_page, "check", return_value=None), \
                    redirect_stdout(out):
                with self.assertRaises(SystemExit) as ctx:
                    self.build.Site(offline=True).check()
            self.assertIn("failed checks", str(ctx.exception))
            self.assertIn("broken link nope.md", out.getvalue())
            self.assertIn("missing anchor #no-such-heading", out.getvalue())

    def test_offline_waves_makes_no_network_call(self):
        self._require_markdown()
        import waves
        with mock.patch.dict(os.environ, {}, clear=False):
            os.environ.pop("WAVES_FILE", None)
            with mock.patch.object(waves, "section", side_effect=AssertionError("should not fetch live waves")):
                text = self.build.waves_text(offline=True)
        self.assertEqual(text, waves.UNAVAILABLE + "\n")

        with tempfile.TemporaryDirectory(dir=SPIKE) as d:
            wf = os.path.join(d, "waves.md")
            with open(wf, "w", encoding="utf-8") as fh:
                fh.write("Custom waves\n")
            with mock.patch.dict(os.environ, {"WAVES_FILE": wf}):
                self.assertEqual(self.build.waves_text(offline=True), "Custom waves\n")

    def test_live_roadmap_draws_linked_rows_from_the_waves_facts(self):
        """Online, the roadmap page draws each linked row's state from the facts the waves step wrote,
        with no edit to docs/roadmap.json; offline it draws the committed chart and table."""
        self._require_markdown()
        import json
        import roadmap_live
        with open(self.build.ROADMAP, encoding="utf-8") as fh:
            rows = [r for s in json.load(fh)["sections"] for r in s["rows"]]
        r = next(r for r in rows if r.get("links", {}).keys() == {"issues"} and r["state"] != "done")
        facts = {"issues": {str(n): {"state": "closed", "labels": [], "milestone": None} for n in r["links"]["issues"]},
                 "pulls": []}
        with tempfile.TemporaryDirectory(dir=SPIKE) as d:
            wf = os.path.join(d, "waves.md")
            with open(wf, "w", encoding="utf-8") as fh:
                fh.write("W\n")
            with open(os.path.join(d, roadmap_live.FACTS_NAME), "w", encoding="utf-8") as fh:
                json.dump(facts, fh)
            m1 = os.path.join(d, "m1.json")
            with open(m1, "w", encoding="utf-8") as fh:
                json.dump({"commit": "c0ffee1234", "cards": 400, "compiled": 391, "blocked": 9, "decks": 4,
                           "decks_clear": 0, "lists": {}}, fh)
            with mock.patch.dict(os.environ, {"WAVES_FILE": wf, "GX_M1_FILE": m1}), \
                    mock.patch.object(roadmap_live, "head_time", return_value="2026-12-30T12:00"):
                site = self.build.Site(offline=False)
                live = site.render("roadmap.md")
                published = roadmap_live.published(site.live_roadmap(), commit="c0ffee1234")
            with mock.patch.dict(os.environ, {"WAVES_FILE": wf}), \
                    mock.patch.object(roadmap_live, "facts_for_build", side_effect=AssertionError("offline reads no facts")):
                offline = self.build.Site(offline=True).render("roadmap.md")
        name = re.escape(r["name"])
        self.assertRegex(live, name + r"</td>\s*<td[^>]*>done</td>")
        self.assertIn("/milestone/", live, "every row links to its milestone")
        self.assertNotIn("(not linked)", live)
        self.assertIn("we are here · Dec 30 12:00", live)
        self.assertNotIn("ROADMAPLIVESVG", live)
        self.assertNotIn("(not linked)", offline)
        self.assertIn("391 of 400; 9 cards blocked", live, "M1 counts come from the m1 job's file")
        self.assertIn("M1 lists at <code>c0ffee1234</code>", live)
        self.assertNotIn("391 of 400", offline)
        self.assertEqual((published["commit"], published["as_of"], published["live"]), ("c0ffee1234", "2026-12-30T12:00", True))
        self.assertEqual(next(x for x in published["rows"] if x["id"] == r["id"])["state"], "done")
        self.assertNotRegex(offline, name + r"</td>\s*<td[^>]*>done</td>")

    def test_cli_check_passes_repo_without_writing_site(self):
        self._require_markdown()
        env = dict(os.environ)
        if self.extra_py:
            env["PYTHONPATH"] = self.extra_py + (":" + env["PYTHONPATH"] if env.get("PYTHONPATH") else "")
        p = subprocess.run(
            [sys.executable, os.path.join(HERE, "build.py"), "--check"],
            cwd=ROOT, env=env, capture_output=True, text=True, timeout=60,
        )
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertIn("site: ok (", p.stdout)
        self.assertFalse(os.path.exists(os.path.join(ROOT, "_site")))

    def test_excluded_internal_pages_never_ship_and_links_to_them_strip_cleanly(self):
        self._require_markdown()
        site = self.build.Site(offline=True)
        with redirect_stdout(io.StringIO()):
            rendered, landing, search = site.check()
        paths = [dst for dst, _ in rendered]
        for dst in paths:
            self.assertFalse(dst.startswith(("agents/", "history/")), dst)
            self.assertNotRegex(dst, r"review|audit|08-building-with-agents|bench-reviews")
        for hit in search:
            self.assertFalse(hit["u"].startswith(("agents/", "history/")), hit)
            self.assertNotRegex(hit["u"], r"review|audit|08-building-with-agents|bench-reviews")
        self.assertNotIn("History", landing)
        self.assertNotIn("reviews and audits of every change", landing)
        self.assertIn("14 articles for readers outside the project", landing)

        by_dst = dict(rendered)
        self.assertNotIn("08-building-with-agents", by_dst["blog/index.html"])
        self.assertNotIn("How it is built", by_dst["blog/index.html"])
        self.assertNotIn("bench-reviews", by_dst["analytics.html"])
        self.assertNotIn("Review reports", by_dst["analytics.html"])
        self.assertNotIn("agents/do-not", by_dst["blog/32-using-the-engine.html"])
        self.assertNotIn("audit-performance", by_dst["blog/09-search-copy-undo-playout.html"])
        self.assertNotIn("../agents/", by_dst["hld/23-merge-queue.html"])
        self.assertNotIn("../history/", by_dst["hld/23-merge-queue.html"])

    def test_strip_excluded_links_turns_relative_internal_links_into_plain_text(self):
        self._require_markdown()
        src = "Read [the rules](00-invariants.md), [`do not`](../agents/do-not.md), and [hist](../history/README.md#x)."
        out = self.build.Site.strip_excluded_links("hld/23-merge-queue.md", src)
        self.assertEqual(out, "Read [the rules](00-invariants.md), `do not`, and hist.")


class ComplianceTiles(unittest.TestCase):
    """The compliance page's tiles: the unproven one only when the ledger row carries the count."""

    @classmethod
    def setUpClass(cls):
        os.makedirs(SPIKE, exist_ok=True)
        cls.build, _ = _load_build()

    def setUp(self):
        # Skip before a test reads self.build.compliance_tiles: a skip inside _row came too late.
        if self.build is None:
            self.skipTest("markdown package unavailable in this Python environment")

    def _row(self, **led):
        return {"commit": "a" * 40, "scenarios": 5, "mutants": 4,
                "ledger": {"ids": 3_329, "follows": 600, "deferred": 300, **led}}

    def test_the_unproven_tile_names_its_count_and_links_the_statuses(self):
        tiles = self.build.compliance_tiles(self._row(unproven=12), "analytics.html")
        self.assertIn('<span class="stat-q">Unproven</span><span class="stat-v">12</span>'
                      '<span class="stat-u">rule ids whose scenarios pass but no mutant proves them</span>', tiles)
        self.assertIn('<a class="stat" href="#statuses">', tiles)
        self.assertIn('class="stats cols5"', tiles)

    def test_the_unproven_tile_is_omitted_when_the_row_lacks_the_count(self):
        tiles = self.build.compliance_tiles(self._row(), "analytics.html")
        self.assertNotIn("Unproven", tiles)
        self.assertNotIn("cols5", tiles)
        self.assertEqual(tiles.count('<a class="stat"'), 4)


class BenchAge(unittest.TestCase):
    """The bench page says how old its numbers are, from the two commits' dates and nothing else."""

    BASELINE = {"commit": "8a75409a3f56c293950dde2d4bb7375db0de6083", "date": "2026-12-01 20:20 UTC"}
    HEAD = "b" * 40

    @classmethod
    def setUpClass(cls):
        os.makedirs(SPIKE, exist_ok=True)
        cls.build, _ = _load_build()

    def _line(self, head_date, head=HEAD):
        if self.build is None:
            self.skipTest("markdown package unavailable in this Python environment")
        return self.build.bench_freshness(self.BASELINE, head, head_date)

    def test_a_build_on_the_same_day_is_not_stale(self):
        self.assertEqual(
            self._line("2026-12-01T09:14:00Z"),
            '<p class="bench-age">Bench numbers measured at <code>8a75409a3f</code> on 2026-12-01; this site '
            f'built from <code>{"b" * 10}</code> (2026-12-01), the same day.</p>')

    def test_one_day_later_is_not_stale(self):
        self.assertEqual(
            self._line("2026-12-02T00:00:00Z"),
            '<p class="bench-age">Bench numbers measured at <code>8a75409a3f</code> on 2026-12-01; this site '
            f'built from <code>{"b" * 10}</code> (2026-12-02), 1 day later.</p>')

    def test_three_days_later_is_stale(self):
        line = self._line("2026-12-04T07:02:34Z")
        self.assertIn('class="bench-age stale"', line)
        self.assertIn("(2026-12-04), 3 days later.</p>", line)

    def test_a_failed_git_names_only_the_baseline(self):
        self.assertEqual(
            self._line(None, None),
            '<p class="bench-age">Bench numbers measured at <code>8a75409a3f</code> on 2026-12-01.</p>')

    def test_the_head_commit_is_none_when_git_fails(self):
        if self.build is None:
            self.skipTest("markdown package unavailable in this Python environment")
        for failure in (OSError("no git here"), subprocess.TimeoutExpired("git", 30)):
            with mock.patch.object(subprocess, "run", side_effect=failure):
                self.assertIsNone(self.build.bench_head())
        failed = mock.Mock(returncode=128, stdout="fatal: not a git repository\n")
        with mock.patch.object(subprocess, "run", return_value=failed):
            self.assertIsNone(self.build.bench_head())

    def test_the_head_commit_is_the_commit_and_its_date(self):
        if self.build is None:
            self.skipTest("markdown package unavailable in this Python environment")
        ok = mock.Mock(returncode=0, stdout=f"{self.HEAD} 2026-12-04T07:02:34Z\n")
        with mock.patch.object(subprocess, "run", return_value=ok) as run:
            self.assertEqual(self.build.bench_head(), (self.HEAD, "2026-12-04T07:02:34Z"))
        self.assertEqual(run.call_args[0][0][-2:], ["-1", "--format=%H %cI"])

    def test_the_line_sits_after_the_first_paragraph_only(self):
        if self.build is None:
            self.skipTest("markdown package unavailable in this Python environment")
        body = "<h1 id=\"t\">T</h1>\n<p>The intro.</p>\n<p>The second.</p>\n"
        out = self.build.with_bench_age(body, self.BASELINE, (self.HEAD, "2026-12-04T10:00:00Z"))
        self.assertTrue(out.startswith('<h1 id="t">T</h1>\n<p>The intro.</p>\n<p class="bench-age stale">'), out)
        self.assertLess(out.index("bench-age"), out.index("<p>The second.</p>"))


if __name__ == "__main__":
    unittest.main()


class CoreScaling(unittest.TestCase):
    """The bench page takes its core-scaling section from the hand-measured report at build time."""

    REPORT = ("# Report\n\nIntro.\n\n<!-- core-scaling:begin -->\n## Does it scale across cores?\n\n"
              "![Speed-up](img/s.svg) [the table](#full) [methods](../bench/methods.md) "
              "[site](https://example.org/a)\n<!-- core-scaling:end -->\n\nRest.\n")
    PAGE = "# How fast\n\nIntro.\n\n## Not like for like\n\n- a\n\n---\n\n*Provenance.*\n"

    @classmethod
    def setUpClass(cls):
        os.makedirs(SPIKE, exist_ok=True)
        cls.build, _ = _load_build()

    def setUp(self):
        if self.build is None:
            self.skipTest("markdown package unavailable in this Python environment")

    def test_the_section_sits_before_not_like_for_like_with_links_rewritten(self):
        out = self.build.with_core_scaling(self.PAGE, self.REPORT)
        self.assertLess(out.index("## Does it scale across cores?"), out.index("## Not like for like"))
        self.assertIn("![Speed-up](../reports/img/s.svg)", out)
        self.assertIn("[the table](../reports/scaling-32.md#full)", out)
        self.assertIn("[methods](../bench/methods.md)", out)
        self.assertIn("[site](https://example.org/a)", out)
        self.assertNotIn("Rest.", out)

    def test_without_the_heading_it_goes_before_the_provenance_rule(self):
        page = "# How fast\n\nIntro.\n\n---\n\n*Provenance.*\n"
        out = self.build.with_core_scaling(page, self.REPORT)
        self.assertLess(out.index("## Does it scale across cores?"), out.index("*Provenance.*"))

    def test_a_report_without_markers_leaves_the_page_alone(self):
        self.assertEqual(self.build.with_core_scaling(self.PAGE, "# Report\n\nNo section.\n"), self.PAGE)
        self.assertEqual(self.build.with_core_scaling(self.PAGE, None), self.PAGE)


class EvalPanel(unittest.TestCase):
    """The evaluation panel (docs/eval/README.md, tools/eval/panel.py): drawn from the report job's panel,
    and "no run yet" with none."""

    FIXTURE = os.path.join(ROOT, "tools", "eval", "fixture", "panel.json")

    @classmethod
    def setUpClass(cls):
        os.makedirs(SPIKE, exist_ok=True)
        cls.build, _ = _load_build()

    def setUp(self):
        if self.build is None:
            self.skipTest("markdown package unavailable in this Python environment")

    def _page(self, panel_file):
        with mock.patch.dict(os.environ, {"EVAL_PANEL_FILE": panel_file}):
            return self.build.Site(offline=True).render(self.build.EVAL_PAGE)

    def test_the_page_has_a_tile_and_a_trend_per_measure_from_the_panel(self):
        import panel
        page = self._page(self.FIXTURE)
        self.assertNotIn("<!-- eval:panel -->", page)
        self.assertEqual(page.count('<div class="stat">'), len(panel.MEASURES))
        self.assertEqual(page.count('class="evtrend"'), len(panel.MEASURES))
        for _, label, _, _ in panel.MEASURES:
            self.assertIn(f'<span class="stat-q">{label}</span>', page)
        self.assertIn("measured at commit <code>fixture-d</code>", page)
        self.assertNotIn(f"<span class=\"stat-v\">{panel.NO_RUN}</span>", page)

    def test_a_stage_worse_calibrated_and_below_the_band_reads_diverging(self):
        page = self._page(self.FIXTURE)
        self.assertRegex(page, r"<code>g-learned</code>.*?<strong>diverging</strong>")
        self.assertRegex(page, r"<code>b-settled</code>.*?<strong>converging</strong>")
        self.assertRegex(page, r"<code>c-counted</code>.*?<strong>flat</strong>")

    def test_with_no_artifact_each_tile_says_no_run_yet_and_the_build_passes(self):
        import panel
        missing = os.path.join(SPIKE, "no-such-panel.json")
        page = self._page(missing)
        self.assertEqual(page.count(f'<span class="stat-v">{panel.NO_RUN}</span>'), len(panel.MEASURES))
        with mock.patch.dict(os.environ, {"EVAL_PANEL_FILE": missing}), redirect_stdout(io.StringIO()):
            self.build.Site(offline=True).check()

    def test_the_panel_check_passes_on_the_fixture(self):
        import panel
        with redirect_stdout(io.StringIO()):
            self.assertEqual(panel.check(), 0)


class InlineSvgDarkBlock(unittest.TestCase):
    """tools/spike/site.py drops an SVG's own dark-mode blocks when it inlines it (the page's
    tokens theme it) and keeps every other rule: a class defined after the dark block, or
    between two of them, survives (a cut to `</style>` dropped those, and boxes drew black)."""

    @classmethod
    def setUpClass(cls):
        os.makedirs(SPIKE, exist_ok=True)
        cls.build, _ = _load_build()

    def setUp(self):
        if self.build is None:
            self.skipTest("markdown package unavailable in this Python environment")

    def test_rules_after_and_between_dark_blocks_are_kept(self):
        svg = ('<svg><style>.a{fill:red}@media (prefers-color-scheme: dark){.a{fill:#111}.b{fill:#222}}'
               '.c{fill:blue}</style><rect class="c"/><style>.d{fill:green}'
               '@media (prefers-color-scheme: dark){.d{fill:#333}}</style></svg>')
        out = self.build.spike.drop_dark(svg)
        self.assertNotIn("prefers-color-scheme", out)
        self.assertNotIn("#111", out)
        self.assertNotIn("#333", out)
        for kept in (".a{fill:red}", ".c{fill:blue}", '<rect class="c"/>', ".d{fill:green}"):
            self.assertIn(kept, out)

    def test_an_svg_without_a_dark_block_is_unchanged(self):
        svg = "<svg><style>.a{fill:red}</style></svg>"
        self.assertEqual(self.build.spike.drop_dark(svg), svg)

    def test_every_committed_figure_keeps_its_classes(self):
        # Each class a figure's elements use, and its light stylesheet defines, is still defined inlined.
        for path in glob.glob(os.path.join(ROOT, "docs", "**", "*.svg"), recursive=True):
            svg = open(path, encoding="utf-8").read()
            out = self.build.spike.drop_dark(svg)
            self.assertNotIn("prefers-color-scheme: dark){", out, path)
            light = re.sub(r"@media \(prefers-color-scheme: dark\)\{(?:[^{}]|\{[^{}]*\})*\}", "", svg)
            for name in set(re.findall(r"\.([A-Za-z][\w-]*)\{", light)):
                self.assertIn("." + name + "{", out, f"{path}: .{name}")
