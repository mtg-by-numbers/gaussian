"""Per-game instructions ((I(G2) - I(G1)) / (G2 - G1), every repeat pair), peak RSS and per-game turns/decisions
from logs/ written by measure.sh. Prints TSV; every number traces to a file named in its row."""
import glob, json, os, re
L = os.path.join(os.path.dirname(os.path.abspath(__file__)), "logs")
G1, G2 = int(os.environ.get("G1", 100)), int(os.environ.get("G2", 300))
def ir(f):
    for ln in open(f):
        p = ln.strip().split(",")
        if len(p) > 2 and p[2].startswith("instructions"):
            return int(p[0])
def last_json(f):
    return json.loads(open(f).read().strip().splitlines()[-1])
def rss(f):
    m = re.search(r"Maximum resident set size \(kbytes\): (\d+)", open(f).read())
    return int(m[1]) if m else None
keys = sorted({os.path.basename(f).rsplit(".G", 1)[0] for f in glob.glob(f"{L}/*.G{G2}.r1.perf")})
print("config\treps\tinstr_per_game\tspread_pct\tpeak_rss_MB\tturns_per_game\tdecisions_per_game\tgames_check\tfiles")
for k in keys:
    per = []
    for r in range(1, 10):
        a, b = f"{L}/{k}.G{G1}.r{r}.perf", f"{L}/{k}.G{G2}.r{r}.perf"
        if os.path.exists(a) and os.path.exists(b):
            per.append((ir(b) - ir(a)) / (G2 - G1))
    j2, j1 = last_json(f"{L}/{k}.G{G2}.r1.stdout"), last_json(f"{L}/{k}.G{G1}.r1.stdout")
    turns = (j2.get("turns", 0) - j1.get("turns", 0)) / (G2 - G1) if "turns" in j2 else None
    dk = "decisions" if "decisions" in j2 else "physical_decisions"
    dec = (j2[dk] - j1[dk]) / (G2 - G1)
    games = f"{j1.get('games')}/{j2.get('games')}" + (f" natural {j1.get('natural')}/{j2.get('natural')}" if "natural" in j2 else "")
    mem = rss(f"{L}/{k}.G{G2}.mem.time") if os.path.exists(f"{L}/{k}.G{G2}.mem.time") else None
    mean = sum(per) / len(per)
    spread = 100 * (max(per) - min(per)) / mean
    print(f"{k}\t{len(per)}\t{mean:,.0f}\t{spread:.3f}\t{mem / 1024 if mem else float('nan'):.1f}\t"
          f"{turns if turns is None else round(turns, 2)}\t{dec:,.1f}\t{games}\t{k}.G{{{G1},{G2}}}.r*.perf")
