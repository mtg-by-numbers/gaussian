#!/usr/bin/env python3
"""The site's menu and page checks (tools/site/nav.py), on fixtures and on the repo's own docs.
Standard library only: no site build, no Markdown package.

    python3 -m unittest tools/site/test_nav.py
"""
import os, sys, unittest

HERE = os.path.dirname(os.path.abspath(__file__))
DOCS = os.path.join(os.path.dirname(os.path.dirname(HERE)), "docs")
sys.path.insert(0, HERE)
import nav  # noqa: E402


def section(*labels):
    """One section whose items carry the given (num, title) labels."""
    return nav.Section("x", "X", [nav.Group("G", [nav.Item(f"p{i}.md", t, n) for i, (n, t) in enumerate(labels)])])


def repo():
    titles = {}
    for rel in nav.pages(DOCS):
        with open(os.path.join(DOCS, rel), encoding="utf-8") as f:
            titles[rel] = nav.page_title(f.read(), rel)
    return titles, nav.plan(lambda r: r in titles, titles)


class NavTitles(unittest.TestCase):
    def test_a_title_at_the_limit_passes(self):
        self.assertEqual(nav.long_titles([section(("", "x" * nav.NAV_MAX))]), [])

    def test_a_title_over_the_limit_fails(self):
        bad = nav.long_titles([section(("", "x" * (nav.NAV_MAX + 1)))])
        self.assertEqual(len(bad), 1)
        self.assertIn(f"over {nav.NAV_MAX}", bad[0])

    def test_a_number_label_counts(self):
        """`12 ` takes three characters of the line."""
        title = "y" * (nav.NAV_MAX - 2)
        self.assertEqual(nav.long_titles([section(("1", title))]), [])
        self.assertEqual(len(nav.long_titles([section(("12", title))])), 1)

    def test_a_long_group_heading_fails(self):
        sec = nav.Section("x", "X", [nav.Group("z" * (nav.NAV_MAX + 1), [nav.Item("a.md", "A")])])
        self.assertEqual(len(nav.long_titles([sec])), 1)

    def test_the_repo_menus_fit_one_line(self):
        _, sections = repo()
        self.assertEqual(nav.long_titles(sections), [])

    def test_every_repo_page_has_a_named_group(self):
        """A page nav.py does not place lands in an "Other" group; none does today."""
        _, sections = repo()
        other = [i.rel for s in sections for g in s.groups if g.heading == "Other" for i in g.items]
        self.assertEqual(other, [])

    def test_the_top_bar_order(self):
        _, sections = repo()
        self.assertEqual([s.name for s in sections], ["Design", "Compliance", "Roadmap", "Articles", "Benchmarks"])

    def test_design_starts_with_the_invariants_and_ends_with_the_measurements(self):
        _, sections = repo()
        design = sections[0]
        self.assertEqual(design.first(), "hld/00-invariants.md")
        self.assertEqual(design.groups[-1].heading, "Measurements")
        self.assertEqual(design.groups[-1].items[0].rel, "reports/README.md")

    def test_coverage_pages_placed_in_compliance_and_proof(self):
        _, sections = repo()
        compliance = next(s for s in sections if s.key == "compliance")
        rels = [i.rel for i in compliance.groups[0].items]
        self.assertEqual(rels[:3], ["compliance.md", "proving.md", "coverage.md"])
        roadmap = next(s for s in sections if s.key == "roadmap")
        self.assertNotIn("coverage.md", [i.rel for i in roadmap.items()])
        design = next(s for s in sections if s.key == "design")
        proof = next(g for g in design.groups if g.heading == "Proof and speed")
        self.assertIn("hld/25-coverage.md", proof.rels())

    def test_the_analytics_pages_sit_under_analytics_in_the_roadmap(self):
        _, sections = repo()
        roadmap = next(s for s in sections if s.key == "roadmap")
        self.assertEqual(roadmap.groups[0].rels(), ["roadmap.md", "analytics.md"])
        group = next(g for g in roadmap.groups if g.heading == "Analytics")
        self.assertEqual(group.rels(), ["analytics/rule-ledger.md", "analytics/card-reach.md"])

    def test_bots_and_policies_group_in_design(self):
        _, sections = repo()
        roadmap = next(s for s in sections if s.key == "roadmap")
        rels = [i.rel for i in roadmap.items()]
        for r in ["policies.md", "seeding.md", "policy-cost.md", "bot-howto.md"]:
            self.assertNotIn(r, rels)
        design = next(s for s in sections if s.key == "design")
        bots = next(g for g in design.groups if g.heading == "Bots and policies")
        self.assertEqual(bots.rels(), ["hld/26-policies.md", "policies.md",
                                       "bot-howto.md", "net-howto.md", "search-bot.md",
                                       "policy-cost.md", "seeding.md"])
        items = {i.rel: i.label() for i in bots.items}
        self.assertEqual(items["bot-howto.md"], "Writing a bot")
        self.assertEqual(items["net-howto.md"], "Using and training nets")
        self.assertEqual(items["seeding.md"], "Seeding")
        self.assertEqual(items["policy-cost.md"], "Policy cost")
        self.assertEqual(items["search-bot.md"], "Search bot and nets")
        serving = next(g for g in design.groups if g.heading == "Serving")
        rs = serving.rels()
        self.assertIn("hld/22-encoders.md", rs)
        self.assertNotIn("state-encoding.md", rs)

    def test_quickstart_sits_under_start_in_design(self):
        _, sections = repo()
        design = next(s for s in sections if s.key == "design")
        start = next(g for g in design.groups if g.heading == "Start")
        self.assertEqual(start.items[0].rel, "hld/00-invariants.md")
        self.assertIn("quickstart.md", start.rels())
        qs = next(i for i in start.items if i.rel == "quickstart.md")
        self.assertEqual(qs.title, "Quickstart")

    def test_internal_agent_history_review_and_agent_blog_pages_are_excluded(self):
        pages = nav.pages(DOCS)
        _, sections = repo()
        planned = [i.rel for s in sections for g in s.groups for i in g.items]
        for rels in (pages, planned):
            self.assertFalse(any(r.startswith("agents/") for r in rels))
            self.assertFalse(any(r.startswith("history/") for r in rels))
            self.assertFalse(any(r.startswith("reports/review-") for r in rels))
            self.assertNotIn("blog/08-building-with-agents.md", rels)
            self.assertNotIn("analytics/bench-reviews.md", rels)
        design = next(s for s in sections if s.key == "design")
        contrib = next(g for g in design.groups if g.heading == "Contributing")
        self.assertEqual(contrib.rels(), ["README.md", "templates/core-topic.md", "templates/rules-doc.md"])
        articles = next(s for s in sections if s.key == "articles")
        self.assertNotIn("How it is built", [g.heading for g in articles.groups])

    def test_rule_numbers_and_report_titles(self):
        self.assertEqual(nav.rule_num("rules/614-616-replacement-prevention.md"), "614–616")
        self.assertEqual(nav.rule_num("rules/702-b-faces.md"), "702b")
        self.assertEqual(nav.rule_num("rules/613-layers.md"), "613")
        self.assertEqual(nav.report_title("Independent review: PR #230"), "Review of PR #230")
        self.assertEqual(nav.report_title("Wave audit: wave 4, second half"), "Wave 4 audit, part 2")
        self.assertEqual(nav.report_title("Independent review: main at 870b6c6"), "Review of main 870b6c6")


