"""oracle_grammar: Bazel repository rule for the pinned oracle-grammar release.

Reads the single source of truth for release pins directly from
`crates/gx-front/src/ogram.rs` (watched via `repository_ctx.watch`, so a re-pin
refetches without duplicating any hash in Starlark).

Lookup order (first non-empty environment variable wins, never masked by a
later fallback):
  1. `GX_ORACLE_DIR` (`--repo_env=GX_ORACLE_DIR=<abs>`, e.g. from `tools/gate.sh`)
  2. `GX_CARD_DATA` (same cache directory `tools/cards/fetch.sh` writes)
  3. `$HOME/.cache/gaussian/oracle-grammar/<TAG>` (default fetch cache)

Verification:
  Every file hash and manifest/schema pin checked by `ogram::Release::open`
  plus the two gzipped file hashes checked by `Release::lines` (`CHECKED_HASHES`
  and `CHECKED_PINS`) are checked at repository-fetch time. The only pin
  `Release::faces` checks that this rule does not is per-line `face
  schema_version` inside compressed `faces.jsonl.gz`, which is already covered
  by `FACES_SHA256`. A digest or pin mismatch is a hard build error (`fail()`).

Absence and tag filtering:
  When no release is present at the chosen location:
  - If `GX_ORACLE_REQUIRE` is set to anything but empty or `0`, fetch fails
    with `ogram::ABSENT`'s text.
  - Otherwise `@oracle_grammar//:release` is an empty `filegroup` and
    `@oracle_grammar//:defs.bzl` exports `PRESENT = False, MANIFEST = None`.
  Card-data tests declared through `gx_tests(..., card_data = [...])` carry the
  `card-data` tag, so `--test_tag_filters=-card-data` drops them as a
  build-time choice.
"""

# The four release files besides SCHEMA_FILE (which is read from ogram.rs).
PINNED_FILES = (
    "faces.jsonl.gz",
    "oracle-source.jsonl.gz",
    "manifest.json",
    "SHA256SUMS",
)

# File hashes verified by this rule; matches ogram.rs Release::open + Release::lines.
CHECKED_HASHES = (
    "faces.jsonl.gz",
    "manifest.json",
    "oracle-source.jsonl.gz",
    "SCHEMA_FILE",
)

# Metadata/pin checks verified by this rule; matches ogram.rs Release::open.
CHECKED_PINS = (
    "SHA256SUMS",
    "manifest tag",
    "manifest schema_version",
    "manifest faces sha256",
    "manifest source sha256",
    "schema schema_version",
)

def parse_str_const(text, name):
    """Extracts a Rust `pub const NAME: &str = "...";` string literal.

    Handles a literal on the following line and Rust backslash-newline
    continuations. Kept in parity with `tools/build/tests/oracle_pins_test.py`.
    """
    needle = "pub const " + name + ": &str ="
    idx = text.find(needle)
    if idx < 0:
        return None
    rest = text[idx + len(needle):]
    start = rest.find('"')
    if start < 0:
        return None
    tail = rest[start + 1:]
    end = tail.find('"')
    if end < 0:
        return None
    raw = tail[:end]
    parts = raw.split("\\\n")
    out = parts[0]
    for part in parts[1:]:
        out += part.lstrip(" \t")
    return out

def parse_int_const(text, name):
    """Extracts a Rust `pub const NAME: i64 = <int>;` value."""
    needle = "pub const " + name + ": i64 ="
    idx = text.find(needle)
    if idx < 0:
        return None
    rest = text[idx + len(needle):]
    semi = rest.find(";")
    if semi < 0:
        return None
    val = rest[:semi].strip()
    if not val or not val.isdigit():
        return None
    return int(val)

def _require_str(text, name):
    val = parse_str_const(text, name)
    if not val:
        fail("oracle_grammar: cannot parse `pub const {}: &str` from crates/gx-front/src/ogram.rs".format(name))
    return val

