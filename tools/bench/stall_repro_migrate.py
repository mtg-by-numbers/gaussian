#!/usr/bin/env python3
"""Proof that the stall repro blobs were migrated, not re-recorded (#3658, spec 54; #4643).

    python3 tools/bench/stall_repro_migrate.py [--from SHA]
    python3 tools/bench/stall_repro_migrate.py --from SHA --write SCHEMA TAG VERSION
    python3 tools/bench/stall_repro_migrate.py --from SHA --sparse SCHEMA VERSION ROWS [--write-sparse]
    python3 tools/bench/stall_repro_migrate.py --from SHA --defending SCHEMA VERSION [--write-defending]
    python3 tools/bench/stall_repro_migrate.py --from SHA --history SCHEMA [--moved TAG VERSION] [--write-history]
    python3 tools/bench/stall_repro_migrate.py --from SHA --routines [--write-routines]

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

`--sparse` is the other kind of move (#7557): the fixed table of waiting triggers and the
section of its free mask became one section, the mask of ROWS rows followed by the rows in
use, and every later tag fell by one. With `--write-sparse` it writes the files; both ways
it reads every section of the new file back into the old form and compares the bytes.

`--defending` is the third (#7628): a reserve byte of the combatant record became the defending
player, seat + 1 (CR 508.5). An attacker of a player gets that player, which is what its
declaration writes; every other row keeps 0. A row that attacks a permanent is refused, since the
file does not say who defended it. Both ways the script asserts that no other byte moved.

`--history` is the fourth (#7708): `gx_blob::schema::HISTORY_REV` moved and no record did. The value
of a creature's attacks-this-turn mark now holds the count in bits 0 to 3 and flags above them, so a
file with such a mark above 15 is refused: its count would be read as flags. The marks of a play
permission changed too: 0x7F58 and 0x7F6F held its terms and 0x7FA0 a row, and now 0x7F58 holds the
row and the others are free, so a file with any of the three is refused. Since the next revision (4)
the name word of a last-known copy holds two name ids and 0x7E94 is the excess damage of the turn, so
a file with a last-known copy or that mark is refused too. Since revision 5 nothing reads 0x7E03, the
second mark of a card that may be cast this turn, and since revision 6 nothing reads 0x7F5F, the haste of a
suspended card's spell, so a file with either is refused as well. Revision 7 takes no mark away: what it
adds to a last-known row or a delayed trigger needs a last-known copy. Since revision 8 nothing reads 0x7F66,
the answer of a land that shows a card, so a file with it is refused; since revision 9 the value of 0x7F4E is a
card's number and was 1 before, so a file with that mark is refused too. Since revision 10 a card's facts word
says which alternative cost was paid, where it held the place of one of the card's own costs, and that the card
was discarded this turn, which was mark 0x7E90: a file with either is refused. Since revision 11 nothing reads
0x7C00, a rule for the rest of the game, so a file with it is refused. Since revision 12 byte 18 of the turn's frame
counts its main phases; it stays 0 in these files, and only a trigger of a second main phase reads it. Since revision 13 the marks
0x7E10 to 0x7E1F hold the bits of a count of uses, where they held slots, so a file with one is refused. Since revision 14 a byte of the choose frame
names a set that was a reserve, 0 in these files, and three bits of the collect byte say what a set collects, 0 as before. Since revision 15 a
flag of a waiting row that adds a patch says that the row carries it; no such row waits in these files. Revision 16
gives new values to the cost plan of an activation, to the targets run and to a card's facts word; a file from before holds none of them. Revision 17
keeps the way that a choice of costs is paid as its number in a cast's frame, 0 as before while none is announced. Revision 18
says in the choose frame's set byte that votes are held there, in the byte of a land play the number of its permission,
and in the link 0x7FC3 that a permanent has dealt damage; these files hold no vote and no such link. Revision 19
gives the class byte of a restricted unit of mana the number of a row of the program, a bit of the cast frame's ability word to
retrace, and the duration 19 to an effect that a payment ends; the replays of these files reach their stalls as before. When a record
changed in the same revision,
`--moved` names its section and the section's new version (revision 4: 18, the delayed triggers, 669);
a file with a live row there is refused. The test's "Version { tag, found, want }" gives both numbers.
Both ways the script asserts that nothing but the schema, that version and the hash moved.

`--routines` is the fifth: no layout moved, but the program's routine id windows did (the activated-ability limit went
from ten to twelve, `gx-bench/src/real/windows.rs`), so the routine numbers that the store holds name other abilities.
It renumbers the ability of a stack object, the routine of a continuous-effect record and the ability of a waiting
trigger, refuses a file with a live delayed trigger, trigger record, shield or last-known copy (they hold routine
numbers too), and asserts that nothing but those numbers and the hash moved.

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


# The section of waiting triggers, and the bytes of one row of it.
PENDING, ROW = 17, 24


def mask_bytes(rows):
    """Bytes of a free mask of `rows` rows: whole pairs of 32-bit words (gx_state::store::mask_words)."""
    return 8 * ((rows + 63) // 64)


def in_use(mask, rows):
    """The rows below `rows` whose bit in the free mask is clear, ascending."""
    return [i for i in range(rows) if not mask[i // 8] >> (i % 8) & 1]


def sparse(old, schema, version, rows):
    """The repro file `old` with its waiting triggers written as a mask and the rows in use."""
    head, blob = repro(old)
    assert head + pack(blob) == old, "the file packs back to its own bytes"
    old_frames, out = frames(blob), bytearray(blob[:HEADER])
    (table,) = [p for t, _, _, p in old_frames if t == PENDING]
    (mask,) = [p for t, _, _, p in old_frames if t == PENDING + 1]
    had = len(table) // ROW
    assert had <= rows, "the table did not shrink"
    assert len(mask) == mask_bytes(had), "the old mask is as wide as this script says"
    used = in_use(mask, had)
    free = bytearray(mask_bytes(rows))
    for i in range(rows):
        if i not in used:
            free[i // 8] |= 1 << (i % 8)
    for tag, ver, _, payload in old_frames:
        if tag == PENDING + 1:
            continue
        if tag == PENDING:
            ver = version
            payload = bytes(free) + b"".join(table[i * ROW : (i + 1) * ROW] for i in used)
        out += struct.pack("<HHI", tag - (tag > PENDING), ver, len(payload)) + payload
    struct.pack_into("<H", out, 4, schema)
    out[16:32] = fnv(fnv(BASIS, out[:HASHED]), out[HEADER:]).to_bytes(16, "little")
    head = bytearray(head)
    struct.pack_into("<H", head, 10, schema)
    struct.pack_into("<I", head, len(head) - 4, len(out))
    return bytes(head) + pack(bytes(out))


def check_sparse(name, old, new, schema, version, rows):
    """Asserts that `new` holds what `old` does, its waiting triggers row by row."""
    (oh, ob), (nh, nb) = repro(old), repro(new)
    assert oh[:6] == nh[:6] and oh[12:-4] == nh[12:-4], "the repro header keeps all but versions and length"
    assert ob[:4] == nb[:4] and ob[6:16] == nb[6:16], "only schema and hash move in the blob header"
    assert struct.unpack_from("<H", nh, 10) == struct.unpack_from("<H", nb, 4) == (schema,), "the schema"
    of, nf = frames(ob), {t: (v, p) for t, v, _, p in frames(nb)}
    assert len(nf) == len(of) - 1, "one section fewer"
    old_at = {t: (v, p) for t, v, _, p in of}
    for t, (v, p) in old_at.items():
        if t not in (PENDING, PENDING + 1):
            assert nf[t - (t > PENDING)] == (v, p), f"section {t} moved"
    table, mask = old_at[PENDING][1], old_at[PENDING + 1][1]
    v, p = nf[PENDING]
    wide = mask_bytes(rows)
    used = in_use(p[:wide], rows)
    assert v == version and used == in_use(mask, len(table) // ROW), "the same rows are in use"
    assert not any(p[i // 8] >> (i % 8) & 1 for i in range(rows, 8 * wide)), "padding bits are zero"
    assert p[wide:] == b"".join(table[i * ROW : (i + 1) * ROW] for i in used), "the same rows"
    for i in set(range(len(table) // ROW)) - set(used):
        assert not any(table[i * ROW : (i + 1) * ROW]), f"free row {i} held something"
    want = fnv(fnv(BASIS, nb[:HASHED]), nb[HEADER:])
    assert nb[16:32] == want.to_bytes(16, "little"), "the header hash is blob_hash"
    print(f"{name}: schema {schema}, {len(used)} waiting triggers, {len(ob)} -> {len(nb)} bytes, hash ok")


# The section of combatants, the bytes of one row, and where a row keeps its target, its flags (the
# low two bits its role, 1 an attacker) and its defending player (docs/hld/layouts/10-combatant.toml).
COMBATANTS, COMBATANT, TARGET, FLAGS, DEFENDING = 29, 16, 4, 12, 14


def defending(old, schema, version):
    """The repro file `old` with the defending player of every attacker, and how many it has."""
    head, blob = repro(old)
    assert head + pack(blob) == old, "the file packs back to its own bytes"
    head, blob = bytearray(head), bytearray(blob)
    seats = blob[7]
    ((at, payload),) = [(a, p) for t, _, a, p in frames(blob) if t == COMBATANTS]
    n = 0
    for i in range(0, len(payload), COMBATANT):
        row = payload[i : i + COMBATANT]
        assert row[DEFENDING : DEFENDING + 2] == bytes(2), "the reserve bytes were free"
        if row[:4] == bytes(4) or row[FLAGS] & 3 != 1:
            continue
        (target,) = struct.unpack_from("<I", row, TARGET)
        assert target < seats, f"combatant {i // COMBATANT} attacks a permanent"
        blob[at + 8 + i + DEFENDING] = target + 1
        n += 1
    struct.pack_into("<H", head, 10, schema)
    struct.pack_into("<H", blob, 4, schema)
    struct.pack_into("<H", blob, at + 2, version)
    blob[16:32] = fnv(fnv(BASIS, blob[:HASHED]), blob[HEADER:]).to_bytes(16, "little")
    return bytes(head) + pack(bytes(blob)), n


def check_defending(name, old, new, schema, version):
    """Asserts that `new` is `old` with the versions moved and each attacker's defending player."""
    want, n = defending(old, schema, version)
    assert new == want, "the file is the old one with those fields replaced"
    (oh, ob), (nh, nb) = repro(old), repro(new)
    assert oh[:10] == nh[:10] and oh[12:] == nh[12:], "the repro header keeps all but the schema"
    of, nf = frames(ob), frames(nb)
    assert len(of) == len(nf), "the same sections"
    for (t, ov, _, op), (u, nv, _, np) in zip(of, nf):
        if t != COMBATANTS:
            assert (t, ov, op) == (u, nv, np), f"section {t} moved"
    print(f"{name}: schema {schema}, {n} attackers name their defending player, hash ok")


