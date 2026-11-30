"""Tests for tools/toolchain.sh, offline: fake assets are served from a local directory through
GX_TOOLS_URL_BASE, into a throwaway cache (GX_TOOLS) and a throwaway checkout holding a copy of
the script and its own manifest.

    python3 -m unittest tools/static/test_toolchain.py
"""
import hashlib, io, os, shutil, subprocess, tarfile, tempfile, unittest

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
SCRIPT = os.path.join(ROOT, "tools", "toolchain.sh")
# (manifest key, python-build-standalone, Node, bazelisk) names of each architecture.
ARCHES = (("x86_64", "x86_64", "x64", "amd64"), ("aarch64", "aarch64", "arm64", "arm64"))


def tarball(top, name, text):
    """A .tar.gz holding one executable, top/bin/name, that prints text."""
    buf = io.BytesIO()
    with tarfile.open(fileobj=buf, mode="w:gz") as tar:
        body = f"#!/bin/sh\necho '{text}'\n".encode()
        info = tarfile.TarInfo(f"{top}/bin/{name}")
        info.size, info.mode = len(body), 0o755
        tar.addfile(info, io.BytesIO(body))
    return buf.getvalue()


class Toolchain(unittest.TestCase):
    def setUp(self):
        os.makedirs(os.path.join(ROOT, ".spike"), exist_ok=True)
        self.d = tempfile.mkdtemp(prefix="toolchain-test-", dir=os.path.join(ROOT, ".spike"))
        self.addCleanup(shutil.rmtree, self.d, True)
        self.served = os.path.join(self.d, "served")
        self.cache = os.path.join(self.d, "cache")
        self.repo = os.path.join(self.d, "repo")
        os.makedirs(self.served)
        os.makedirs(os.path.join(self.repo, "tools"))
        shutil.copy(SCRIPT, os.path.join(self.repo, "tools", "toolchain.sh"))
        self.sums = {}
        for key, py, node, bz in ARCHES:
            assets = {
                "python": (f"cpython-3.12.0+1-{py}-unknown-linux-gnu-install_only.tar.gz", tarball("python", "python3", "Python 3.12.0")),
                "node": (f"node-v24.0.0-linux-{node}.tar.gz", tarball(f"node-v24.0.0-linux-{node}", "node", "v24.0.0")),
                "bazelisk": (f"bazelisk-linux-{bz}", b"#!/bin/sh\necho bazelisk\n"),
            }
            for tool, (name, data) in assets.items():
                with open(os.path.join(self.served, name), "wb") as f:
                    f.write(data)
                self.sums[tool, key] = hashlib.sha256(data).hexdigest()
        self.manifest()

    def manifest(self, py_version="3.12.0", py_sum=None):
        """Writes the throwaway checkout's tools/toolchain.toml; py_sum replaces Python's sha256."""
        def sums(tool):
            return "".join(f'sha256_{key} = "{py_sum if tool == "python" and py_sum else self.sums[tool, key]}"\n'
                           for key, *_ in ARCHES)
        text = (f'[python]\nversion = "{py_version}"\nrelease = "1"\n{sums("python")}\n'
                f'[node]\nversion = "24.0.0"\n{sums("node")}\n'
                f'[bazelisk]\nversion = "v0.0.1"\n{sums("bazelisk")}\n'
                '[valgrind]\nmin = "1.0"\n')
        with open(os.path.join(self.repo, "tools", "toolchain.toml"), "w") as f:
            f.write(text)

    def run_tc(self, verb):
        env = dict(os.environ, GX_TOOLS=self.cache, GX_TOOLS_URL_BASE="file://" + self.served)
        p = subprocess.run(["bash", os.path.join(self.repo, "tools", "toolchain.sh"), verb],
                           env=env, capture_output=True, text=True, timeout=60)
        return p.returncode, p.stdout + p.stderr

    def test_good_asset_installs_once(self):
        rc, out = self.run_tc("fetch")
        self.assertEqual(rc, 0, out)
        self.assertEqual(sorted(os.listdir(self.cache)), ["bazelisk-v0.0.1", "node-24.0.0", "python-3.12.0+1"])
        rc, out = self.run_tc("check")
        self.assertEqual(rc, 0, out)
        shutil.rmtree(self.served)
        rc, out = self.run_tc("fetch")
        self.assertEqual(rc, 0, out)
        self.assertNotIn("fetching", out)

    def test_wrong_checksum_fails_and_leaves_nothing(self):
        self.manifest(py_sum="0" * 64)
        rc, out = self.run_tc("fetch")
        self.assertNotEqual(rc, 0, out)
        self.assertIn("want " + "0" * 64, out)
        self.assertEqual(os.listdir(self.cache), [])
        self.assertFalse(os.path.lexists(os.path.join(self.repo, ".bin", "python")))

    def test_check_names_want_and_have(self):
        rc, out = self.run_tc("fetch")
        self.assertEqual(rc, 0, out)
        self.manifest(py_version="3.12.7")
        rc, out = self.run_tc("check")
        self.assertEqual(rc, 1, out)
        self.assertEqual(out.strip(), "toolchain: python3 want 3.12.7, have Python 3.12.0")


if __name__ == "__main__":
    unittest.main()
