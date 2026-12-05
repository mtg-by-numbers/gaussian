//! Continuous soak: the batch runner played forever from a persisted cursor,
//! with an evidence bundle for every game that ends wrong. See
//! `docs/bench/methods.md`, "Continuous soak".
//!
//! Work goes in blocks: one table, one seat order, `batch` seeds. A block's
//! rows are checked, their evidence written, the rows appended to `out` and
//! the cursor saved by an atomic rename, in that order, so a kill at any
//! point leaves a cursor that matches `out` (the cursor holds `out`'s length
//! and a start truncates a longer file back to it).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use super::decks::{self, IdsSource, PrepError, Prepared};
use super::evidence::{Bad, Evidence, clean};
use super::game::{Played, Setup, policy_of};
use super::rows::{Row, quote};
use super::runfile::{Run, RunFile, Soak, Table, order_name};
use super::runner::{Cache, Item, Shared, one_game, play_items};
use super::trace::{Trace, install_hook};
use super::{Fail, Opts, commit_of, fail};

/// A finished (or stopped) soak.
pub struct SoakDone {
    /// 0 when every expectation held, else 1.
    pub code: u8,
    pub failures: Vec<String>,
    pub summary: String,
    pub games: u64,
    pub bad: u64,
    /// Table cycles finished by this process.
    pub cycles: u64,
}

/// Where the soak stands; the cursor file.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Cursor {
    commit: String,
    rebase_done: u64,
    table: usize,
    order: usize,
    block_done: u64,
    rows_len: u64,
    next: Vec<u64>,
}

impl Cursor {
    fn fresh(tables: usize) -> Self {
        Cursor {
            commit: String::new(),
            rebase_done: 0,
            table: 0,
            order: 0,
            block_done: 0,
            rows_len: 0,
            next: vec![1; tables],
        }
    }

    fn text(&self) -> String {
        let next: Vec<String> = self.next.iter().map(u64::to_string).collect();
        format!(
            "commit={}\nrebase_done={}\ntable={}\norder={}\nblock_done={}\nrows_len={}\nnext={}\n",
            self.commit,
            self.rebase_done,
            self.table,
            self.order,
            self.block_done,
            self.rows_len,
            next.join(",")
        )
    }

    fn parse(text: &str, tables: usize) -> Result<Self, String> {
        let mut c = Cursor::fresh(tables);
        for l in text.lines() {
            let (k, v) = l.split_once('=').ok_or("a line without `=`")?;
            let num = || v.parse::<u64>().map_err(|e| format!("{k}: {e}"));
            match k {
                "commit" => c.commit = v.to_owned(),
                "rebase_done" => c.rebase_done = num()?,
                "table" => c.table = num()? as usize,
                "order" => c.order = num()? as usize,
                "block_done" => c.block_done = num()?,
                "rows_len" => c.rows_len = num()?,
                "next" => {
                    c.next = v
                        .split(',')
                        .map(|x| x.parse::<u64>().map_err(|e| e.to_string()))
                        .collect::<Result<_, _>>()?;
                }
                _ => return Err(format!("unknown key `{k}`")),
            }
        }
        if c.next.len() != tables || c.table >= tables {
            return Err("the cursor was written for other tables".into());
        }
        Ok(c)
    }

    fn save(&self, path: &Path) -> std::io::Result<()> {
        let tmp = path.with_extension("tmp");
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(self.text().as_bytes())?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)
    }
}

/// One table, prepared.
struct Ctx<'a> {
    table: &'a Table,
    prep: Prepared,
    orders: Vec<[u8; 4]>,
    names: Vec<String>,
    seats: String,
}

/// A bad game with its recording.
struct Found {
    sig: String,
    trace: Trace,
    played: Played,
    wall_ms: u128,
    note: &'static str,
}

fn toolchain() -> String {
    std::process::Command::new("rustc")
        .arg("--version")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map_or_else(|| "unknown".to_owned(), |s| s.trim().to_owned())
}

fn lists_word(t: &Table) -> &'static str {
    match t.lists {
        super::runfile::Lists::Ids => "ids",
        super::runfile::Lists::Names => "names",
    }
}

/// The run file that replays exactly one game.
fn repro(rf: &RunFile, t: &Table, order: &str, seed: u64, expect: &str) -> String {
    let decks: Vec<String> = t.decks.iter().map(|d| quote(d)).collect();
    format!(
        "# Replays one bad game: `play repro.toml`.\n[run]\nname = {}\ndecks = [{}]\nlists = \"{}\"\nstandins = {}\norders = [{}]\nseeds = [{seed}, {seed}]\ncap = {}\nout = \"repro.jsonl\"\n\n[[seat]]\npolicy = {}\n\n[expect]\n{expect}",
        quote(&format!("repro-{}-{order}-{seed}", t.name)),
        decks.join(", "),
        lists_word(t),
        t.standins,
        quote(order),
        rf.run.cap,
        quote(&t.seats[0].policy),
    )
}

