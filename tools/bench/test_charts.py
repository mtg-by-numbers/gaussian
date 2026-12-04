"""Tests for tools/bench/charts.py `trend`, `delta_bars` and `engine_bars`: labels, colours and the view box.

  python3 -m unittest tools/bench/test_charts.py

The page check compares each chart with the code that drew it, so it cannot see a chart that
is wrong the same way every time; these read the drawn SVG instead.
"""
import os
import re
import sys
import unittest
import xml.etree.ElementTree as ET

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import charts  # noqa: E402

NS = "{http://www.w3.org/2000/svg}"
SIZE = {"gxt": 13, "gxn": 12, "gxv": 12, "gxm": 11, "gxa": 10.5}  # px, from charts.STYLE
EM = 0.6  # the width of a character, in em, as the chart itself assumes


def parse(svg):
    return ET.fromstring(svg)


def view_box(root):
    return [float(v) for v in root.get("viewBox").split()]


def text_of(el):
    return "".join(el.itertext())


def x_extent(el):
    """(left, right) of a <text>: its anchor and an estimate of its width."""
    size = SIZE[el.get("class")]
    w = EM * size * len(text_of(el))
    x = float(el.get("x"))
    anchor = el.get("text-anchor", "start")
    if anchor == "middle":
        return x - w / 2, x + w / 2
    if anchor == "end":
        return x - w, x
    return x, x + w


def tick_labels(root):
    """The x-axis labels: the middle-anchored axis texts, in document order."""
    return [t for t in root.iter(NS + "text") if t.get("class") == "gxa" and t.get("text-anchor") == "middle"]


class Trend(unittest.TestCase):
    def test_a_zero_label_is_drawn(self):
        root = parse(charts.trend("t", "u", [0, 4, 16, 64], {"gaussian": [1, 2, 3, 4]}))
        self.assertEqual([text_of(t) for t in tick_labels(root)], ["0", "4", "16", "64"])

    def test_an_empty_label_is_not_drawn(self):
        root = parse(charts.trend("t", "u", ["a", "", "c"], {"gaussian": [1, 2, 3]}))
        self.assertEqual([text_of(t) for t in tick_labels(root)], ["a", "c"])

    def test_labels_closer_than_the_spacing_rule_are_thinned(self):
        labels = [f"p{i}" for i in range(12)]
        root = parse(charts.trend("t", "u", labels, {"gaussian": list(range(1, 13))}))
        xs = [float(t.get("x")) for t in tick_labels(root)]
        self.assertGreater(len(xs), 1)
        self.assertLess(len(xs), 12)
        self.assertTrue(all(b - a >= 62 for a, b in zip(xs, xs[1:])), xs)
        self.assertEqual(text_of(tick_labels(root)[-1]), "p11")  # the newest stays

    def test_tick_labels_are_written_left_to_right(self):
        root = parse(charts.trend("t", "u", [0, 4, 16, 64], {"gaussian": [1, 2, 3, 4]}))
        xs = [float(t.get("x")) for t in tick_labels(root)]
        self.assertEqual(xs, sorted(xs))

    def test_a_series_takes_the_colour_of_its_first_word(self):
        series = {"dirac fork": [1, 2, 3], "dirac every decision posed": [2, 3, 4],
                  "gaussian mark": [3, 4, 5], "gaussian fork": [4, 5, 6]}
        root = parse(charts.trend("t", "u", ["a", "b", "c"], series))
        paths = [p for p in root.iter(NS + "path") if p.get("fill") == "none"]
        stroke = [p.get("stroke") for p in paths]
        dash = [p.get("stroke-dasharray") for p in paths]
        self.assertEqual(stroke, [charts.ENGINES["dirac"]] * 2 + [charts.ENGINES["gaussian"]] * 2)
        # one engine, two series: told apart by dash; two engines: never the same colour
        self.assertNotEqual(dash[0], dash[1])
        self.assertNotEqual(dash[2], dash[3])
        self.assertNotEqual(stroke[0], stroke[2])

    def test_a_series_naming_no_engine_keeps_gaussians_colour(self):
        root = parse(charts.trend("t", "u", ["a", "b"], {"follows": [1, 2], "partial": [2, 3]}))
        paths = [p for p in root.iter(NS + "path") if p.get("fill") == "none"]
        self.assertEqual({p.get("stroke") for p in paths}, {charts.ENGINES["gaussian"]})
        self.assertNotEqual(paths[0].get("stroke-dasharray"), paths[1].get("stroke-dasharray"))

    def test_everything_is_inside_the_view_box_for_a_long_end_label(self):
        name = "dirac " + "x" * 34  # 40 characters
        self.assertEqual(len(name), 40)
        root = parse(charts.trend("t", "u", ["a", "b", "c"], {name: [1000, 2000, 3000], "gaussian": [1, 2, 3]}))
        x0, y0, w, h = view_box(root)
        for t in root.iter(NS + "text"):
            lo, hi = x_extent(t)
            self.assertGreaterEqual(lo, x0, text_of(t))
            self.assertLessEqual(hi, x0 + w, text_of(t))
            self.assertLessEqual(float(t.get("y")), y0 + h)
        for c in root.iter(NS + "circle"):
            self.assertTrue(x0 <= float(c.get("cx")) - 4 and float(c.get("cx")) + 4 <= x0 + w)
        for p in root.iter(NS + "path"):
            for x, y in re.findall(r"(-?[\d.]+),(-?[\d.]+)", p.get("d")):
                self.assertTrue(x0 <= float(x) <= x0 + w and y0 <= float(y) <= y0 + h)

    def test_the_margin_stays_at_its_floor_for_short_labels(self):
        root = parse(charts.trend("t", "u", ["a", "b"], {"gaussian": [1, 2]}))
        self.assertEqual(view_box(root)[2], 64 + 470 + 150)


