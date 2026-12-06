"""oracle_grammar: Bazel repository rule for the pinned oracle-grammar release.

The pins live in `tools/build/oracle_pins.txt`, one `NAME = value` line per
const the rule reads, derived from `crates/gx-front/src/ogram.rs` by
`python3 tools/build/tests/oracle_pins_test.py --write` (its
`test_pin_stamp_matches_ogram` fails when the stamp drifts). The rule watches
the stamp and the release files, never `ogram.rs` itself: that file is mostly
lowering code, and watching all of it re-fetched the release whenever a line
that is not a pin changed.

Lookup order (first non-empty environment variable wins, never masked by a
later fallback):
  1. `GX_ORACLE_DIR` (`--repo_env=GX_ORACLE_DIR=<abs>`, e.g. from `tools/gate.sh`)
  2. `$HOME/.cache/gaussian/oracle-grammar/<TAG>` (the fetch cache `tools/cards/fetch.sh` writes)
  Deprecated for one release: `GX_CARD_DATA` still maps to `GX_ORACLE_DIR` (when that is
  unset) and prints a one-line warning.

Verification:
  `CHECKED_HASHES` names the release files and `CHECKED_PINS` the metadata pins
  that `ogram::Release::open` (plus the two gzipped files `Release::lines`
  hashes) checks. The loop below iterates `CHECKED_PINS` and reads each name
  through `PIN_SOURCES`, so a pin the rule stops reading fails the fetch
  instead of staying behind as a comment; a digest or pin mismatch is a hard
  build error (`fail()`). The only pin `Release::faces` checks that this rule
  does not is per-line `face schema_version` inside compressed
  `faces.jsonl.gz`, which is already covered by `FACES_SHA256`.

Absence and tag filtering:
  When no release is present at the chosen location:
  - If `GX_ORACLE_REQUIRE` is set to anything but empty or `0`, fetch fails
    with `ogram::ABSENT`'s text.
  - Otherwise `@oracle_grammar//:release` is an empty `filegroup` and
    `@oracle_grammar//:defs.bzl` exports `PRESENT = False, MANIFEST = None`.
  Card-data tests declared through `gx_tests(..., card_data = [...], oracle =
  ORACLE)` (see `tools/build/card_data.bzl`, which is what pulls this
  repository into a crate's analysis) carry the `card-data` tag, so
  `--test_tag_filters=-card-data` drops them as a build-time choice.
"""

# The four release files besides SCHEMA_FILE (which is read from the pin stamp).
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

# Where each CHECKED_PINS name is read: (file, JSON path). `SHA256SUMS` is the
# sums file's lines for the three pinned release files, not one JSON value.
# The loop in `_oracle_grammar_impl` iterates CHECKED_PINS, so a name with no
# row here fails the repository fetch.
PIN_SOURCES = {
    "SHA256SUMS": ("SHA256SUMS", None),
    "manifest tag": ("manifest.json", ("tag",)),
    "manifest schema_version": ("manifest.json", ("model", "schema_version")),
    "manifest faces sha256": ("manifest.json", ("assets", "faces.jsonl.gz", "sha256")),
    "manifest source sha256": ("manifest.json", ("source_oracle", "sha256")),
    "schema schema_version": ("schema", ("schema_version",)),
}

def parse_stamp(text):
    """Parses `tools/build/oracle_pins.txt`: one `NAME = value` line per pin.

    Blank lines and `#` comments are skipped. Kept in parity with
    `tools/build/tests/oracle_pins_test.py`, which derives the file from
    `crates/gx-front/src/ogram.rs` with `--write`.
    """
    out = {}
    for line in text.splitlines():
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        name, sep, value = line.partition("=")
        if not sep:
            fail("oracle_grammar: cannot parse the pin stamp line: {}".format(line))
        out[name.strip()] = value.strip()
    return out