/// The signature of a bad game, from its recording.
fn signature(row: &Row, p: &Played, t: &Trace) -> String {
    match row.outcome.as_str() {
        "panic" => format!(
            "panic:{}",
            clean(t.panic.as_ref().map_or("unknown", |p| &p.site))
        ),
        "deccap" => match t.cycle() {
            Some((s, len)) => {
                let l = t.lines[s];
                format!("loop:k{}t{}n{}:p{len}", l.kind, l.topic, l.count)
            }
            None => "loop:nocycle".to_owned(),
        },
        "error" => format!("error:{}", clean(p.message.as_deref().unwrap_or("none"))),
        _ => "alloc".to_owned(),
    }
}

#[allow(clippy::disallowed_methods)]
fn traced(sh: &Shared, cache: &mut Cache, row: &Row, o: usize) -> (Played, Trace, u128) {
    let started = std::time::Instant::now();
    let mut t = Trace::default();
    let it = Item {
        idx: 0,
        order: o,
        seed: row.seed,
    };
    let p = one_game(sh, cache, &it, Some(&mut t));
    (p, t, started.elapsed().as_millis())
}

/// Checks one played game: a bad outcome or allocation, or (every
/// `replay_every`th ended game, `nth` counting from 1) a replay that differs.
fn check(
    sh: &Shared,
    cache: &mut Cache,
    row: &Row,
    o: usize,
    nth: u64,
    every: u64,
) -> Option<Found> {
    let bad = matches!(row.outcome.as_str(), "deccap" | "panic" | "error") || row.allocs > 0;
    if bad {
        let (p, t, wall_ms) = traced(sh, cache, row, o);
        if p.outcome != row.outcome && row.allocs == 0 {
            let sig = format!("replay:{}-not-reproduced", row.outcome);
            return Some(Found {
                sig,
                trace: t,
                played: p,
                wall_ms,
                note: "replay",
            });
        }
        let sig = signature(row, &p, &t);
        let note = if row.allocs > 0 && row.outcome == "ended" {
            "alloc"
        } else {
            "bad"
        };
        return Some(Found {
            sig,
            trace: t,
            played: p,
            wall_ms,
            note,
        });
    }
    if row.outcome != "ended" || !nth.is_multiple_of(every) {
        return None;
    }
    let (a, ta, wall_ms) = traced(sh, cache, row, o);
    let (_, tb, _) = traced(sh, cache, row, o);
    let sig = if a.outcome != row.outcome || a.hash != row.hash {
        "replay:hash".to_owned()
    } else if let Some((_, kind)) = ta.first_diff(&tb) {
        format!("replay:ev{kind}")
    } else if ta.chain != tb.chain {
        "replay:chain".to_owned()
    } else {
        return None;
    };
    Some(Found {
        sig,
        trace: ta,
        played: a,
        wall_ms,
        note: "replay",
    })
}

fn meta(
    rf: &RunFile,
    commit: &str,
    tc: &str,
    t: &Table,
    order: &str,
    row: &Row,
    f: &Found,
) -> String {
    format!(
        "{{\"commit\":{},\"toolchain\":{},\"run\":{},\"table\":{},\"order\":{},\"seed\":{},\"seats\":{},\"outcome\":{},\"kind\":{},\"signature\":{},\"decisions\":{},\"turns\":{},\"allocs\":{},\"wall_ms\":{},\"message\":{}}}\n",
        quote(commit),
        quote(tc),
        quote(&rf.run.name),
        quote(&t.name),
        quote(order),
        row.seed,
        quote(&row.seats),
        quote(&row.outcome),
        quote(f.note),
        quote(&f.sig),
        row.decisions,
        row.turns,
        f.played.allocs.max(row.allocs),
        f.wall_ms,
        quote(row.message.as_deref().unwrap_or(""))
    )
}

#[derive(Default)]
struct Totals {
    games: u64,
    bad: u64,
    loops: u64,
    panics: u64,
    errors: u64,
    allocs: u64,
    replays: u64,
    cycles: u64,
}

fn resolve(dir: &Path, p: &Path) -> PathBuf {
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        dir.join(p)
    }
}

fn io_fail(p: &Path, e: &std::io::Error) -> Fail {
    Fail {
        code: 1,
        msg: format!("{}: {e}", p.display()),
    }
}