class EngineBars(unittest.TestCase):
    """`engine_bars`: the ratio beside a value, and a single series that prints its value alone."""

    def svg(self, rows, **kw):
        return parse(charts.engine_bars("Where transition spends its instructions", "percent of the row", rows, **kw))

    def values(self, root):
        return [text_of(t) for t in root.iter(NS + "text") if t.get("class") == "gxv"]

    def test_a_ratio_to_the_best_is_printed_by_default(self):
        root = self.svg([("a", 20.0), ("b", 6.0)])
        self.assertEqual(self.values(root), ["20  3.3x", "6  best"])

    def test_ratios_off_prints_the_value_alone(self):
        root = self.svg([("a", 20.0), ("b", 6.0)], ratios=False)
        self.assertEqual(self.values(root), ["20", "6"])

    def test_a_single_series_is_one_colour(self):
        root = self.svg([("a", 20.0), ("b", 6.0)], ratios=False)
        fills = {p.get("fill") for p in root.iter(NS + "path")}
        self.assertEqual(fills, {charts.ENGINES["gaussian"]})

    def test_engines_keep_their_own_colours(self):
        root = parse(charts.engine_bars("t", "u", [("gaussian", 20.0), ("dirac", 6.0)]))
        fills = [p.get("fill") for p in root.iter(NS + "path")]
        self.assertEqual(fills, [charts.ENGINES["gaussian"], charts.ENGINES["dirac"]])

    def test_ten_row_labels_are_drawn_and_stay_inside_the_view_box(self):
        rows = [(f"symbol_{i}", 20.0 - i) for i in range(10)]
        root = self.svg(rows, ratios=False)
        labels = {text_of(t) for t in root.iter(NS + "text") if t.get("class") == "gxn"}
        self.assertEqual(labels, {lab for lab, _ in rows})
        x0, y0, w, h = view_box(root)
        for t in root.iter(NS + "text"):
            lo, hi = x_extent(t)
            self.assertGreaterEqual(lo, x0, text_of(t))
            self.assertLessEqual(hi, x0 + w, text_of(t))
            self.assertLessEqual(float(t.get("y")), y0 + h)
        bars = [re.match(r"M([\d.]+),([\d.]+)h([\d.]+)", p.get("d")) for p in root.iter(NS + "path")]
        self.assertEqual(len(bars), len(rows))
        for b in bars:
            self.assertTrue(x0 <= float(b.group(1)) and float(b.group(1)) + float(b.group(3)) <= x0 + w)
            self.assertTrue(y0 <= float(b.group(2)) and float(b.group(2)) <= y0 + h)


