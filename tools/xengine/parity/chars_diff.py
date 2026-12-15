"""chars_diff.py: decode and compare the `F` record, each permanent's layer results (#5174).

The bytes are `gx_oracle::trace` `chars` (`crates/gx-oracle/src/trace/chars.rs`): `n: u16`, then `n`
entries sorted by object ref, each `ref: u16`, `power: i16`, `toughness: i16`, `types: u8`,
`colours: u8`, little-endian. Power and toughness are the values after layer 7 (CR 613.4), `types`
the BotView type bits and `colours` the W U B R G bits after layers 4 and 5 (CR 613.1d, 613.1e).
"""
import struct

ENTRY = struct.Struct("<HhhBB")
FIELDS = ("power", "toughness", "types", "colours")


def decode_chars(b):
    """{ref: (power, toughness, types, colours)} for the bytes of one `F` record; ValueError when malformed."""
    if len(b) < 2:
        raise ValueError("chars bytes too short")
    n = int.from_bytes(b[:2], "little")
    if len(b) != 2 + n * ENTRY.size:
        raise ValueError("chars bytes have the wrong length")
    out = {}
    for i in range(n):
        ref, *rest = ENTRY.unpack_from(b, 2 + i * ENTRY.size)
        out[ref] = tuple(rest)
    return out


def chars_fields(pa, pb):
    """The sorted differing field names of two `F` payloads: `chars.<field>` for a permanent both sides
    hold, and `chars.set` when the sides hold different permanents; `[]` when they are equal."""
    a, b = decode_chars(pa), decode_chars(pb)
    names = set()
    if a.keys() != b.keys():
        names.add("chars.set")
    for ref in a.keys() & b.keys():
        names.update(f"chars.{f}" for f, x, y in zip(FIELDS, a[ref], b[ref]) if x != y)
    return sorted(names)


def chars_detail(pa, pb):
    """One row per permanent whose results differ: `ref`, and `left` and `right` as `P/T types colours`."""
    a, b = decode_chars(pa), decode_chars(pb)
    rows = []
    for ref in sorted(a.keys() | b.keys()):
        if a.get(ref) != b.get(ref):
            rows.append({"ref": ref, "left": _show(a.get(ref)), "right": _show(b.get(ref))})
    return rows


def _show(e):
    if e is None:
        return None
    p, t, ty, col = e
    return f"{p}/{t} types={ty:#04x} colours={col:#04x}"