class OneLineFolds(unittest.TestCase):
    def test_details_and_summary_on_one_line_fail(self):
        bad = nav.one_line_folds("x.md", "# T\n\n<details><summary>Full numbers: 9 rows</summary>\n\n| a |\n\n</details>\n")
        self.assertEqual(len(bad), 1)
        self.assertIn("docs/x.md:3", bad[0])

    def test_with_an_attribute_or_space_it_still_fails(self):
        self.assertEqual(len(nav.one_line_folds("x.md", '<details open> <summary class="s">x</summary>\n')), 1)

    def test_summary_on_its_own_line_passes(self):
        self.assertEqual(nav.one_line_folds("x.md", "<details>\n<summary>Full numbers: 9 rows</summary>\n\n</details>\n"), [])

    def test_an_example_in_a_fence_passes(self):
        self.assertEqual(nav.one_line_folds("x.md", "```html\n<details><summary>x</summary>\n```\n"), [])


class Headings(unittest.TestCase):
    SRC = "# T\n\n## One\n\ntext\n\n## Two `code_name`, [link](a.md)\n\n```md\n## not a heading\n```\n"

    def test_every_heading_built_passes(self):
        body = '<h1 id="t">T</h1><h2 id="one">One</h2><p>text</p><h2 id="two-code_name-link">Two</h2>'
        self.assertEqual(nav.missing_h2("x.md", self.SRC, body), [])

    def test_a_swallowed_heading_fails(self):
        """A fold left open turns the rest of the page into raw HTML: its headings get no id."""
        body = '<h1 id="t">T</h1><h2 id="one">One</h2><details><summary>x</summary>## Two'
        bad = nav.missing_h2("x.md", self.SRC, body)
        self.assertTrue(any("2 `## ` headings in the source, 1 in the built page" in b for b in bad))
        self.assertTrue(any("'Two code_name, link'" in b for b in bad))


if __name__ == "__main__":
    unittest.main()