# The section of links, the bytes of one row (docs/hld/layouts/05-linked-ability-record.toml), and
# the mark that counts a creature's attacks this turn (gx_core::marks::link::ATTACKS_TURN).
LINKS, LINK, ATTACKS_TURN = 37, 8, 0x7E07
# The section of last-known copies, and the mark of the excess damage of the turn.
LAST_KNOWN, EXCESS = 10, 0x7E94
PERMITS = (0x7F58, 0x7F6F, 0x7FA0, 0x7E03, 0x7F5F, 0x7F66, 0x7F4E, 0x7E90, 0x7C00, *range(0x7E10, 0x7E20))
# The section of facts words, and the bits of one that say which alternative cost was paid.
FACTS, ALT = 6, 0x1F


def history(old, schema, moved=None):
    """The repro file `old` at store schema `schema`, its empty section `moved[0]` at version `moved[1]`,
    and how many attack marks it has."""
    head, blob = repro(old)
    assert head + pack(blob) == old, "the file packs back to its own bytes"
    ((_, payload),) = [(a, p) for t, _, a, p in frames(blob) if t == LINKS]
    assert len(payload) % LINK == 0, "whole link rows"
    links = list(struct.iter_unpack("<IHH", payload))
    assert not any(k in PERMITS for _, k, _ in links), "a play permission, whose mark changed"
    assert not any(k == EXCESS for _, k, _ in links), "excess damage, a mark this revision gives a meaning"
    ((_, copies),) = [(a, p) for t, _, a, p in frames(blob) if t == LAST_KNOWN]
    assert not any(copies), "a last-known copy, whose name word changed"
    ((_, facts),) = [(a, p) for t, _, a, p in frames(blob) if t == FACTS]
    assert not any(w & ALT for (w,) in struct.iter_unpack("<Q", facts)), "an alternative cost, whose number changed"
    marks = [v for _, k, v in links if k == ATTACKS_TURN]
    assert all(v <= 15 for v in marks), f"an attack count above 15 in {marks}"
    head, blob = bytearray(head), bytearray(blob)
    struct.pack_into("<H", head, 10, schema)
    struct.pack_into("<H", blob, 4, schema)
    if moved:
        ((at, rows),) = [(a, p) for t, _, a, p in frames(blob) if t == moved[0]]
        assert not any(rows), f"a live row in section {moved[0]}, whose record changed"
        struct.pack_into("<H", blob, at + 2, moved[1])
    blob[16:32] = fnv(fnv(BASIS, blob[:HASHED]), blob[HEADER:]).to_bytes(16, "little")
    return bytes(head) + pack(bytes(blob)), len(marks)