class DeltaBars(unittest.TestCase):
    """`delta_bars`: a change is drawn away from a zero line, and never by colour alone."""

    def svg(self, rows):
        return parse(charts.delta_bars("Moved since the previous baseline", rows))

    def bars(self, root):
        """(direction, the x its bar starts at, its width) of every bar, read from the path's M and h."""
        fills = {charts.WORSE: "worse", charts.BETTER: "better"}
        out = []
        for p in root.iter(NS + "path"):
            if p.get("fill") not in fills:
                continue
            d = p.get("d")
            start = float(re.match(r"M([-\d.]+)", d).group(1))
            out.append((fills[p.get("fill")], start, float(re.search(r"h(-?[\d.]+)", d).group(1))))
        return out

    def zero_x(self, root):
        lines = [ln for ln in root.iter(NS + "line") if ln.get("class") == "gxb"]
        self.assertEqual(len(lines), 1)
        return float(lines[0].get("x1"))

    def test_a_positive_bar_goes_right_and_a_negative_one_left(self):
        root = self.svg([("search_mark@4", -29.8), ("derive_full@8", 2.5)])
        zero = self.zero_x(root)
        bars = self.bars(root)
        self.assertEqual([b[0] for b in bars], ["better", "worse"])
        for _, start, _ in bars:
            self.assertEqual(start, zero)                         # every bar starts on the zero line
        self.assertLess(bars[0][2], 0)                            # the drop grows leftwards
        self.assertGreater(bars[1][2], 0)                         # the rise grows rightwards
        self.assertGreater(abs(bars[0][2]), bars[1][2])           # 29.8% is the longer bar of the two

    def test_the_zero_line_sits_under_its_tick(self):
        root = self.svg([("a", -10.0), ("b", 20.0)])
        zero = self.zero_x(root)
        ticks = [t for t in tick_labels(root) if text_of(t) == "0"]
        self.assertEqual(len(ticks), 1)
        self.assertAlmostEqual(float(ticks[0].get("x")), zero)

    def test_values_print_their_sign_and_one_decimal(self):
        root = self.svg([("a", -12.34), ("b", 4.5)])
        texts = {text_of(t) for t in root.iter(NS + "text") if t.get("class") == "gxv"}
        self.assertEqual(texts, {"-12.3%", "+4.5%"})

    def test_both_directions_have_their_own_colour_but_no_engine_colour(self):
        self.assertNotEqual(charts.WORSE, charts.BETTER)
        self.assertNotIn(charts.WORSE, charts.ENGINES.values())
        self.assertNotIn(charts.BETTER, charts.ENGINES.values())
        root = self.svg([("a", -10.0), ("b", 20.0)])
        self.assertEqual({b[0] for b in self.bars(root)}, {"worse", "better"})

    def test_every_label_and_value_is_inside_the_view_box(self):
        rows = [("search_sim_d32_fork_autopay@4", -12.7), ("derive_dirty1@8", 25.4)]
        root = self.svg(rows)
        x0, y0, w, h = view_box(root)
        for t in root.iter(NS + "text"):
            lo, hi = x_extent(t)
            self.assertGreaterEqual(lo, x0, text_of(t))
            self.assertLessEqual(hi, x0 + w, text_of(t))
            self.assertLessEqual(float(t.get("y")), y0 + h)
        labels = {text_of(t) for t in root.iter(NS + "text") if t.get("class") == "gxn"}
        self.assertTrue({lab for lab, _ in rows} <= labels)
        zero = self.zero_x(root)
        for _, start, wid in self.bars(root):
            self.assertTrue(x0 <= start and start + wid <= x0 + w)

    def test_no_row_draws_no_bar_but_still_makes_an_svg(self):
        root = parse(charts.delta_bars("Moved since the previous baseline", []))
        self.assertEqual([p for p in root.iter(NS + "path")], [])
        self.assertEqual(len(root.get("viewBox").split()), 4)


if __name__ == "__main__":
    unittest.main()
