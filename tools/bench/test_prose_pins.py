"""Bench-row pins in prose follow docs/bench/history.json (tools/bench/prose_pins.py).

  python3 -m unittest tools/bench/test_prose_pins.py
"""
import os
import sys
import tempfile
import unittest
import unittest.mock

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import manifest  # noqa: E402
import prose_pins as pins  # noqa: E402

BL = [{"commit": "aaaaaaa1111", "rows": {"legal@8": 2300.0, "transition@4": 6768.7, "tree@4": 45088989.1}},
      {"commit": "bbbbbbb2222", "rows": {"legal@8": 2447.0, "transition@4": 6768.7, "tree@4": 45088989.1}}]


def run(text, write=False):
    with tempfile.TemporaryDirectory() as tmp:
        path = os.path.join(tmp, "a.md")
        open(path, "w", encoding="utf-8").write(text)
        with unittest.mock.patch.object(pins, "baselines", return_value=BL), \
                unittest.mock.patch.object(pins, "pages", return_value=[path]), \
                unittest.mock.patch.object(pins, "ROOT", tmp):
            res = pins.scan(write=write)
        return res, open(path, encoding="utf-8").read()


class Pins(unittest.TestCase):
    def test_a_matching_pin_passes_and_counts(self):
        (problems, count), _ = run("<!-- pin legal@8 aaaaaaa -->2,300<!-- /pin --> and <!-- pin transition@4 now -->6,768.7<!-- /pin -->")
        self.assertEqual((problems, count), ([], 2))

    def test_a_wrong_number_is_a_problem_with_the_right_one(self):
        (problems, _), _ = run("x <!-- pin legal@8 aaaaaaa -->2,301<!-- /pin -->")
        self.assertEqual(len(problems), 1)
        self.assertIn("baseline row is 2,300", problems[0])

    def test_a_pin_at_a_commit_is_never_rewritten(self):
        (problems, _), text = run("<!-- pin legal@8 aaaaaaa -->9<!-- /pin -->", write=True)
        self.assertEqual(len(problems), 1)
        self.assertIn("-->9<!--", text)

    def test_a_now_pin_follows_the_newest_baseline(self):
        (problems, _), text = run("<!-- pin legal@8 now -->2,300<!-- /pin -->", write=True)
        self.assertEqual(problems, [])
        self.assertIn("-->2,447<!--", text)

    def test_a_scaled_pin_prints_the_row_in_billions_or_millions_per_unit(self):
        (problems, _), _ = run("<!-- pin tree@4 now G3 -->0.045<!-- /pin --> <!-- pin tree@4 aaaaaaa M2/100 -->0.45<!-- /pin --> "
                               "<!-- pin tree@4 now M1 -->45.1<!-- /pin -->")
        self.assertEqual(problems, [])
        (problems, _), _ = run("<!-- pin tree@4 aaaaaaa G3 -->0.1<!-- /pin -->")
        self.assertIn("baseline row is 0.045", problems[0])

    def test_a_now_pin_that_lags_the_newest_baseline_passes_the_check(self):
        # 12-19: a row landing between a PR's check and its merge must not turn main red; the bot rewrites it
        (problems, count), text = run("<!-- pin legal@8 now -->2,300<!-- /pin -->")
        self.assertEqual((problems, count), ([], 1))
        self.assertIn("-->2,300<!--", text)

    def test_a_now_pin_on_a_row_no_baseline_has_fails(self):
        (problems, _), _ = run("<!-- pin nope@4 now -->1<!-- /pin -->")
        self.assertEqual(len(problems), 1)
        self.assertIn("no baseline", problems[0])

    def test_unknown_row_or_commit_is_a_problem(self):
        (problems, _), _ = run("<!-- pin nope@4 now -->1<!-- /pin --> <!-- pin legal@8 cccccccc -->1<!-- /pin -->")
        self.assertEqual(len(problems), 2)

    def test_the_numbers_check_reads_a_pin_out_of_its_unit(self):
        units = manifest.units("It read <!-- pin legal@8 aaaaaaa -->2,300<!-- /pin --> instructions.\n")
        self.assertEqual(manifest.tokens(units[0][1]), [])

    def test_digits_inside_an_oracle_id_are_not_a_number(self):
        t = "Row legal reads card 4945f03b-ff99-4923-8a1c-0123456789ab here, and 12 instructions."
        self.assertEqual(manifest.tokens(t), [])
        self.assertEqual(len(manifest.tokens("It took 4923 instructions.")), 1)

    def test_the_committed_pages_pass(self):
        self.assertIsNone(pins.check())


if __name__ == "__main__":
    unittest.main()