def _require_str(stamp, name):
    val = stamp.get(name)
    if not val:
        fail("oracle_grammar: tools/build/oracle_pins.txt has no `{}`".format(name))
    return val

def _require_int(stamp, name):
    val = stamp.get(name)
    if val == None or not val.isdigit():
        fail("oracle_grammar: tools/build/oracle_pins.txt has no integer `{}`".format(name))
    return int(val)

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

def _json_at(doc, path):
    """The value at a JSON path, or None when a level is missing or not an object."""
    cur = doc
    for key in path:
        if type(cur) != "dict" or key not in cur:
            return None
        cur = cur[key]
    return cur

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
    stamp_path = repository_ctx.path(repository_ctx.attr._pins)
    repository_ctx.watch(stamp_path)
    pins = parse_stamp(repository_ctx.read(stamp_path))

    tag = _require_str(pins, "TAG")
    faces_sha256 = _require_str(pins, "FACES_SHA256")
    manifest_sha256 = _require_str(pins, "MANIFEST_SHA256")
    source_sha256 = _require_str(pins, "SOURCE_SHA256")
    schema_sha256 = _require_str(pins, "SCHEMA_SHA256")
    schema_file = _require_str(pins, "SCHEMA_FILE")
    schema_version = _require_int(pins, "SCHEMA_VERSION")
    absent_msg = _require_str(pins, "ABSENT")

    env_dir = repository_ctx.getenv("GX_ORACLE_DIR", "")
    card_data = repository_ctx.getenv("GX_CARD_DATA", "")
    if card_data:
        # buildifier: disable=print
        print("WARNING: GX_CARD_DATA is deprecated; use GX_ORACLE_DIR (mapped for this release)")
        if not env_dir:
            env_dir = card_data
    home = repository_ctx.getenv("HOME", "")
    # Both are used as release directories as they are read, so a relative one
    # must fail here, before any release file is resolved (the symlinks below
    # and the presence check both resolve them).
    _require_abs("GX_ORACLE_DIR", env_dir)
    _require_abs("GX_CARD_DATA", card_data)
    if env_dir:
        release_dir = env_dir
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
    docs = {
        "SHA256SUMS": sums_text,
        "manifest.json": json.decode(repository_ctx.read(repository_ctx.path(release_dir + "/manifest.json"))),
        "schema": json.decode(repository_ctx.read(repository_ctx.path(release_dir + "/" + schema_file))),
    }
    sums_expected = {
        "faces.jsonl.gz": faces_sha256,
        "manifest.json": manifest_sha256,
        "oracle-source.jsonl.gz": source_sha256,
    }
    expected = {
        "manifest tag": tag,
        "manifest schema_version": schema_version,
        "manifest faces sha256": faces_sha256,
        "manifest source sha256": source_sha256,
        "schema schema_version": schema_version,
    }
    for name in CHECKED_PINS:
        # Every name in CHECKED_PINS is read through PIN_SOURCES, so a pin the
        # rule stops checking fails the fetch instead of staying a comment.
        source = PIN_SOURCES.get(name, None)
        if source == None:
            fail("oracle_grammar: no PIN_SOURCES row for the CHECKED_PINS name '{}'".format(name))
        doc_name, path = source
        if doc_name == "SHA256SUMS":
            # The sums file pins the three release files it ships with.
            for fname, want in sums_expected.items():
                if _sums_line(sums_text, fname) != want:
                    fail("oracle_grammar: pin mismatch in SHA256SUMS for {} at {}".format(fname, release_dir))
            continue
        if name not in expected or doc_name not in docs:
            fail("oracle_grammar: no expected value for the CHECKED_PINS name '{}'".format(name))
        found = _json_at(docs[doc_name], path)
        if found != expected[name]:
            fail("oracle_grammar: pin mismatch for {}: expected {}, found {}".format(
                name,
                expected[name],
                found,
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
        "_pins": attr.label(
            default = Label("//tools/build:oracle_pins.txt"),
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
