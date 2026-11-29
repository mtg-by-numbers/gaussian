"""The demo image's files stay consistent with the repository (no Docker needed).

    python3 -m unittest tools/docker/test_image.py     # a tools/gate.sh step

Checks deploy/docker/{Dockerfile,compose.yaml,entrypoint.sh,.env.example} and
.github/workflows/image.yml against the sources they name: the server binary and
every flag the image passes it exist in gx-web's argument parser, the port is one
number everywhere, the toolchain pin matches rust-toolchain.toml, the compose port
binding is loopback, every COPY source exists, the base images are pinned by
digest, the client commit matches tools/spike/pins.toml. A failure names the file
and line.
"""

import os
import re
import unittest

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
DOCKERFILE = "deploy/docker/Dockerfile"
COMPOSE = "deploy/docker/compose.yaml"
ENTRY = "deploy/docker/entrypoint.sh"
ENV = "deploy/docker/.env.example"
WORKFLOW = ".github/workflows/image.yml"
PARSER = "crates/gx-web/src/bin/gx-web.rs"
SERVE = "crates/gx-web/src/serve.rs"
PORT = "8080"


def read(rel):
    with open(os.path.join(ROOT, rel), encoding="utf-8") as f:
        return f.read()


def lines(rel):
    """(line number, text) of each non-comment line, continuations joined onto their first line."""
    out, buf, first = [], "", 0
    for n, raw in enumerate(read(rel).splitlines(), 1):
        if not buf and (not raw.strip() or raw.lstrip().startswith("#")):
            continue
        if not buf:
            first = n
        if raw.rstrip().endswith("\\"):
            buf += raw.rstrip()[:-1] + " "
            continue
        out.append((first, buf + raw))
        buf = ""
    return out


def find(rel, pattern):
    """First (line, match) of `pattern` in the file's logical lines, or fail naming the file."""
    for n, text in lines(rel):
        m = re.search(pattern, text)
        if m:
            return n, m
    raise AssertionError(f"{rel}: no line matches {pattern!r}")


def parser_flags():
    return set(re.findall(r'"(--[a-z-]+)"\s*=>', read(PARSER)))


def pins_gorge():
    m = re.search(r'^\[gorge\]\s*\nsha = "([0-9a-f]{40})"', read("tools/spike/pins.toml"), re.M)
    assert m, "tools/spike/pins.toml: no [gorge] sha"
    return m.group(1)


