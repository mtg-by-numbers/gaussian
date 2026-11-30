"""The demo image's files stay consistent with the repository (no Docker needed).

    python3 -m unittest tools/docker/test_image.py     # a tools/gate.sh step

Checks deploy/docker/{Dockerfile,compose.yaml,entrypoint.sh,.env.example} and
.github/workflows/image.yml against the sources they name: the server binary and
every flag the image passes it exist in gx-web's argument parser, the port is one
number everywhere, the toolchain pin matches rust-toolchain.toml, the compose port
binding is loopback, every COPY source exists, the base images are pinned by
digest, the browser client is the reference project's web client at the commit
tools/spike/pins.toml pins, with the overlay in deploy/client/ that tools/web/client.sh
also applies. A failure names the file and line.
"""

import os
import re
import unittest

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
DOCKERFILE = "deploy/docker/Dockerfile"
COMPOSE = "deploy/docker/compose.yaml"
K8S = "deploy/k8s/gaussian.yaml"
ENTRY = "deploy/docker/entrypoint.sh"
ENV = "deploy/docker/.env.example"
WORKFLOW = ".github/workflows/image.yml"
PARSER = "crates/gx-web/src/bin/gx-web.rs"
SERVE = "crates/gx-web/src/serve.rs"
REFERENCE = "crates/gx-web/src/reference/mod.rs"  # the reference client's routes, tried first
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
        routes = read(SERVE) + read(REFERENCE)
        self.assertTrue(f'["{leaf}"]' in routes and m.group(2).startswith("/api/"),
                        f"{DOCKERFILE}:{n}: healthcheck route {m.group(2)} is not a route of {SERVE} or {REFERENCE}")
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

    def test_the_client_is_the_pinned_reference_client_with_the_overlay(self):
        pins = read("tools/spike/pins.toml")
        want = re.search(r'\[gorge\]\s*\nsha = "([0-9a-f]{40})"', pins).group(1)
        n, m = find(DOCKERFILE, r"^ARG GORGE_REF=([0-9a-f]+)$")
        self.assertEqual(m.group(1), want, f"{DOCKERFILE}:{n}: GORGE_REF {m.group(1)} but tools/spike/pins.toml pins {want}")
        find(DOCKERFILE, r"^ADD https://codeload\.github\.com/\S+/tar\.gz/\$\{GORGE_REF\}")
        find(DOCKERFILE, r"sha256sum -c /src/replaced\.sha256")
        find(DOCKERFILE, r"^COPY deploy/client/overlay/ web/$")
        find(DOCKERFILE, r"npm ci")
        find(DOCKERFILE, r"^COPY --from=client /src/server/gorged/webdist/ /app/web/")
        self.assertFalse(os.path.exists(os.path.join(ROOT, "web")), "web/: the client is not kept in this repository")
        for line in read("deploy/client/replaced.sha256").splitlines():
            rel = line.split()[-1]
            self.assertTrue(os.path.exists(os.path.join(ROOT, "deploy/client/overlay", rel)), f"deploy/client/replaced.sha256: {rel} has no overlay file")
        script = read("tools/web/client.sh")
        for need in ("deploy/client/overlay", "replaced.sha256", "tools/spike/pins.toml"):
            self.assertIn(need, script, f"tools/web/client.sh: does not use {need}")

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

    def test_the_manifest_uses_the_images_port(self):
        k = read(K8S)
        _, m = find(DOCKERFILE, r'^CMD.*"--listen",\s*"[^"]*:(\d+)"')
        self.assertEqual(re.findall(r"containerPort:\s*(\d+)", k), [m.group(1)], f"{K8S}: containerPort is not the Dockerfile's --listen port")
        self.assertRegex(k, r"- 0\.0\.0\.0:" + m.group(1) + r"\b", f"{K8S}: --listen is not the Dockerfile's")

    def test_the_manifest_probes_a_tokenless_route(self):
        paths = set(re.findall(r"path:\s*(/\S+)", read(K8S)))
        self.assertEqual(len(paths), 1, f"{K8S}: the probes use {paths}")
        route = paths.pop()
        self.assertTrue(route.startswith("/api/") and f'["{route.rsplit("/", 1)[-1]}"]' in read(SERVE) + read(REFERENCE),
                        f"{K8S}: probe {route} is not a route of {SERVE} or {REFERENCE}")
        for probe in ("startupProbe", "readinessProbe", "livenessProbe"):
            self.assertIn(probe + ":", read(K8S), f"{K8S}: no {probe}")

    def test_the_manifest_runs_non_root_on_a_read_only_root(self):
        k = read(K8S)
        for need in ("runAsNonRoot: true", "readOnlyRootFilesystem: true", "allowPrivilegeEscalation: false"):
            self.assertIn(need, k, f"{K8S}: missing {need}")
        n, m = find(DOCKERFILE, r"USER (\d+):")
        self.assertIn(f"runAsUser: {m.group(1)}", k, f"{K8S}: runAsUser is not the image's uid {m.group(1)} ({DOCKERFILE}:{n})")
        self.assertNotRegex(k, r"(?m)^\s*(kind: (Ingress|Namespace)|namespace:)", f"{K8S}: no Ingress, namespace or route")


if __name__ == "__main__":
    unittest.main()