def _require_int(text, name):
    val = parse_int_const(text, name)
    if val == None:
        fail("oracle_grammar: cannot parse `pub const {}: i64` from crates/gx-front/src/ogram.rs".format(name))
    return val

def _require_abs(var, val):
    """Fails unless `val` is an absolute directory.

    In a repository rule a relative `repository_ctx.path(...)` resolves against
    the external repository's directory, not the workspace root or the
    caller's cwd, so a relative release directory finds nothing
    (PRESENT = False) or emits broken relative symlinks.
    """
    if val and not val.startswith("/"):
        fail(
            (
                "oracle_grammar: {} must be an absolute path (got {}); a relative path " +
                "resolves against the external repository directory, not the workspace root."
            ).format(var, val),
        )
    return val

def _sums_line(sums_text, filename):
    for line in sums_text.splitlines():
        parts = line.split("  ", 1)
        if len(parts) == 2 and parts[1].strip() == filename:
            return parts[0].strip()
    return None

def _check_sha256(repository_ctx, release_dir, expected_pairs):
    cmd = ["sha256sum"] + [release_dir + "/" + fname for fname, _ in expected_pairs]
    res = repository_ctx.execute(cmd)
    if res.return_code != 0:
        fail("oracle_grammar: sha256sum failed for {}: {}".format(release_dir, res.stderr.strip()))
    lines = [line for line in res.stdout.splitlines() if line.strip()]
    if len(lines) != len(expected_pairs):
        fail("oracle_grammar: sha256sum returned {} lines, expected {}".format(len(lines), len(expected_pairs)))
    for i, (fname, expected) in enumerate(expected_pairs):
        found = lines[i].split(" ")[0].lstrip("\\")
        if found != expected:
            fail("oracle_grammar: SHA-256 mismatch for {}: expected {}, found {}".format(
                fname,
                expected,
                found,
            ))