def check_history(name, old, new, schema, moved=None):
    """Asserts that `new` is `old` with the schema, the version of the section `moved` and the hash moved."""
    want, n = history(old, schema, moved)
    assert new == want, "the file is the old one with those fields replaced"
    (oh, ob), (nh, nb) = repro(old), repro(new)
    assert oh[:10] == nh[:10] and oh[12:] == nh[12:], "the repro header keeps all but the schema"
    assert ob[:4] == nb[:4] and ob[6:16] == nb[6:16], "only schema and hash move in the blob header"
    of, nf = frames(ob), frames(nb)
    assert [(t, a, p) for t, _, a, p in of] == [(t, a, p) for t, _, a, p in nf], "same sections, same payloads"
    versions = [[t, v] for (t, ov, _, _), (_, v, _, _) in zip(of, nf) if ov != v]
    assert versions == ([list(moved)] if moved else []), f"section versions {versions} moved"
    print(f"{name}: schema {schema}, {n} attack marks, none above 15, no permission, hash ok")


# The sections that hold routine numbers, as (tag, bytes before the first row, bytes of a row, offset in it): the
# slots' stack ability, the continuous-effect records and the waiting triggers (whose mask of 215 rows comes first).
ROUTINES = ((5, 0, 64, 42), (24, 0, 28, 16), (PENDING, 32, ROW, 8))
# The delayed triggers, the trigger records and the shields: rows with routine numbers that no recorded game has live.
UNTOUCHED = (LAST_KNOWN, 18, 20, 22)


