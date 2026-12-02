"""botview_diff.py: decode and diff canonical projection and BotView byte payloads.

Layouts are defined in crates/gx-oracle/src/canon.rs and canon/view.rs.
Imported by parity.py to name the differing fields on `S`/`P` and `B`/`U` divergences.
"""
import struct

BF_FIELDS = ("ref", "controller", "tapped", "damage", "plus_one", "minus_one", "loyalty", "attached_to")
VIEW_VERSION = 1
PERM_FIELDS = ("power", "toughness", "types", "keywords", "status", "combat")


def _decode_projection(b):
    """Projection bytes (canon.rs layout) to (flat {field name: value} dict, end offset)."""
    pos = 0

    def take(fmt):
        nonlocal pos
        size = struct.calcsize("<" + fmt)
        vals = struct.unpack_from("<" + fmt, b, pos)
        pos += size
        return vals if len(vals) > 1 else vals[0]

    def u16_list():
        n = take("H")
        return [take("H") for _ in range(n)]

    out = {}
    out["turn"], out["step"], out["active"], out["priority"] = take("H"), take("B"), take("B"), take("B")
    for i in range(take("H")):
        s = f"seat{i}."
        out[s + "life"], out[s + "lost"], out[s + "poison"] = take("i"), take("B"), take("B")
        out[s + "hand"], out[s + "library"], out[s + "commander_tax"] = take("H"), take("H"), take("B")
        out[s + "commander_damage"] = tuple(u16_list())
    for zone in ("graveyard", "exile", "command"):
        out[zone] = tuple(u16_list())
    entries = []
    for _ in range(take("H")):
        entries.append(take("HBBHHHHH"))
    out["battlefield"] = entries
    out["stack"] = tuple(u16_list())
    return out, pos


def _diff_projection(fa, fb):
    names = set()
    for key in set(fa) | set(fb):
        if key == "battlefield":
            continue
        if fa.get(key) != fb.get(key):
            names.add(key)
    ea, eb = fa["battlefield"], fb["battlefield"]
    if [e[0] for e in ea] != [e[0] for e in eb]:
        names.add("battlefield")
    else:
        for x, y in zip(ea, eb):
            for i, name in enumerate(BF_FIELDS):
                if x[i] != y[i]:
                    names.add("battlefield." + name)
    return names


def projection_fields(a, b):
    """Sorted names of the fields in which two projection byte strings differ.

    `trailing` when either string has bytes after its decoded fields.
    """
    try:
        (fa, ea), (fb, eb) = _decode_projection(a), _decode_projection(b)
    except struct.error:
        return ["bytes"]
    names = _diff_projection(fa, fb)
    if ea != len(a) or eb != len(b):
        names.add("trailing")
    return sorted(names)


def _decode_view(b):
    """Bot view bytes (canon/view.rs layout) to a dict of decoded fields."""
    proj, pos = _decode_projection(b)

    def take(fmt):
        nonlocal pos
        size = struct.calcsize("<" + fmt)
        vals = struct.unpack_from("<" + fmt, b, pos)
        pos += size
        return vals if len(vals) > 1 else vals[0]

    version = take("B")
    if version != VIEW_VERSION:
        raise ValueError(f"unsupported bot view version {version}")
    seat, mulligans = take("B"), take("B")
    hand = [take("HBB") for _ in range(take("H"))]
    castable = [take("HBB") for _ in range(take("H"))]
    perm = [take("hhBBBH") for _ in range(take("H"))]
    declared = [take("HH") for _ in range(take("H"))]
    if pos != len(b):
        raise ValueError("trailing bot view bytes")
    return {
        "projection": proj,
        "version": version,
        "seat": seat,
        "mulligans": mulligans,
        "hand": hand,
        "castable": castable,
        "perm": perm,
        "declared": declared,
    }


def view_fields(a, b):
    """Sorted names of the fields in which two bot view byte strings differ."""
    try:
        va, vb = _decode_view(a), _decode_view(b)
    except (struct.error, ValueError):
        return ["bytes"]
    names = _diff_projection(va["projection"], vb["projection"])
    for key in ("seat", "mulligans", "hand", "castable", "declared"):
        if va[key] != vb[key]:
            names.add(key)
    pa, pb = va["perm"], vb["perm"]
    if len(pa) != len(pb) or "battlefield" in names:
        if pa != pb:
            names.add("perm")
    else:
        for x, y in zip(pa, pb):
            for i, name in enumerate(PERM_FIELDS):
                if x[i] != y[i]:
                    names.add("perm." + name)
    return sorted(names)
