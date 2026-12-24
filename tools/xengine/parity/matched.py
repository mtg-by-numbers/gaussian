"""matched.py: the head-to-head run's matched set, its hashes and its instruction and allocation splits.

    python3 -I tools/xengine/parity/matched.py match --trace A=FILE --trace B=FILE --out matched.json \\
        [--only-out S.txt] [--min 20]
    python3 -I tools/xengine/parity/matched.py hash TRACE --only S.txt [--repeat R]
    python3 -I tools/xengine/parity/matched.py check RUN.json --expect HEX
    python3 -I tools/xengine/parity/matched.py ir CALLGRIND.out
    python3 -I tools/xengine/parity/matched.py dhat DHAT.json [--frame xe_engine_step]

Design: docs/hld/12-state-blob.md (X1, X11). Two engines' traces cannot be equal line for line: only one
writes `S` sync points, and an `E` record carries each engine's own native decision count. So the match
rule works at two levels (B4):

1. Across engines, `match` keeps each trace's header and its `D`, `E` and `X` records (every side record,
   `S` included, is dropped, but the `C` and `F` layer results a run under `XENGINE_TRACE_CHARS=1` writes) and runs parity.py's per-game comparison on that, whose `E` test is game,
   winner, turns and canonical count. The matched set S is every game identical there with no `X` record
   on either side. With fewer than `--min` games (20) there is no speed row, only the divergence census.
2. Within each engine, `hash` gives the `trace_hash` a timed run of S must print: the fold, in play order,
   of each game's rolling digest over its own `D`, `S` and `E` lines, read from that engine's unstripped
   parity trace (`canon::rolling`, `canon_map::fold_hash`). `--repeat 3` is the hash of S played three
   times (the 3S run), and `check` compares a run's stdout JSON with it.

`ir` reads a Callgrind output's total (with `--toggle-collect`, only what the toggle counted). `dhat` sums
a DHAT JSON's blocks and bytes, and those whose allocation stack holds `--frame`: the engine-only share.
Only reads files; never runs an engine.
"""
import json
import os
import sys

_HERE = os.path.dirname(os.path.abspath(__file__))
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)

import parity  # noqa: E402

FNV_OFFSET = 0xCBF29CE484222325
FNV_PRIME = 0x100000001B3
MASK = (1 << 64) - 1
KEEP = ("#", "D", "E", "X", "G", "J", "C", "F")
DIGEST = ("D", "S", "E")
MIN_MATCHED = 20


def fnv(h, data):
    for b in data:
        h = ((h ^ b) * FNV_PRIME) & MASK
    return h


def strip(text):
    """The trace with only its header and its D, E, X, G and J records (G and J are side data), and the C and F layer
    results (side data, written only under `XENGINE_TRACE_CHARS=1`; parity.py pairs them by k, class `chars`)."""
    return "".join(l for l in text.splitlines(keepends=True) if l.split("\t", 1)[0].split(" ", 1)[0] in KEEP)


def rolling(text):
    """{game: (rolling digest, canonical count)} over each game's D, S and E lines, in file order."""
    out = {}
    for line in text.splitlines():
        tag = line[:1]
        if tag not in DIGEST or line[1:2] != "\t":
            continue
        f = line.split("\t")
        g = int(f[1])
        h, n = out.get(g, (FNV_OFFSET, 0))
        h = fnv(fnv(h, line.encode()), b"\n")
        out[g] = (h, int(f[4]) if tag == "E" else n)
    return out


def trace_hash(text, only, repeat=1):
    """The run hash of `only` (game numbers, play order) played `repeat` times over."""
    games = rolling(text)
    acc = FNV_OFFSET
    for g in list(only) * repeat:
        if g not in games:
            raise ValueError(f"game {g} is not in the trace")
        acc = fnv(acc, games[g][0].to_bytes(8, "little"))
    return f"{acc:016x}"


def _has_x(game):
    return any(r[0] == "X" for r in game["stream"]) if game else True