class ImageFiles(unittest.TestCase):
    def test_binary_and_flags_exist_in_the_parser(self):
        cmd_line, m = find(DOCKERFILE, r"^CMD\s+(\[.*\])")
        words = re.findall(r'"([^"]*)"', m.group(1))
        self.assertEqual(words[0], "gx-web", f"{DOCKERFILE}:{cmd_line}: CMD runs {words[0]}, expected gx-web")
        bins = re.findall(r'^\[\[bin\]\]\s*\nname = "([^"]+)"', read("crates/gx-web/Cargo.toml"), re.M)
        self.assertIn("gx-web", bins, "crates/gx-web/Cargo.toml: no [[bin]] gx-web")
        known = parser_flags()
        self.assertTrue(known, f"{PARSER}: no flags found")
        checked = [(DOCKERFILE, cmd_line, " ".join(words))]
        checked += [(ENTRY, n, t) for n, t in lines(ENTRY) if "set --" in t]
        for rel, n, text in checked:
            for flag in re.findall(r"(?<![\w-])(--[a-z-]+)", text):
                self.assertIn(flag, known, f"{rel}:{n}: {flag} is not an argument of {PARSER}")

    def test_the_port_is_one_number(self):
        n, m = find(DOCKERFILE, r'^CMD.*"--listen",\s*"([^"]+)"')
        self.assertTrue(m.group(1).endswith(":" + PORT), f"{DOCKERFILE}:{n}: --listen {m.group(1)} is not on :{PORT}")
        n, m = find(DOCKERFILE, r"^EXPOSE\s+(\d+)")
        self.assertEqual(m.group(1), PORT, f"{DOCKERFILE}:{n}: EXPOSE {m.group(1)}, expected {PORT}")
        n, m = find(DOCKERFILE, r"127\.0\.0\.1:(\d+)(/\S*)")
        self.assertEqual(m.group(1), PORT, f"{DOCKERFILE}:{n}: the healthcheck probes :{m.group(1)}, expected {PORT}")
        leaf = m.group(2).rstrip("/").split("/")[-1]
        self.assertTrue(f'["{leaf}"]' in read(SERVE) and m.group(2).startswith("/api/"),
                        f"{DOCKERFILE}:{n}: healthcheck route {m.group(2)} is not a route of {SERVE}")
        n, m = find(ENTRY, r"sed -u")
        self.assertIn(f":{PORT}/", m.string, f"{ENTRY}:{n}: the join-line rewrite does not name :{PORT}")

    def test_compose_publishes_on_loopback_only(self):
        n, m = find(COMPOSE, r'^\s*-\s*"([^"]*:[^"]*)"\s*$')
        spec = m.group(1)
        self.assertTrue(spec.startswith("127.0.0.1:"), f"{COMPOSE}:{n}: port binding {spec} is not loopback only")
        self.assertTrue(spec.endswith(":" + PORT), f"{COMPOSE}:{n}: port binding {spec} does not target container port {PORT}")
        for n, t in lines(COMPOSE):
            self.assertNotRegex(t, r"0\.0\.0\.0", f"{COMPOSE}:{n}: binds every address")

    def test_toolchain_pin_matches(self):
        want = re.search(r'channel = "([^"]+)"', read("rust-toolchain.toml")).group(1)
        n, m = find(DOCKERFILE, r"^ARG RUST_IMAGE=rust:([\d.]+)-")
        self.assertEqual(m.group(1), want, f"{DOCKERFILE}:{n}: Rust {m.group(1)} but rust-toolchain.toml pins {want}")
        n, m = find(DOCKERFILE, r"RUSTUP_TOOLCHAIN=([\d.]+)")
        self.assertEqual(m.group(1), want, f"{DOCKERFILE}:{n}: RUSTUP_TOOLCHAIN {m.group(1)} but rust-toolchain.toml pins {want}")
        n, m = find(DOCKERFILE, r"cargo build (.*)")
        self.assertIn("--release", m.group(1), f"{DOCKERFILE}:{n}: not the release profile")
        self.assertIn("--locked", m.group(1), f"{DOCKERFILE}:{n}: cargo build without --locked")

    def test_every_copy_source_exists(self):
        seen = 0
        for n, t in lines(DOCKERFILE):
            m = re.match(r"COPY\s+(.*)", t)
            if not m or "--from=" in m.group(1):
                continue
            parts = [p for p in m.group(1).split() if not p.startswith("--")]
            for src in parts[:-1]:
                seen += 1
                self.assertTrue(os.path.exists(os.path.join(ROOT, src)), f"{DOCKERFILE}:{n}: COPY source {src} does not exist")
        self.assertGreater(seen, 5, f"{DOCKERFILE}: found only {seen} COPY sources")

    def test_base_images_are_pinned_by_digest(self):
        for n, t in lines(DOCKERFILE):
            if re.match(r"ARG (RUST|NODE|BASE)_IMAGE=", t):
                self.assertRegex(t.strip(), r"@sha256:[0-9a-f]{64}$", f"{DOCKERFILE}:{n}: base image is not pinned by digest")
            m = re.match(r"FROM\s+(\S+)", t)
            if m:
                self.assertTrue(m.group(1).startswith("${"), f"{DOCKERFILE}:{n}: FROM {m.group(1)} is not a pinned ARG")

    def test_the_client_commit_is_the_pinned_one(self):
        want = pins_gorge()
        n, m = find(DOCKERFILE, r"^ARG GORGE_REF=([0-9a-f]+)")
        self.assertEqual(m.group(1), want, f"{DOCKERFILE}:{n}: GORGE_REF is not tools/spike/pins.toml's [gorge] sha")
        n, m = find(COMPOSE, r"GORGE_REF[:=-]+.*?([0-9a-f]{40})")
        self.assertEqual(m.group(1), want, f"{COMPOSE}:{n}: GORGE_REF default is not the pinned sha")
        for n, t in enumerate(read(ENV).splitlines(), 1):
            m = re.match(r"#?GORGE_REF=([0-9a-f]{40})", t)
            if m:
                self.assertEqual(m.group(1), want, f"{ENV}:{n}: GORGE_REF default is not the pinned sha")
                break
        else:
            self.fail(f"{ENV}: no GORGE_REF line")

    def test_the_card_fetch_is_the_repositorys(self):
        for src in ("tools/cards/fetch.sh", "crates/gx-front/src/ogram.rs", "tools/spike/pins.toml"):
            find(DOCKERFILE, r"^COPY\s+(?:\S+\s+)?" + re.escape(src))
        n, m = find(ENTRY, r'"\$root/(tools/cards/fetch\.sh)"')
        self.assertTrue(os.access(os.path.join(ROOT, m.group(1)), os.X_OK), f"{ENTRY}:{n}: {m.group(1)} is not executable")
        self.assertTrue(os.access(os.path.join(ROOT, ENTRY), os.X_OK), f"{ENTRY}: not executable")
        self.assertNotRegex(read(DOCKERFILE), r"(?m)^COPY\s+\.cards", f"{DOCKERFILE}: copies card data")

    def test_compose_variables_are_read_by_the_entrypoint(self):
        entry = read(ENTRY)
        for n, t in lines(COMPOSE):
            m = re.match(r"\s*(GX_[A-Z]+):", t)
            if m:
                self.assertIn(m.group(1), entry, f"{COMPOSE}:{n}: {m.group(1)} is never read by {ENTRY}")

    def test_the_workflow_is_a_separate_unrequired_job(self):
        wf = read(WORKFLOW)
        # A hosted runner: the gate's self-hosted runners carry no Docker daemon.
        n, m = find(WORKFLOW, r"runs-on:\s*(\S.*)")
        self.assertEqual(m.group(1).strip(), "ubuntu-latest", f"{WORKFLOW}:{n}: the image builds on a hosted runner")
        self.assertRegex(wf, r"permissions:\s*\n\s+contents: read\s*\n\s+packages: write", f"{WORKFLOW}: permissions")
        for n, t in lines(WORKFLOW):
            m = re.search(r"uses:\s*(\S+)", t)
            if m:
                self.assertRegex(m.group(1), r"@[0-9a-f]{40}$", f"{WORKFLOW}:{n}: {m.group(1)} is not pinned by commit sha")
        self.assertRegex(wf, r"(?m)^name: image$", f"{WORKFLOW}: the workflow must be its own, named image")
        for tag in (":main", "GITHUB_SHA::7", ":latest"):
            self.assertIn(tag, wf, f"{WORKFLOW}: missing tag {tag}")

    def test_the_build_context_leaves_out_card_data(self):
        ignore = read(".dockerignore")
        for need in (".cards", ".git", "target", "deploy/docker/.env"):
            self.assertIn(need, ignore, f".dockerignore: does not exclude {need}")


if __name__ == "__main__":
    unittest.main()
