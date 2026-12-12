#!/usr/bin/env python3
"""Core-seconds of a pair run: CPU seconds per game and per decision (evalmix C08).

  python3 tools/eval/core_seconds.py [--json OUT] -- PAIR_COMMAND...

Runs PAIR_COMMAND under `/usr/bin/time` (GNU time: user and system CPU seconds, wall
seconds and peak resident memory), passes its output through, reads the games and decisions from its summary line
(`... N games (C capped, S stalled, D decisions) ...`, the two-arm and the `--seats` form)
and prints one line:

  core-seconds: 12.34 CPU s (user 12.20, sys 0.14; wall 12.40); 16 games, 4567 decisions;
  0.771 CPU s a game, 2.702 CPU s a thousand decisions; peak 812.3 MB

so an arm is read as win share per core-second and not win share alone. Point it at a built
binary (`target/release/pair`), not `cargo run`, or the build is counted. CPU
seconds count every thread of the run; the harness plays one game at a time. `--json OUT`
also writes the numbers as a JSON object. The exit status is the command's, or 2 when its
output has no summary line.
"""
import json
import os
import re
import subprocess
import sys
import tempfile

TIME = "/usr/bin/time"
SUMMARY = re.compile(r"(\d+) games \((\d+) capped, (\d+) stalled, (\d+) decisions\)")


def parse_time(text):
    """(user, sys, wall) seconds from the `-f "%U %S %e"` line: the last line of `text` (the
    time program writes a note above it when the command fails). A fourth field (`%M`, peak
    resident KB) is ignored here: `parse_peak_kb` reads it."""
    lines = [ln for ln in text.strip().splitlines() if ln.strip()]
    if not lines:
        raise ValueError("no timing line")
    user, sys_s, wall = (float(x) for x in lines[-1].split()[:3])
    return user, sys_s, wall


def parse_peak_kb(text):
    """Peak resident KB from the fourth field of the time line, or None for a three-field line."""
    lines = [ln for ln in text.strip().splitlines() if ln.strip()]
    fields = lines[-1].split() if lines else []
    return int(fields[3]) if len(fields) >= 4 else None


def parse_summary(text):
    """(games, decisions) from the last summary line of a pair run's output, or None."""
    found = SUMMARY.findall(text)
    if not found:
        return None
    games, _capped, _stalled, decisions = (int(x) for x in found[-1])
    return games, decisions


def measure(user, sys_s, wall, games, decisions, peak_kb=None):
    """The numbers of one run; a per-game or per-decision figure is None when it divides by 0,
    and `peak_rss_mb` (the run's peak resident memory, `%M` KB over 1024) is None without it."""
    cpu = user + sys_s
    return {
        "peak_rss_mb": None if peak_kb is None else round(peak_kb / 1024, 1),
        "cpu_seconds": round(cpu, 3),
        "user_seconds": user,
        "sys_seconds": sys_s,
        "wall_seconds": wall,
        "games": games,
        "decisions": decisions,
        "per_game": round(cpu / games, 4) if games else None,
        "per_1000_decisions": round(1000 * cpu / decisions, 4) if decisions else None,
    }


def render(m):
    def num(x, fmt):
        return "none" if x is None else format(x, fmt)
    line = ("core-seconds: %.2f CPU s (user %.2f, sys %.2f; wall %.2f); %d games, %d decisions; "
            "%s CPU s a game, %s CPU s a thousand decisions"
            % (m["cpu_seconds"], m["user_seconds"], m["sys_seconds"], m["wall_seconds"], m["games"],
               m["decisions"], num(m["per_game"], ".3f"), num(m["per_1000_decisions"], ".3f")))
    if m.get("peak_rss_mb") is not None:
        line += "; peak %.1f MB" % m["peak_rss_mb"]
    return line


def run(cmd, time_bin=TIME, timeout=None):
    """Runs `cmd` under the time program: (exit status, its stdout, the measure or None).
    After `timeout` seconds the whole process group is killed and subprocess.TimeoutExpired raised."""
    with tempfile.TemporaryDirectory() as tmp:
        tfile = os.path.join(tmp, "time")
        p = subprocess.Popen([time_bin, "-f", "%U %S %e %M", "-o", tfile] + cmd,
                             stdout=subprocess.PIPE, text=True, start_new_session=True)
        try:
            out, _ = p.communicate(timeout=timeout)
        except subprocess.TimeoutExpired:
            os.killpg(p.pid, 9)
            p.communicate()
            raise
        with open(tfile) as f:
            timing = f.read()
    seen = parse_summary(out)
    if seen is None:
        return p.returncode, out, None
    return p.returncode, out, measure(*parse_time(timing), *seen, peak_kb=parse_peak_kb(timing))


def main(argv):
    out = None
    if argv[:1] == ["--json"]:
        if len(argv) < 2:
            print(__doc__, file=sys.stderr)
            return 2
        out, argv = argv[1], argv[2:]
    if argv[:1] == ["--"]:
        argv = argv[1:]
    if not argv or argv[0] in ("-h", "--help"):
        print(__doc__, file=sys.stderr)
        return 2
    if not os.access(TIME, os.X_OK):
        print(f"core-seconds: {TIME} is not here (GNU time is needed)", file=sys.stderr)
        return 2
    code, stdout, m = run(argv)
    sys.stdout.write(stdout)
    if m is None:
        print("core-seconds: the command printed no pair summary line", file=sys.stderr)
        return code or 2
    print(render(m))
    if out:
        with open(out, "w") as f:
            json.dump(m, f, indent=2)
            f.write("\n")
    return code


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