def match(texts, minimum=MIN_MATCHED):
    """texts: {engine: trace text} for two engines. Returns the matched.json document."""
    names = sorted(texts)
    if len(names) != 2:
        raise ValueError("match wants exactly two traces")
    parsed = {n: parity.parse_trace(n, strip(texts[n])) for n in names}
    a, b = (parsed[n]["games"] for n in names)
    matched, census, excluded = [], {}, {}
    for g in sorted(set(a) | set(b)):
        ga, gb = a.get(g), b.get(g)
        res = {"status": "excluded", "reason": "missing"} if ga is None or gb is None else parity.compare_game(ga, gb)
        if res["status"] == "identical" and not _has_x(ga) and not _has_x(gb):
            matched.append(g)
        elif res["status"] == "excluded" or res["status"] == "identical":
            why = res.get("reason", "x-record")
            excluded[why] = excluded.get(why, 0) + 1
        else:
            key = f"{res['class']}:{res['field']}"
            census[key] = census.get(key, 0) + 1
    own = {n: rolling(texts[n]) for n in names}
    canon = sum(own[names[0]][g][1] for g in matched)
    return {
        "engines": names,
        "games": len(set(a) | set(b)),
        "matched": matched,
        "matched_count": len(matched),
        "speed_row": len(matched) >= minimum,
        "min": minimum,
        "canonical_decisions": canon,
        "census": dict(sorted(census.items())),
        "excluded": dict(sorted(excluded.items())),
        "hash": {n: {"S": trace_hash(texts[n], matched), "3S": trace_hash(texts[n], matched, 3)}
                 for n in names} if matched else {},
    }


def callgrind_total(text):
    """The `totals:` (else `summary:`) event count of a Callgrind output, first event (Ir)."""
    found = {}
    for line in text.splitlines():
        for key in ("totals:", "summary:"):
            if line.startswith(key):
                found[key] = int(line.split()[1])
    for key in ("totals:", "summary:"):
        if key in found:
            return found[key]
    raise ValueError("no totals or summary line")


def dhat_split(doc, frame):
    """Blocks and bytes over all program points, and over those whose stack names `frame`."""
    ftbl = doc["ftbl"]
    out = {"total": {"blocks": 0, "bytes": 0}, "frame": {"blocks": 0, "bytes": 0}, "name": frame}
    for pp in doc["pps"]:
        out["total"]["blocks"] += pp["tbk"]
        out["total"]["bytes"] += pp["tb"]
        if any(frame in ftbl[i] for i in pp["fs"]):
            out["frame"]["blocks"] += pp["tbk"]
            out["frame"]["bytes"] += pp["tb"]
    return out


def _read(path):
    with open(path, encoding="utf-8") as fh:
        return fh.read()


def _flags(argv, multi=("--trace",)):
    pos, opts = [], {}
    it = iter(argv)
    for arg in it:
        if arg.startswith("--"):
            val = next(it, None)
            if val is None:
                raise ValueError(f"{arg} wants a value")
            if arg in multi:
                opts.setdefault(arg, []).append(val)
            else:
                opts[arg] = val
        else:
            pos.append(arg)
    return pos, opts


def main(argv):
    if not argv:
        print(__doc__.split("\n\n")[0], file=sys.stderr)
        return 2
    cmd, rest = argv[0], argv[1:]
    try:
        pos, opts = _flags(rest)
        if cmd == "match":
            texts = {}
            for spec in opts.get("--trace", []):
                label, _, path = spec.partition("=")
                texts[label] = _read(path)
            doc = match(texts, int(opts.get("--min", MIN_MATCHED)))
            with open(opts["--out"], "w", encoding="utf-8") as fh:
                json.dump(doc, fh, indent=1, sort_keys=True)
                fh.write("\n")
            if "--only-out" in opts:
                with open(opts["--only-out"], "w", encoding="utf-8") as fh:
                    fh.write("".join(f"{g}\n" for g in doc["matched"]))
            print(f"matched: {doc['matched_count']}/{doc['games']}; speed row: {'yes' if doc['speed_row'] else 'no'}")
        elif cmd == "hash":
            only = [int(w) for w in _read(opts["--only"]).split()]
            print(trace_hash(_read(pos[0]), only, int(opts.get("--repeat", 1))))
        elif cmd == "check":
            run = json.loads(_read(pos[0]).strip().splitlines()[-1])
            got = run.get("trace_hash")
            if got != opts["--expect"]:
                print(f"matched: trace_hash {got} != expected {opts['--expect']}", file=sys.stderr)
                return 1
            print(f"matched: trace_hash {got} reproduced")
        elif cmd == "ir":
            print(callgrind_total(_read(pos[0])))
        elif cmd == "dhat":
            print(json.dumps(dhat_split(json.loads(_read(pos[0])), opts.get("--frame", "xe_engine_step")), sort_keys=True))
        else:
            print(f"matched: unknown command {cmd}", file=sys.stderr)
            return 2
    except (OSError, ValueError, KeyError, IndexError, parity.ParseError) as e:
        print(f"matched: {e}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
