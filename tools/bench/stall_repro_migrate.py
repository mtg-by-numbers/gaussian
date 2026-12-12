#!/usr/bin/env python3
"""Proof that the stall repro blobs were migrated, not re-recorded (#3658, spec 54; #4643).

    python3 tools/bench/stall_repro_migrate.py [--from SHA]
    python3 tools/bench/stall_repro_migrate.py --from SHA --write SCHEMA TAG VERSION

A change of the patch record (docs/hld/layouts/11-patch.toml) moves the store blob's
schema, so `crates/gx-bench/tests/stall_repro/*.blob` no longer read. Recording again
would give another game, so the files are migrated. `--write` does it: it takes the
files at SHA, stamps this build's schema, the one moved section's version and the hash
(`gx_blob::schema::n4`: `SCHEMA`, `SECTIONS`), and writes a file only when it passes
the checks below. It refuses a file with a live row in the moved section.
For each file this script reads the old bytes at SHA (default: the commit before the
migration) and the committed new bytes, unpacks both store blobs, and asserts:

  - the repro header differs only in the store schema (bytes 10..12) and the IR
    version (information only, bytes 6..10);
  - the store blob differs only in the header schema (bytes 4..6), the header hash
    (bytes 16..32) and the version of exactly one section, whose payload is all zero
    (the patch pool: no patch is live in any recorded game);
  - the new hash is the 128-bit FNV-1a of the header's first 16 bytes and every
    byte after the header (gx_blob::codec::blob_hash).

Decoding the migrated blobs under this build, and replaying them to their recorded
stall, is `cargo test -p gx-bench --test tests stall_repro::` itself. Exit 1 on any failure.
"""
import argparse
import glob
import os
import struct
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
DIR = "crates/gx-bench/tests/stall_repro"
FROM = "a63a124a5b846de453f90223d79c5c89d65440f6"
PRIME = 0x0000_0000_0100_0000_0000_0000_0000_013B
BASIS = 0x6C62_272E_07BB_0142_62B8_2175_6295_C58D
MASK = (1 << 128) - 1
HEADER = 32
HASHED = 16


def fnv(h, data):
    for b in data:
        h = ((h ^ b) * PRIME) & MASK
    return h


def repro(file):
    """(repro header bytes up to the blob, the unpacked store blob)."""
    at = 4 + 2 + 4 + 2 + 1 + 1 + 2 + 2
    (n,) = struct.unpack_from("<H", file, at)
    at += 2 + 36 * n
    (length,) = struct.unpack_from("<I", file, at)
    head, at = file[: at + 4], at + 4
    out = bytearray()
    while at < len(file):
        z, lit = struct.unpack_from("<II", file, at)
        out += bytes(z) + file[at + 8 : at + 8 + lit]
        at += 8 + lit
    assert len(out) == length, "the blob unpacks to its stated length"
    return head, bytes(out)


def frames(blob):
    at, out = HEADER, []
    while at + 8 <= len(blob):
        tag, version, length = struct.unpack_from("<HHI", blob, at)
        out.append((tag, version, at, blob[at + 8 : at + 8 + length]))
        at += 8 + length
    return out


def check(name, old, new):
    oh, ob = repro(old)
    nh, nb = repro(new)
    moved = [i for i in range(len(oh)) if oh[i] != nh[i]]
    assert len(oh) == len(nh) and set(moved) <= set(range(6, 12)), f"repro header bytes {moved} moved"
    assert len(ob) == len(nb), "same blob length"
    assert ob[:4] == nb[:4] and ob[6:16] == nb[6:16], "only schema and hash move in the blob header"
    of, nf = frames(ob), frames(nb)
    assert [(t, a, p) for t, _, a, p in of] == [(t, a, p) for t, _, a, p in nf], "same sections, same payloads"
    versions = [(t, ov, nv, p) for (t, ov, _, p), (_, nv, _, _) in zip(of, nf) if ov != nv]
    assert len(versions) == 1, f"exactly one section version moves, got {len(versions)}"
    tag, ov, nv, payload = versions[0]
    assert not any(payload), "the moved section (the patch pool) is all zero"
    body_old = bytearray(ob)
    body_old[4:6] = nb[4:6]
    body_old[16:32] = nb[16:32]
    at = [a for t, _, a, _ in nf if t == tag][0]
    body_old[at + 2 : at + 4] = struct.pack("<H", nv)
    assert bytes(body_old) == nb, "the new blob is the old one with those three fields replaced"
    want = fnv(fnv(BASIS, nb[:HASHED]), nb[HEADER:])
    assert nb[16:32] == want.to_bytes(16, "little"), "the header hash is blob_hash"
    old_schema, new_schema = struct.unpack_from("<H", ob, 4)[0], struct.unpack_from("<H", nb, 4)[0]
    print(f"{name}: schema {old_schema} -> {new_schema}, section {tag} version {ov} -> {nv} (all zero), hash ok")


def pack(blob):
    """`blob` packed as `stall_repro/blob.rs` `pack` does: (zero run, literal length, literal)*."""
    at, out = 0, bytearray()
    while at < len(blob):
        start = at
        while at < len(blob) and blob[at] == 0:
            at += 1
        z = at - start
        end = blob.find(bytes(8), at)
        end = len(blob) if end < 0 else end
        out += struct.pack("<II", z, end - at) + blob[at:end]
        at = end
    return bytes(out)


def migrate(old, schema, tag, version):
    """The repro file `old` at store schema `schema`, its section `tag` at `version`."""
    head, blob = repro(old)
    assert head + pack(blob) == old, "the file packs back to its own bytes"
    head, blob = bytearray(head), bytearray(blob)
    (at,) = [a for t, _, a, _ in frames(blob) if t == tag]
    struct.pack_into("<H", head, 10, schema)
    struct.pack_into("<H", blob, 4, schema)
    struct.pack_into("<H", blob, at + 2, version)
    blob[16:32] = fnv(fnv(BASIS, blob[:HASHED]), blob[HEADER:]).to_bytes(16, "little")
    return bytes(head) + pack(bytes(blob))


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--from", dest="sha", default=FROM)
    ap.add_argument("--write", nargs=3, type=int, metavar=("SCHEMA", "TAG", "VERSION"))
    a = ap.parse_args(argv)
    files = sorted(glob.glob(os.path.join(ROOT, DIR, "*.blob")))
    if not files:
        print("stall_repro_migrate: no blobs")
        return 1
    bad = 0
    for path in files:
        rel = os.path.relpath(path, ROOT)
        old = subprocess.run(["git", "show", f"{a.sha}:{rel}"], cwd=ROOT, capture_output=True, check=True).stdout
        with open(path, "rb") as fh:
            new = fh.read()
        try:
            if a.write:
                new = migrate(old, *a.write)
            check(os.path.basename(rel), old, new)
            if a.write:
                with open(path, "wb") as fh:
                    fh.write(new)
        except AssertionError as e:
            print(f"{rel}: FAIL {e}")
            bad += 1
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
