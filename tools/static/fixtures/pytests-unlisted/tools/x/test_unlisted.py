import unittest


class Unlisted(unittest.TestCase):
    def test_fails(self):
        self.fail("an unlisted test ran")


if __name__ == "__main__":
    unittest.main()