def _oracle_grammar_impl(repository_ctx):
    ogram_path = repository_ctx.path(repository_ctx.attr._ogram)
    repository_ctx.watch(ogram_path)
    ogram_text = repository_ctx.read(ogram_path)

    tag = _require_str(ogram_text, "TAG")
    faces_sha256 = _require_str(ogram_text, "FACES_SHA256")
    manifest_sha256 = _require_str(ogram_text, "MANIFEST_SHA256")
    source_sha256 = _require_str(ogram_text, "SOURCE_SHA256")
    schema_sha256 = _require_str(ogram_text, "SCHEMA_SHA256")
    schema_file = _require_str(ogram_text, "SCHEMA_FILE")
    schema_version = _require_int(ogram_text, "SCHEMA_VERSION")
    absent_msg = _require_str(ogram_text, "ABSENT")

    env_dir = repository_ctx.getenv("GX_ORACLE_DIR", "")
    card_data = repository_ctx.getenv("GX_CARD_DATA", "")
    home = repository_ctx.getenv("HOME", "")
    # Both are used as release directories as they are read, so a relative one
    # must fail here, before any release file is resolved (the symlinks below
    # and the presence check both resolve them).
    _require_abs("GX_ORACLE_DIR", env_dir)
    _require_abs("GX_CARD_DATA", card_data)
    if env_dir:
        release_dir = env_dir
    elif card_data:
        release_dir = card_data
    elif home:
        release_dir = home + "/.cache/gaussian/oracle-grammar/" + tag
    else:
        release_dir = ""

    all_files = list(PINNED_FILES) + [schema_file]
    existing = []
    missing = []
    if release_dir:
        for fname in all_files:
            fpath = repository_ctx.path(release_dir + "/" + fname)
            if fpath.exists:
                existing.append(fname)
            else:
                missing.append(fname)

    if not existing:
        if release_dir:
            repository_ctx.watch(repository_ctx.path(release_dir + "/manifest.json"))
        req = repository_ctx.getenv("GX_ORACLE_REQUIRE", "")
        if req and req != "0":
            fail("GX_ORACLE_REQUIRE is set to anything but empty or 0 and no release at {}: {}".format(
                release_dir if release_dir else "<unset>",
                absent_msg,
            ))
        repository_ctx.file(
            "BUILD.bazel",
            'filegroup(\n    name = "release",\n    srcs = [],\n    visibility = ["//visibility:public"],\n)\n',
        )
        repository_ctx.file(
            "defs.bzl",
            "PRESENT = False\nMANIFEST = None\n",
        )
        return

    if missing:
        fail("oracle_grammar: incomplete release at {}: missing {}".format(
            release_dir,
            ", ".join(missing),
        ))

    for fname in all_files:
        repository_ctx.watch(repository_ctx.path(release_dir + "/" + fname))

    _check_sha256(
        repository_ctx,
        release_dir,
        [
            ("faces.jsonl.gz", faces_sha256),
            ("manifest.json", manifest_sha256),
            ("oracle-source.jsonl.gz", source_sha256),
            (schema_file, schema_sha256),
        ],
    )

    sums_text = repository_ctx.read(repository_ctx.path(release_dir + "/SHA256SUMS"))
    if (
        _sums_line(sums_text, "manifest.json") != manifest_sha256 or
        _sums_line(sums_text, "faces.jsonl.gz") != faces_sha256 or
        _sums_line(sums_text, "oracle-source.jsonl.gz") != source_sha256
    ):
        fail("oracle_grammar: pin mismatch in SHA256SUMS at {}".format(release_dir))

    manifest = json.decode(repository_ctx.read(repository_ctx.path(release_dir + "/manifest.json")))
    if manifest.get("tag") != tag:
        fail("oracle_grammar: pin mismatch for manifest tag: expected {}, found {}".format(
            tag,
            manifest.get("tag"),
        ))
    if manifest.get("model", {}).get("schema_version") != schema_version:
        fail("oracle_grammar: pin mismatch for manifest schema_version: expected {}, found {}".format(
            schema_version,
            manifest.get("model", {}).get("schema_version"),
        ))
    if manifest.get("assets", {}).get("faces.jsonl.gz", {}).get("sha256") != faces_sha256:
        fail("oracle_grammar: pin mismatch for manifest faces sha256")
    if manifest.get("source_oracle", {}).get("sha256") != source_sha256:
        fail("oracle_grammar: pin mismatch for manifest source sha256")

    schema = json.decode(repository_ctx.read(repository_ctx.path(release_dir + "/" + schema_file)))
    if schema.get("schema_version") != schema_version:
        fail("oracle_grammar: pin mismatch for schema schema_version: expected {}, found {}".format(
            schema_version,
            schema.get("schema_version"),
        ))

    for fname in all_files:
        repository_ctx.symlink(release_dir + "/" + fname, fname)

    srcs_lines = "\n".join(['        "{}",'.format(f) for f in all_files])
    repository_ctx.file(
        "BUILD.bazel",
        "exports_files([\n" +
        srcs_lines +
        "\n])\n\n" +
        "filegroup(\n" +
        '    name = "release",\n' +
        "    srcs = [\n" +
        srcs_lines +
        "\n    ],\n" +
        '    visibility = ["//visibility:public"],\n' +
        ")\n",
    )
    repository_ctx.file(
        "defs.bzl",
        'PRESENT = True\nMANIFEST = "@oracle_grammar//:manifest.json"\n',
    )

oracle_grammar = repository_rule(
    implementation = _oracle_grammar_impl,
    attrs = {
        "_ogram": attr.label(
            default = Label("//crates/gx-front:src/ogram.rs"),
            allow_single_file = True,
        ),
    },
    environ = [
        "GX_ORACLE_DIR",
        "GX_CARD_DATA",
        "GX_ORACLE_REQUIRE",
        "HOME",
    ],
)

def _oracle_ext_impl(module_ctx):
    oracle_grammar(name = "oracle_grammar")
    return module_ctx.extension_metadata(reproducible = True)

oracle = module_extension(
    implementation = _oracle_ext_impl,
)
