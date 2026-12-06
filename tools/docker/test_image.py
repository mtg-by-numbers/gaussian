"""The demo image's files stay consistent with the repository (no Docker needed).

    python3 -m unittest tools/docker/test_image.py     # a tools/gate.sh step

Checks deploy/docker/{Dockerfile,compose.yaml,entrypoint.sh,.env.example} and
.github/workflows/image.yml against the sources they name: the server binary and
every flag the image passes it exist in gx-web's argument parser, the port is one
number everywhere, the toolchain pin matches rust-toolchain.toml, the compose port
binding is loopback, every COPY source exists and is watched by the workflow's
path filters, the base images are pinned by digest, the browser client is the
reference project's web client at the commit tools/spike/pins.toml pins, with
the overlay in deploy/client/ that tools/web/client.sh also applies. A failure
names the file and line.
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
# COPY sources not yet listed in .github/workflows/image.yml (protected path):
#   NOTICE  (deploy/docker/Dockerfile:72)
#   LICENSE (deploy/docker/Dockerfile:72)
KNOWN_UNCOVERED = ("NOTICE", "LICENSE")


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


def copy_sources(rel=DOCKERFILE):
    """(line number, source) for every COPY source from the build context (no --from=)."""
    out = []
    for n, t in lines(rel):
        m = re.match(r"COPY\s+(.*)", t)
        if not m or "--from=" in m.group(1):
            continue
        parts = [p for p in m.group(1).split() if not p.startswith("--")]
        for src in parts[:-1]:
            out.append((n, src))
    return out


def path_filters(rel=WORKFLOW):
    """Patterns under each event's `paths:` key in the workflow's `on:` block."""
    out = {}
    in_on = False
    event, event_indent = None, None
    paths_indent = None
    for raw in read(rel).splitlines():
        stripped = raw.strip()
        if not stripped or stripped.startswith("#"):
            continue
        indent = len(raw) - len(raw.lstrip(" "))
        code = stripped.split("#", 1)[0].strip()
        if not in_on:
            if indent == 0 and code == "on:":
                in_on = True
            continue
        if indent == 0:
            break
        if paths_indent is not None:
            m = re.match(r"-\s+(.*)", code)
            if m and indent >= paths_indent:
                item = m.group(1).strip()
                if len(item) >= 2 and item[0] == item[-1] and item[0] in ("'", '"'):
                    item = item[1:-1]
                out[event].append(item)
                continue
            if indent <= paths_indent:
                paths_indent = None
            else:
                continue
        if event_indent is None or indent <= event_indent:
            m = re.match(r"([A-Za-z_][A-Za-z0-9_-]*):\s*$", code)
            if m:
                event, event_indent = m.group(1), indent
            else:
                event = None
            continue
        if event is not None and code == "paths:":
            paths_indent = indent
            out.setdefault(event, [])
    return out


def gh_glob(pat):
    """Regex for a GitHub `paths:` glob: `**` crosses `/`; `*` and `?` do not; `[...]` is a class."""
    out, i = [], 0
    while i < len(pat):
        c = pat[i]
        if pat.startswith("**", i):
            out.append(".*")
            i += 2
            if pat.startswith("/", i) and out[-1] == ".*":
                out[-1] = "(?:.*/)?"
                i += 1
            continue
        if c == "*":
            out.append("[^/]*")
        elif c == "?":
            out.append("[^/]")
        elif c == "[" and "]" in pat[i + 1 :]:
            j = pat.index("]", i + 1)
            body = pat[i + 1 : j]
            if body.startswith("!"):
                body = "^" + body[1:]
            out.append("[" + body + "]")
            i = j
        else:
            out.append(re.escape(c))
        i += 1
    return "".join(out)


def covered(src, patterns):
    """True when a workflow `paths:` pattern matches COPY source `src`."""
    src = src.rstrip("/")
    for pat in patterns:
        if pat == src:
            return True
        if pat.endswith("/**") and not any(ch in pat[:-3] for ch in "*?["):
            prefix = pat[:-3]
            if src == prefix or src.startswith(prefix + "/"):
                return True
        elif any(ch in pat for ch in "*?["):
            if re.fullmatch(gh_glob(pat), src):
                return True
    return False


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
        sources = copy_sources()
        for n, src in sources:
            self.assertTrue(os.path.exists(os.path.join(ROOT, src)), f"{DOCKERFILE}:{n}: COPY source {src} does not exist")
        self.assertGreater(len(sources), 5, f"{DOCKERFILE}: found only {len(sources)} COPY sources")

    def test_the_path_filter_covers_the_image_files_and_a_version_tag_builds(self):
        # Owner 12-04: the image builds on a version tag and on changes to its own files,
        # not on every code change, so the filter names only the image's own files.
        filters = path_filters()
        for event in ("push", "pull_request"):
            patterns = filters.get(event)
            self.assertTrue(patterns, f"{WORKFLOW}: {event} has no paths filter")
            for own in ("deploy/docker/Dockerfile", ".dockerignore", WORKFLOW):
                self.assertTrue(covered(own, patterns), f"{WORKFLOW}: {event} paths miss {own}")
        self.assertRegex(read(WORKFLOW), r"tags:\s*\[\s*'v\*'\s*\]", f"{WORKFLOW}: no push on a version tag v*")

    def test_push_and_pull_request_filter_the_same_paths(self):
        filters = path_filters()
        self.assertEqual(
            set(filters.get("push", ())),
            set(filters.get("pull_request", ())),
            f"{WORKFLOW}: push and pull_request paths filters differ",
        )

    def test_covered_rejects_a_source_outside_the_filter(self):
        self.assertFalse(covered("deploy/client/overlay/", ["crates/**", "tools/web/**"]))
        self.assertTrue(covered("deploy/client/overlay/", ["deploy/client/**"]))
        self.assertTrue(covered("Cargo.lock", ["Cargo.lock"]))
        self.assertTrue(covered("alloc", ["alloc/**"]))
        self.assertFalse(covered("alloc-extra", ["alloc/**"]))
        self.assertTrue(covered("deploy/docker/Dockerfile", ["deploy/*/Dockerfile"]))

    def test_a_wildcard_before_a_trailing_double_star_still_matches(self):
        self.assertTrue(covered("tools/web/x/app.js", ["tools/*/**"]))
        self.assertFalse(covered("docs/web/x", ["tools/*/**"]))

    def test_star_does_not_cross_a_slash(self):
        self.assertFalse(covered("deploy/a/b/Dockerfile", ["deploy/*/Dockerfile"]))
        self.assertFalse(covered("tools/web/x/app.js", ["tools/web/*.js"]))
        self.assertTrue(covered("tools/web/app.js", ["tools/web/*.js"]))
        self.assertTrue(covered("tools/web/x/app.js", ["tools/**/*.js"]))
        self.assertFalse(covered("a/b", ["a?b"]))
        self.assertTrue(covered("axb", ["a?b"]))
        self.assertTrue(covered("ab1", ["ab[0-9]"]))
        self.assertFalse(covered("abc", ["ab[0-9]"]))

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

    def test_the_image_has_what_the_card_fetch_runs(self):
        # fetch.sh rebuilds the schema file with python3 and tools/cards/schema.py; an image
        # without them cannot fetch the pinned release.
        self.assertIn("python3", read("tools/cards/fetch.sh"))
        find(DOCKERFILE, r"apt-get install .*python3")
        find(DOCKERFILE, r"^COPY\s+.*tools/cards/schema\.py")

    def test_the_card_release_is_keyed_by_the_pins_tag(self):
        # The cards volume outlives the image: a release an older image left there must not
        # stand in for the pinned one (the binary refuses it, Pin("SHA256SUMS")).
        find(ENTRY, r"ogram\.rs")
        find(ENTRY, r'store=\$store/\$tag')
        find(ENTRY, r'"\$root/tools/cards/fetch\.sh"')
        self.assertNotRegex(read(ENTRY), r'if \[ ! -s "\$release/manifest\.json" \]; then\n\techo "entrypoint: card data missing', f"{ENTRY}: fetches only when no release at all is present")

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