/// Plays the soak: forever, or until a stop request or `stop_after_cycles`.
#[allow(clippy::disallowed_methods)]
pub fn soak(rf: &RunFile, opts: &Opts, ids: IdsSource<'_>) -> Result<SoakDone, Fail> {
    let started = std::time::Instant::now();
    let Some(cfg) = rf.soak.as_ref() else {
        return fail(2, "not a continuous run file");
    };
    let Some(dir) = opts.soak_dir.as_deref() else {
        return fail(
            2,
            "continuous mode needs GX_SOAK_DIR (it never writes into the repository)",
        );
    };
    let out = resolve(dir, &rf.run.out);
    let cursor_path = resolve(dir, &cfg.cursor);
    let mut ctxs: Vec<Ctx> = Vec::new();
    for t in &cfg.tables {
        let run = Run {
            name: t.name.clone(),
            decks: t.decks.clone(),
            lists: t.lists,
            standins: t.standins,
            orders: t.orders.clone(),
            seeds: (1, 1),
            cap: rf.run.cap,
            metrics: false,
            max_turns: rf.run.max_turns,
            swap: false,
            record: rf.run.record,
            game: rf.run.game,
            out: out.clone(),
        };
        let prep = match decks::prepare(&run, ids) {
            Ok(p) => p,
            Err(PrepError::Absent) => {
                return fail(3, format!("card data missing: {}", gx_front::ogram::ABSENT));
            }
            Err(PrepError::Bad(m)) => return fail(2, format!("table {}: {m}", t.name)),
        };
        let orders = t.orders.list();
        ctxs.push(Ctx {
            table: t,
            prep,
            names: orders.iter().map(order_name).collect(),
            orders,
            seats: t
                .seats
                .iter()
                .map(|s| s.policy.as_str())
                .collect::<Vec<_>>()
                .join(","),
        });
    }
    let commit = commit_of(rf.path.parent().unwrap_or(Path::new(".")));
    let tc = toolchain();
    for p in [&out, &cursor_path] {
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).map_err(|e| io_fail(d, &e))?;
        }
    }
    let mut cur = match std::fs::read_to_string(&cursor_path) {
        Ok(t) => Cursor::parse(&t, ctxs.len()).map_err(|m| Fail {
            code: 2,
            msg: format!("{}: {m}", cursor_path.display()),
        })?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Cursor::fresh(ctxs.len()),
        Err(e) => return Err(io_fail(&cursor_path, &e)),
    };
    let len = std::fs::metadata(&out).map_or(0, |m| m.len());
    let no_cursor = !cursor_path.exists();
    if len < cur.rows_len || (no_cursor && len > 0) {
        return fail(
            2,
            format!(
                "{}: does not match its cursor; move it aside",
                out.display()
            ),
        );
    }
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&out)
        .map_err(|e| io_fail(&out, &e))?;
    file.set_len(cur.rows_len).map_err(|e| io_fail(&out, &e))?;
    let mut out_file = file;
    let mut ev = Evidence::open(&resolve(dir, &cfg.evidence), cfg.evidence_max_mb)
        .map_err(|e| io_fail(dir, &e))?;
    install_hook();
    if cur.commit != commit {
        cur.commit.clone_from(&commit);
        cur.rebase_done = 0;
        cur.block_done = 0;
        cur.table = 0;
        cur.order = 0;
    }
    let plan: Vec<(usize, usize)> = if cfg.rebase_seeds == 0 {
        Vec::new()
    } else {
        ctxs.iter()
            .enumerate()
            .flat_map(|(t, c)| (0..c.orders.len()).map(move |o| (t, o)))
            .collect()
    };
    let stop = AtomicBool::new(false);
    let mut caches: Vec<Cache> = ctxs.iter().map(|_| None).collect();
    let mut tot = Totals::default();
    let mut stopped = false;
    while !stopped {
        let rebasing = (cur.rebase_done as usize) < plan.len();
        let (t, o, seeds) = if rebasing {
            let (t, o) = plan[cur.rebase_done as usize];
            (t, o, (1, cfg.rebase_seeds))
        } else {
            let t = cur.table;
            (t, cur.order, (cur.next[t], cur.next[t] + cfg.batch - 1))
        };
        let c = &ctxs[t];
        let sh = Shared {
            prep: &c.prep,
            orders: &c.orders,
            order_names: &c.names,
            cap: rf.run.cap,
            policies: super::policies(),
            setup: Setup {
                policy: policy_of(&c.seats).map_err(|m| Fail { code: 2, msg: m })?,
                ..Setup::default()
            },
            commit: &commit,
            seats: &c.seats,
            swap: None,
            stop: Some(&stop),
            fault: opts.fault_panic_at,
        };
        let items: Vec<Item> = (seeds.0..=seeds.1)
            .enumerate()
            .skip(cur.block_done as usize)
            .map(|(i, seed)| Item {
                idx: i,
                order: o,
                seed,
            })
            .collect();
        let mut seen = 0u64;
        let rows = play_items(&sh, &items, opts.workers.max(1), &mut |_| {
            seen += 1;
            tot.games += 1;
            if opts.stop_after_games.is_some_and(|n| tot.games >= n)
                || (seen.is_multiple_of(32) && dir.join("STOP").exists())
            {
                stop.store(true, Ordering::Relaxed);
            }
        });
        let order = c.names[o].as_str();
        for (i, r) in rows.iter().enumerate() {
            let nth = cur.block_done + i as u64 + 1;
            match r.outcome.as_str() {
                "deccap" => tot.loops += 1,
                "panic" => tot.panics += 1,
                "error" => tot.errors += 1,
                _ => {}
            }
            tot.allocs += u64::from(r.allocs > 0);
            if let Some(f) = check(&sh, &mut caches[t], r, o, nth, cfg.replay_every) {
                tot.bad += 1;
                tot.replays += u64::from(f.note == "replay");
                let expect = match r.outcome.as_str() {
                    "deccap" => "loops = 1\n",
                    "panic" => "panics = 1\n",
                    "error" => "errors = 1\n",
                    _ => "",
                };
                ev.record(&Bad {
                    sig: f.sig.clone(),
                    commit: &commit,
                    table: &c.table.name,
                    order,
                    seed: r.seed,
                    meta: meta(rf, &commit, &tc, c.table, order, r, &f),
                    repro: repro(rf, c.table, order, r.seed, expect),
                    trace: &f.trace,
                    whole_trace: r.outcome == "deccap",
                })
                .map_err(|e| io_fail(dir, &e))?;
            }
        }
        let text: String = rows.iter().map(|r| r.to_json() + "\n").collect();
        out_file
            .write_all(text.as_bytes())
            .map_err(|e| io_fail(&out, &e))?;
        out_file.sync_data().map_err(|e| io_fail(&out, &e))?;
        cur.rows_len += text.len() as u64;
        let complete = rows.len() == items.len();
        if complete {
            cur.block_done = 0;
            if rebasing {
                cur.rebase_done += 1;
            } else {
                cur.order += 1;
                if cur.order == c.orders.len() {
                    cur.order = 0;
                    cur.next[t] += cfg.batch;
                    cur.table = (t + 1) % ctxs.len();
                    tot.cycles += 1;
                }
            }
        } else {
            cur.block_done += rows.len() as u64;
        }
        cur.save(&cursor_path)
            .map_err(|e| io_fail(&cursor_path, &e))?;
        println!(
            "BLOCK {{\"commit\":{},\"table\":{},\"order\":{},\"rebase\":{},\"games\":{},\"bad\":{}}}",
            quote(&commit),
            quote(&c.table.name),
            quote(order),
            rebasing,
            rows.len(),
            tot.bad
        );
        stopped = stop.load(Ordering::Relaxed)
            || cfg
                .stop_after_cycles
                .is_some_and(|n| tot.cycles >= n && complete && !rebasing);
    }
    Ok(finish(
        rf,
        cfg,
        &commit,
        &tot,
        started.elapsed().as_millis(),
        stop.load(Ordering::Relaxed),
    ))
}

