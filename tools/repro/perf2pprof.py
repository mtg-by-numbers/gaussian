#!/usr/bin/env python3
"""perf2pprof.py PERF_SCRIPT_TXT OUT.pb.gz [--hz HZ] [--folded OUT.folded]

Turns `perf script` text (samples with call chains, from `perf record -g`) into a gzipped pprof profile, so
`go tool pprof -http` shows its flame graph, top and source views. Standard library only: the protobuf is
written by hand (profile.proto: sample_type 1, sample 2, location 4, function 5, string_table 6, period_type 11,
period 12). Every frame perf prints, inlined ones included, is one location keyed by its symbol. Also writes
folded stacks ("root;...;leaf count"), the input every flame-graph tool reads.
"""
import gzip
import re
import sys

FRAME = re.compile(r"^\s+([0-9a-f]+)\s+(.*?)(?:\s+\((.*)\))?$")


def varint(n):
    out = bytearray()
    n &= (1 << 64) - 1
    while True:
        b = n & 0x7F
        n >>= 7
        if n:
            out.append(b | 0x80)
        else:
            out.append(b)
            return bytes(out)


def key(field, wire):
    return varint(field << 3 | wire)


def f_int(field, n):
    return key(field, 0) + varint(n) if n else b""


def f_bytes(field, b):
    return key(field, 2) + varint(len(b)) + b


def f_packed(field, ns):
    return f_bytes(field, b"".join(varint(n) for n in ns)) if ns else b""


def clean(sym):
    sym = re.sub(r"\+0x[0-9a-f]+$", "", sym.strip())
    # pprof drops everything inside <...> when it shows a name, which turns `<gx_core::X>::f` into `::f`: keep the
    # brackets out of its way with look-alike characters.
    return (sym or "[unknown]").replace("<", "\u2039").replace(">", "\u203a")


def parse(path):
    """Yields each sample's stack, leaf first, as a list of symbol names."""
    stack = []
    with open(path, errors="replace") as f:
        for line in f:
            if not line.strip():
                if stack:
                    yield stack
                stack = []
                continue
            m = FRAME.match(line)
            if m and line[0] in " \t":
                sym, dso = m.group(2), m.group(3) or ""
                if sym in ("[unknown]", "") and dso:
                    sym = "[" + dso.rsplit("/", 1)[-1] + "]"
                stack.append(clean(sym))
    if stack:
        yield stack


def main(argv):
    args = [a for a in argv if not a.startswith("--")]
    opts = dict(zip(argv, argv[1:]))
    src, out = args[0], args[1]
    hz = int(opts.get("--hz", "999"))
    folded_out = opts.get("--folded")
    period = 1_000_000_000 // hz
    strings, sidx = [""], {"": 0}

    def s(x):
        if x not in sidx:
            sidx[x] = len(strings)
            strings.append(x)
        return sidx[x]

    funcs = {}
    counts = {}
    for stack in parse(src):
        ids = []
        for sym in stack:
            if sym not in funcs:
                funcs[sym] = len(funcs) + 1
            ids.append(funcs[sym])
        t = tuple(ids)
        counts[t] = counts.get(t, 0) + 1
    if not counts:
        sys.exit("perf2pprof: no samples with call chains in " + src)

    for x in ("samples", "count", "cpu", "nanoseconds", *funcs):
        s(x)  # every string is in the table before the body refers to it
    body = bytearray()
    body += f_bytes(1, f_int(1, s("samples")) + f_int(2, s("count")))
    body += f_bytes(1, f_int(1, s("cpu")) + f_int(2, s("nanoseconds")))
    for t, n in counts.items():
        body += f_bytes(2, f_packed(1, list(t)) + f_packed(2, [n, n * period]))
    for sym, fid in funcs.items():
        body += f_bytes(4, f_int(1, fid) + f_bytes(4, f_int(1, fid)))
        body += f_bytes(5, f_int(1, fid) + f_int(2, s(sym)) + f_int(3, s(sym)))
    for x in strings:
        body += f_bytes(6, x.encode())
    body += f_bytes(11, f_int(1, s("cpu")) + f_int(2, s("nanoseconds")))
    body += f_int(12, period)
    names = {fid: sym for sym, fid in funcs.items()}
    with gzip.open(out, "wb") as g:
        g.write(bytes(body))
    if folded_out:
        with open(folded_out, "w") as f:
            for t, n in sorted(counts.items(), key=lambda kv: -kv[1]):
                f.write(";".join(names[i] for i in reversed(t)) + f" {n}\n")
    total = sum(counts.values())
    print(f"perf2pprof: {total} samples, {len(counts)} stacks, {len(funcs)} functions -> {out}")


if __name__ == "__main__":
    main(sys.argv[1:])
