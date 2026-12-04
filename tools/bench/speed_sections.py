"""The four-seat Commander section and the stat tiles of docs/bench/README.md.

Split out of page.py so the page generator stays small. Every function takes page.py's helpers as
arguments (`image`, `chart`, `ratio_words`, `short_num`, `num`) so this module imports nothing from
page.py, which also runs as `__main__`. Every printed number is a loaded JSON value (or arithmetic on
one), so `page.py --numbers` traces it to its source; nothing is typed in here.
"""

DECISION = ("real_cmdr_game", 4)
WHOLE = ("real_cmdr_whole", 4)
SIM = ("search_sim_cmdr_d8_mark", 4)
WAITING = "waiting"
WAIT_LINE = "One whole Commander game: waiting for the bot's first measurement."
ANCHOR = "what-does-a-four-seat-commander-game-cost"
OWN_POD = "dirac (own pod)"


def _inst(rows, key):
    r = rows.get(key)
    return r.get("instructions") if r else None


def dirac_pod(ref):
    """dirac's Commander reference row (id gate_edh4), or None. Its Callgrind field is null, so its
    hardware-counter figure is the number on file."""
    for r in ref.get("rows", []):
        if r.get("id") == "gate_edh4" and r.get("engine") == "dirac":
            return r
    return None


def _dirac_value(row):
    if row is None:
        return None
    return row["callgrind"] if row.get("callgrind") is not None else row.get("perf")


def commander_section(rows, ref, image, chart, ratio_words, desc, num):
    """Markdown lines of the Commander section; [] when the decision row is not measured."""
    g = _inst(rows, DECISION)
    if g is None:
        return []
    d = _dirac_value(dirac_pod(ref))
    out = ["## What does a four-seat Commander game cost?", ""]
    vs = ratio_words(g, [("dirac", d)]) if d is not None else ""
    verdict = f"**gaussian plays one Commander decision, four seats, in {num(g)} instructions"
    out += [verdict + (f": {vs}." if vs else ".") + "**", ""]
    out += chart("One Commander decision, four seats", ["gaussian", OWN_POD], [g, d]) + [""]
    whole = _inst(rows, WHOLE)
    if whole is None:
        out += [WAIT_LINE, ""]
    else:
        out += chart("One whole Commander game", ["gaussian"], [whole]) + [""]
    out += ["<details>", "<summary>How it is measured: the Commander game, four seats</summary>", "",
            f"{desc} gaussian's count is Callgrind instructions per posed decision. dirac's row is only partly like for "
            "like: it plays its own Commander decks, its figure is the hardware counter over a whole transition "
            "(one transition spans the elided decisions up to the next posed one), and it is not re-taken here.",
            "", "</details>", ""]
    return out


def tiles_items(rows, v, vs, dpg, ref, ratio_words, short_num, num):
    """The five tiles: Commander decision, Commander search sim, one real game, try a move, one whole
    Commander game. `v` is the at-a-glance values by question, `vs` its ratio phrase for a value dict."""
    trymove, game = v["Try one move, take it back"], v["One real game, same decks"]
    g = _inst(rows, DECISION)
    d = _dirac_value(dirac_pod(ref))
    cmdr = (f"{g:,.0f}" if g is not None else WAITING,
            ratio_words(g, [("dirac", d)]) if g is not None and d is not None else "")
    sim = _inst(rows, SIM)
    whole = _inst(rows, WHOLE)
    return [
        ("One Commander decision", cmdr[0], "instructions, four seats", cmdr[1], ANCHOR),
        ("Commander search sim, depth 8", short_num(sim) if sim is not None else WAITING,
         "instructions, four-seat roots", "" if sim is not None else "waiting for the first measurement", ANCHOR),
        ("One whole game", short_num(game["gaussian"]), "instructions, same real decks", vs(game),
         "what-does-a-whole-game-cost"),
        ("Try a move, take it back", f"{trymove['gaussian']:,.0f}", "instructions, by undo", vs(trymove),
         "what-does-trying-a-move-cost"),
        ("One whole Commander game", short_num(whole) if whole is not None else WAITING,
         "instructions, four seats", "" if whole is not None else "waiting for the first measurement", ANCHOR),
    ]