def renumbered(r, cards):
    """Routine `r` of the windows with ten abilities a card as it is with twelve; `cards` bounds the card row."""
    if 0x2000 <= r < 0x2800:  # the ninth and tenth activated abilities, two ids a card, now four
        card, i = divmod(r - 0x2000, 2)
        new = 0x1C00 + 4 * card + i
    elif 0x2800 <= r < 0x4800:  # the first eight activated abilities
        card, new = (r - 0x2800) // 8, r + 0x400
    elif 0x4800 <= r < 0x6800:  # the first eight triggers
        card, new = (r - 0x4800) // 8, r + 0x400
    elif 0x6800 <= r < 0x6800 + 4 * (cards + 1):  # the further triggers
        card, new = (r - 0x6800) // 4, r + 0x400
    else:  # spells, statics and the engine's own stay where they were
        assert not 0x1C00 <= r < 0x2000, f"routine {r:#06x}: a static's id that the window no longer has"
        return r
    assert card <= cards, f"routine {r:#06x} names card {card} of {cards}"
    return new


def routines(old):
    """The repro file `old` with its routine numbers in today's windows, and how many moved."""
    head, blob = repro(old)
    assert head + pack(blob) == old, "the file packs back to its own bytes"
    (cards,) = struct.unpack_from("<H", old, 18)
    found = {t: (a, p) for t, _, a, p in frames(blob)}
    for tag in UNTOUCHED:
        assert not any(found[tag][1]), f"a live row in section {tag}, which this does not renumber"
    blob, n = bytearray(blob), 0
    for tag, lead, stride, offset in ROUTINES:
        at, payload = found[tag]
        for i in range(lead + offset, len(payload), stride):
            (r,) = struct.unpack_from("<H", payload, i)
            new = renumbered(r, cards)
            n += new != r
            struct.pack_into("<H", blob, at + 8 + i, new)
    blob[16:32] = fnv(fnv(BASIS, blob[:HASHED]), blob[HEADER:]).to_bytes(16, "little")
    return head + pack(bytes(blob)), n


