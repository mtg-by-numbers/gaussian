#!/usr/bin/env python3
"""Proof that the stall repro blobs were migrated, not re-recorded (#3658, spec 54).

    python3 tools/bench/stall_repro_migrate.py [--from SHA]

The patch record's layout v2 (docs/hld/layouts/11-patch.toml) moved the store blob's
schema, so `crates/gx-bench/tests/stall_repro/*.blob` no longer read. The recorder
(`STALL_RECORD=1 ... --ignored`) panics on main too, so the three files were migrated.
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
FROM = "78b1fe905a3e71d2eb409167ea520f7365a846ac"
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


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--from", dest="sha", default=FROM)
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
            check(os.path.basename(rel), old, new)
        except AssertionError as e:
            print(f"{rel}: FAIL {e}")
            bad += 1
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
