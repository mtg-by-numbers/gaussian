"""Tests for tools/bench/charts.py `trend`: labels, colours and the view box.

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


if __name__ == "__main__":
    unittest.main()