def check_routines(name, old, new):
    """Asserts that `new` is `old` with the routine numbers and the hash moved."""
    want, n = routines(old)
    assert new == want, "the file is the old one with those fields replaced"
    print(f"{name}: {n} routine numbers moved, hash ok")


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--from", dest="sha", default=FROM)
    ap.add_argument("--write", nargs=3, type=int, metavar=("SCHEMA", "TAG", "VERSION"))
    ap.add_argument("--sparse", nargs=3, type=int, metavar=("SCHEMA", "VERSION", "ROWS"))
    ap.add_argument("--write-sparse", action="store_true")
    ap.add_argument("--defending", nargs=2, type=int, metavar=("SCHEMA", "VERSION"))
    ap.add_argument("--write-defending", action="store_true")
    ap.add_argument("--history", type=int, metavar="SCHEMA")
    ap.add_argument("--moved", nargs=2, type=int, metavar=("TAG", "VERSION"))
    ap.add_argument("--write-history", action="store_true")
    ap.add_argument("--routines", action="store_true")
    ap.add_argument("--write-routines", action="store_true")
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
            if a.routines:
                if a.write_routines:
                    new, _ = routines(old)
                check_routines(os.path.basename(rel), old, new)
                if a.write_routines:
                    with open(path, "wb") as fh:
                        fh.write(new)
                continue
            if a.history:
                if a.write_history:
                    new, _ = history(old, a.history, a.moved)
                check_history(os.path.basename(rel), old, new, a.history, a.moved)
                if a.write_history:
                    with open(path, "wb") as fh:
                        fh.write(new)
                continue
            if a.defending:
                if a.write_defending:
                    new, _ = defending(old, *a.defending)
                check_defending(os.path.basename(rel), old, new, *a.defending)
                if a.write_defending:
                    with open(path, "wb") as fh:
                        fh.write(new)
                continue
            if a.sparse:
                if a.write_sparse:
                    new = sparse(old, *a.sparse)
                check_sparse(os.path.basename(rel), old, new, *a.sparse)
                if a.write_sparse:
                    with open(path, "wb") as fh:
                        fh.write(new)
                continue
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
