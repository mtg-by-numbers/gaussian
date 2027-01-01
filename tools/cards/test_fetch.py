"""tools/cards/fetch.sh in a made-up checkout with a made-up release (no card text, no network)."""

import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

FETCH = Path(__file__).resolve().parent / "fetch.sh"
TAG = "faces-oracle-new"
SCHEMA = b"schema\n"

# `curl ... -o OUT URL` serves the file of URL's name, and notes what the destination holds now.
CURL = """#!/bin/sh
while [ $# -gt 1 ]; do [ "$1" = -o ] && out=$2; shift; done
cp "$SERVE/${1##*/}" "$out"
cat "$SEEN/manifest.json" >> "$LOG" 2>/dev/null; echo >> "$LOG"
"""


class FetchTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        sha = hashlib.sha256(SCHEMA).hexdigest()
        self.put("tools/cards/fetch.sh", FETCH.read_bytes())
        self.put("tools/cards/schema.py", "import sys\nopen(sys.argv[sys.argv.index('--out') + 1], 'wb').write(b'schema\\n')\n")
        self.put("tools/spike/pins.toml", '[oracle_grammar]\nurl = "https://github.com/x/y"\nsha = "0"\n')
        self.put(
            "crates/gx-front/src/ogram.rs",
            f'pub const TAG: &str = "{TAG}";\npub const SCHEMA_VERSION: i64 = 200;\n'
            f'pub const SCHEMA_SHA256: &str = "{sha}";\npub const SCHEMA_FILE: &str = "schema-200.json";\n',
        )
        assets = {"manifest.json": json.dumps({"tag": TAG}), "faces.jsonl.gz": "f", "oracle-source.jsonl.gz": "s"}
        sums = "".join(f"{hashlib.sha256(v.encode()).hexdigest()}  {k}\n" for k, v in assets.items())
        for name, body in [*assets.items(), ("SHA256SUMS", sums)]:
            self.put(f"serve/{name}", body)
        self.put("bin/curl", CURL)
        (self.root / "bin/curl").chmod(0o755)

    def put(self, rel, body):
        path = self.root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(body if isinstance(body, bytes) else body.encode())

    def fetch(self, dest):
        env = dict(os.environ, GX_ORACLE_DIR=str(dest), PATH=f"{self.root / 'bin'}:{os.environ['PATH']}",
                   SERVE=str(self.root / "serve"), SEEN=str(dest), LOG=str(self.root / "seen"))
        env.pop("GX_CARD_DATA", None)
        return subprocess.run(["bash", str(self.root / "tools/cards/fetch.sh")], env=env, capture_output=True, text=True)

    def files(self, path):
        return {p.name: p.read_bytes() for p in path.iterdir()}

    def test_refuses_the_directory_of_another_release(self):
        held = {"manifest.json": json.dumps({"tag": "faces-oracle-old"}), "faces.jsonl.gz": "old"}
        for name, holds in [("faces-oracle-old", held), ("cache", held), (TAG, held), ("faces-oracle-older", {}), ("home", {"a": "b"})]:
            dest = self.root / "cache-root" / name
            dest.mkdir(parents=True)
            for f, body in holds.items():
                (dest / f).write_text(body)
            before = self.files(dest)
            run = self.fetch(dest)
            self.assertNotEqual(run.returncode, 0, name)
            self.assertIn("nothing written", run.stderr, name)
            self.assertEqual(self.files(dest), before, name)
            shutil.rmtree(dest)

    def test_writes_beside_and_renames(self):
        dest = self.root / "cache-root" / TAG
        dest.mkdir(parents=True)
        old = json.dumps({"tag": TAG})
        (dest / "manifest.json").write_text(old)
        with open(dest / "manifest.json", "rb") as reader:
            inode = dest.stat().st_ino
            run = self.fetch(dest)
            self.assertEqual(run.returncode, 0, run.stderr)
            self.assertNotEqual(dest.stat().st_ino, inode)
            self.assertEqual(reader.read().decode(), old)
        # During every download the destination still held only what it held before.
        self.assertEqual(set((self.root / "seen").read_text().split("\n")), {old, ""})
        self.assertEqual(
            sorted(self.files(dest)), ["SHA256SUMS", "faces.jsonl.gz", "manifest.json", "oracle-source.jsonl.gz", "schema-200.json"]
        )
        self.assertEqual([p.name for p in dest.parent.iterdir()], [TAG])


if __name__ == "__main__":
    unittest.main()