fn finish(
    rf: &RunFile,
    _cfg: &Soak,
    commit: &str,
    t: &Totals,
    wall_ms: u128,
    stopped: bool,
) -> SoakDone {
    let mut failures = Vec::new();
    let mut want = |name: &str, want: Option<u64>, got: u64| {
        if want.is_some_and(|w| w != got) {
            failures.push(format!("FAIL {name} = {}: got {got}", want.unwrap_or(0)));
        }
    };
    want("loops", rf.expect.loops, t.loops);
    want("panics", rf.expect.panics, t.panics);
    want("errors", rf.expect.errors, t.errors);
    want("replay_mismatches", rf.expect.replay_mismatches, t.replays);
    let summary = format!(
        "{{\"mode\":\"continuous\",\"commit\":{},\"cycles\":{},\"games\":{},\"bad\":{},\"loops\":{},\"panics\":{},\"errors\":{},\"allocs\":{},\"replay_mismatches\":{},\"stopped\":{stopped},\"wall_ms\":{wall_ms}}}",
        quote(commit),
        t.cycles,
        t.games,
        t.bad,
        t.loops,
        t.panics,
        t.errors,
        t.allocs,
        t.replays
    );
    SoakDone {
        code: u8::from(!failures.is_empty()),
        failures,
        summary,
        games: t.games,
        bad: t.bad,
        cycles: t.cycles,
    }
}
