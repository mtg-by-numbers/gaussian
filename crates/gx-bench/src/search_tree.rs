// A searched decision at a budget, included by `transition.rs` after
// `search_sim_cmdr.rs` (`CmdrW`, `cw_start`, `cw_list`, `cw_apply`, `N`, `St`,
// `Dv`, `Scratch`, `armed`, `Missing`, `real_cmdr`, `RealCmdr`, `PolCtx`,
// `answer_with_names`, `Program` in scope). Four seats only: the tree's slabs
// and its world maker are the four-seat layout's.
//
// The definition is `gx_search::tree`'s (SR2B): one measured unit is one
// *searched decision at a simulation budget*, not a rollout from a root at a
// fixed depth. Cost grows with the budget because a deeper tree replays longer
// lines, so a row per budget (64, 100, 400 simulations) is the measurement of
// what search will cost; the rollout rows of `search_sim_cmdr.rs` answer a
// different question and stay as they are.
//
// The game that supplies the roots is `search_sim_cmdr.rs`'s (`real_cmdr::
// load_fixed`, seed 3, automatic payment) with one change: every seat answers
// with `Heuristic` (D-SR4), the tree's base policy, pulling `chars` for it. A
// searched decision is then measured in the game the tree actually walks, not
// in a game the base policy never plays.
//
// Roots: every `TREE_EVERY` decisions, the first decision that is a searched
// point for its answering seat (SR1B's rule, `sim::walk::searched`) is a root,
// up to `TREE_ROOTS` of them, and none after turn `TREE_TURNS`. A searched
// point is never a mulligan (the rule does not name `DecisionKind::Mulligan`),
// so the mulligan round supplies no root.

use gx_alloc::check::{self, lookup};
use gx_policy::Heuristic;
use gx_policy::seed as pseed;
use gx_search::determinise::{Redeal, world_seed};
use gx_search::sim::walk::searched;
use gx_search::sim::{CODES, Config, Never, Root, SearchCtx};
use gx_search::tree::{Outcome as TOut, Searcher};

/// Every this many decisions of the game, the next one that is a searched
/// point of its answering seat is a root.
const TREE_EVERY: u64 = 50;
/// At most this many roots from one game (D-SEARCH8's budget: a pass of roots
/// is one Callgrind run).
const TREE_ROOTS: usize = 16;
/// Turns the game that supplies the roots may run.
const TREE_TURNS: u32 = 40;

/// The budgets measured: one searched decision at 64, 100 and 400 simulations.
pub const TREE_BUDGETS: [u32; 3] = [64, 100, 400];

/// One root: the position, the decision that is a searched point and its legal
/// list, plus the decision answered just before it (the tree tells a
/// declaration's first decision from a later one by it).
struct TRoot {
    g: Box<St>,
    d: Box<Dv>,
    dec: Decision,
    prev: Option<Decision>,
    codes: Vec<u32>,
    /// Its decision index in the game (the report).
    at: u64,
    /// The game's turn at it (the report).
    turn: u32,
}

/// The Commander game the roots come from, its roots, and the working world
/// the redeal row forks into.
pub struct TreeCmdr {
    cmdr: RealCmdr,
    roots: Vec<TRoot>,
    w: CmdrW,
}

impl TreeCmdr {
    /// Plays the Commander game with `Heuristic` at every seat and takes its
    /// roots. `Ok(None)` when the card release is absent.
    pub fn new() -> Result<Option<Self>, Error> {
        if N != 4 {
            return Err(Error::at("search_tree_cmdr", "four-seat decks only"));
        }
        let cmdr = match real_cmdr::load_fixed() {
            Ok(c) => c,
            Err(Missing::Absent) => {
                eprintln!("search_tree_cmdr: SKIP: {}", gx_front::ogram::ABSENT);
                return Ok(None);
            }
            Err(e) => return Err(Error::at("real cards", e)),
        };
        let mut w = CmdrW::new();
        let mut pols = [Heuristic::new(); N];
        let mut ords = [0u32; N];
        let mut roots: Vec<TRoot> = Vec::new();
        let mut codes = [0u32; CODES];
        let mut o = Outcome::Decision(cw_start(&mut w, &cmdr)?);
        let mut prev: Option<Decision> = None;
        let (mut at, mut next) = (0u64, 0u64);
        while let Outcome::Decision(d) = o {
            let turn = EmitStore::regions(&mut *w.g).turn_plan.turn_no;
            if turn > TREE_TURNS || roots.len() >= TREE_ROOTS {
                break;
            }
            let before = prev.map(|p| (p.kind, p.answerer, p.frame));
            if at >= next && searched(&d, before) {
                let n = cw_list(&mut w, &cmdr, &d, &mut codes);
                if n >= 2 {
                    roots.push(TRoot {
                        g: Box::new(*w.g),
                        d: Box::new(*w.d),
                        dec: d,
                        prev,
                        codes: codes[..n].to_vec(),
                        at,
                        turn,
                    });
                    next = at + TREE_EVERY;
                }
            }
            prev = Some(d);
            at += 1;
            let s = usize::from(d.answerer);
            let cx = PolCtx {
                seed: SEED,
                seat: d.answerer,
                ordinal: ords[s],
                turn,
            };
            ords[s] = ords[s].saturating_add(1);
            let n = cw_list(&mut w, &cmdr, &d, &mut codes);
            let chars = match gx_view::chars::pull(&*w.g, &mut *w.d, &cmdr.book, &mut *w.x) {
                Ok(_) => Some(gx_view::derive::Buffer::view(&*w.d)),
                Err(_) => None,
            };
            let ans = answer_with_names(
                &mut pols[s],
                &mut *w.g,
                chars,
                &d,
                &codes[..n],
                &cx,
                cmdr.book.choosable_names(),
            );
            o = cw_apply::<NoJournal>(&mut w, &cmdr, &d, ans)?;
        }
        Ok(Some(Self { cmdr, roots, w }))
    }

    /// The number of roots the game gave.
    pub fn roots(&self) -> usize {
        self.roots.len()
    }

    /// The program the game plays.
    fn program(&self) -> &dyn Program {
        &self.cmdr.book
    }

    /// Root `r`, as a search root.
    fn root(&self, r: usize) -> Result<Root<'_>, Error> {
        let x = self
            .roots
            .get(r)
            .ok_or_else(|| Error::at("search_tree_cmdr", r))?;
        Ok(Root::new(&x.g, &x.d, self.program(), x.dec, &x.codes).after(x.prev.as_ref()))
    }

    /// The decision seed of unit `i` from root `r`: `decision_seed(3, seat, i)`
    /// with the root's answering seat.
    fn cx(&self, r: usize, i: u64) -> SearchCtx {
        let seat = self.roots.get(r).map_or(0, |x| x.dec.answerer);
        SearchCtx {
            seed: pseed::decision_seed(SEED, seat, i),
        }
    }
}

/// The simulations one unit of `search_tree_cmdr_s<S>` runs.
fn cfg(sims: u32) -> Config {
    cfg_with(sims, |_| {})
}

/// `cfg(sims)` with one knob changed by `f`.
fn cfg_with(sims: u32, f: fn(&mut Config)) -> Config {
    let mut c = Config {
        sims,
        ..Config::DEFAULT
    };
    f(&mut c);
    c
}

/// One searched decision per unit at budget `sims`: unit `i` searches root
/// `i mod roots` with a fresh decision seed. The searcher is built once, so
/// the counted body carries no construction.
fn tree_run(cfg: &Config, n: u64) -> Result<Run, Error> {
    let Some(tc) = TreeCmdr::new()? else {
        return Ok(Run::default());
    };
    let roots = tc.roots();
    if roots == 0 {
        return Err(Error::at("search_tree_cmdr", "no root"));
    }
    let mut s = Searcher::new(tc.program());
    armed(|| {
        let mut work = 0u64;
        for i in 0..n {
            let r = (i % roots as u64) as usize;
            let o = s.run(&tc.root(r)?, &tc.cx(r, i), cfg, &mut Never);
            work += o.decisions;
        }
        Ok(work)
    })
}

/// `search_tree_cmdr_s64`: one searched decision at 64 simulations.
pub fn search_tree_cmdr_s64(n: u64) -> Result<Run, Error> {
    tree_run(&cfg(64), n)
}
/// `search_tree_cmdr_s100`: one searched decision at 100 simulations.
pub fn search_tree_cmdr_s100(n: u64) -> Result<Run, Error> {
    tree_run(&cfg(100), n)
}
/// `search_tree_cmdr_s100_held8`: one searched decision at 100 simulations
/// over eight held worlds (`Config::worlds = 8`).
pub fn search_tree_cmdr_s100_held8(n: u64) -> Result<Run, Error> {
    tree_run(&cfg_with(100, |c| c.worlds = 8), n)
}
/// `search_tree_cmdr_s100_skip`: one searched decision at 100 simulations
/// with `Config::skip_pass`.
pub fn search_tree_cmdr_s100_skip(n: u64) -> Result<Run, Error> {
    tree_run(&cfg_with(100, |c| c.skip_pass = true), n)
}
/// `search_tree_cmdr_s100_opp0`: one searched decision at 100 simulations
/// with the opponents' nodes off (`Config::opponent_nodes = false`).
pub fn search_tree_cmdr_s100_opp0(n: u64) -> Result<Run, Error> {
    tree_run(&cfg_with(100, |c| c.opponent_nodes = false), n)
}
/// `search_tree_cmdr_s400`: one searched decision at 400 simulations.
pub fn search_tree_cmdr_s400(n: u64) -> Result<Run, Error> {
    tree_run(&cfg(400), n)
}

/// `search_redeal_cmdr`: one determinised world of a root, the stage every
/// simulation of every budget pays first.
pub fn search_redeal_cmdr(n: u64) -> Result<Run, Error> {
    let Some(mut tc) = TreeCmdr::new()? else {
        return Ok(Run::default());
    };
    let roots = tc.roots();
    if roots == 0 {
        return Err(Error::at("search_redeal_cmdr", "no root"));
    }
    let mut rd = Redeal::new();
    armed(|| {
        let mut work = 0u64;
        for i in 0..n {
            let r = (i % roots as u64) as usize;
            let (g, d) = (&mut tc.w.g, &mut tc.w.d);
            let x = &tc.roots[r];
            rd.world(&x.g, &x.d, g, d, x.dec.answerer, world_seed(SEED, i as u32))
                .map_err(|e| Error::at("search_redeal_cmdr", e))?;
            work += 1;
        }
        Ok(work)
    })
}

/// What `search_tree_cmdr_reuse` saw: the second run's allocations and both
/// runs' outcomes.
pub struct Reuse {
    /// Allocations the second run made outside a signed scope.
    pub unscoped: u32,
    /// `search.node` allocations the second run made.
    pub allocs: u64,
    /// `search.node` bytes the second run took.
    pub bytes: u64,
    /// The warming run's outcome.
    pub first: TOut,
    /// The second run's outcome.
    pub second: TOut,
}

/// The tree's allocation contract: a first run at `sims` warms the slabs and a
/// second run at the same budget allocates nothing at all. `Ok(None)` when the
/// release is absent.
pub fn search_tree_cmdr_reuse(sims: u32) -> Result<Option<Reuse>, Error> {
    let Some(tc) = TreeCmdr::new()? else {
        return Ok(None);
    };
    let mut s = Searcher::new(tc.program());
    let cfg = cfg(sims);
    let (root, cx) = (tc.root(0)?, tc.cx(0, 0));
    let first = s.run(&root, &cx, &cfg, &mut Never);
    let node = lookup("search.node");
    let (a0, b0) = check::counters(node);
    let guard = check::arm();
    let second = s.run(&root, &cx, &cfg, &mut Never);
    let unscoped = guard.disarm();
    let (a1, b1) = check::counters(node);
    Ok(Some(Reuse {
        unscoped,
        allocs: a1 - a0,
        bytes: b1 - b0,
        first,
        second,
    }))
}

/// Every root searched at `sims`, in root order: what the report prints and
/// what the test reads. `Ok(None)` when the release is absent.
pub fn search_tree_cmdr_roots(sims: u32) -> Result<Option<Vec<(usize, TOut)>>, Error> {
    let Some(tc) = TreeCmdr::new()? else {
        return Ok(None);
    };
    let mut s = Searcher::new(tc.program());
    let cfg = cfg(sims);
    let mut out = Vec::with_capacity(tc.roots());
    for r in 0..tc.roots() {
        out.push((r, s.run(&tc.root(r)?, &tc.cx(r, 0), &cfg, &mut Never)));
    }
    Ok(Some(out))
}

/// The FNV-1a fold of one `u64`.
fn tfold(mut h: u64, v: u64) -> u64 {
    for b in v.to_le_bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// The seed of every `Outcome` hash.
const HASH0: u64 = 0xcbf2_9ce4_8422_2325;

/// The hash of one search's whole `Outcome`: a later exact change of the tree
/// that leaves the answers alone leaves it unchanged.
fn thash(o: &TOut) -> u64 {
    let mut h = HASH0;
    for v in [
        u64::from(o.choice),
        u64::from(o.base),
        u64::from(o.searched),
        u64::from(o.variant.map_or(0xffu8, |v| v as u8)),
        u64::from(o.sims),
        u64::from(o.scored),
        u64::from(o.refused_mark),
        u64::from(o.refused_list),
        u64::from(o.stalled),
        u64::from(o.capped),
        u64::from(o.cut),
        u64::from(o.diverged),
        u64::from(o.macro_failed),
        u64::from(o.raw_keyed),
        u64::from(o.nodes),
        u64::from(o.max_depth),
        o.decisions,
        o.replayed,
        o.turns,
        u64::from(o.stopped),
        u64::from(o.root_n),
    ] {
        h = tfold(h, v);
    }
    for k in o.root_keys {
        h = tfold(h, k.0);
    }
    for v in o.root_visits {
        h = tfold(h, u64::from(v));
    }
    for v in o.root_value {
        h = tfold(h, v as u64);
    }
    h
}

/// The report's header: the game's roots.
fn tree_report_roots(out: &mut String, tc: &TreeCmdr) {
    use core::fmt::Write as _;
    let roots = tc.roots();
    let _ = writeln!(out, "roots {roots} every {TREE_EVERY} budgets {TREE_BUDGETS:?}");
    for (r, x) in tc.roots.iter().enumerate() {
        let _ = writeln!(
            out,
            "root {r} at {} kind {} turn {} seat {} codes {}",
            x.at,
            x.dec.kind as u8,
            x.turn,
            x.dec.answerer,
            x.codes.len()
        );
    }
}

/// One budget's block: every root's counters and `Outcome` hash, then the
/// budget's line on the three clocks and its replay share. Returns
/// `(sims, decisions, replayed, refusals and stalls)`.
fn tree_report_budget(
    out: &mut String,
    tc: &TreeCmdr,
    s: &mut Searcher<'_>,
    sims: u32,
) -> Result<(u64, u64, u64, u64), Error> {
    use core::fmt::Write as _;
    let cfg = cfg(sims);
    let roots = tc.roots();
    let mut fold = HASH0;
    let (mut n_sims, mut decisions, mut replayed) = (0u64, 0u64, 0u64);
    let (mut turns, mut depth) = (0u64, 0u64);
    let (mut refused, mut stalled) = (0u64, 0u64);
    for r in 0..roots {
        let o = s.run(&tc.root(r)?, &tc.cx(r, 0), &cfg, &mut Never);
        let h = thash(&o);
        fold = tfold(fold, h);
        let _ = writeln!(
            out,
            "budget {sims} root {r} kind {} choice {} base {} sims {} refused_mark {} \
             refused_list {} stalled {} capped {} diverged {} cut {} macro_failed {} \
             raw_keyed {} nodes {} max_depth {} outcome {h:016x}",
            tc.roots[r].dec.kind as u8,
            o.choice,
            o.base,
            o.sims,
            o.refused_mark,
            o.refused_list,
            o.stalled,
            o.capped,
            o.diverged,
            o.cut,
            o.macro_failed,
            o.raw_keyed,
            o.nodes,
            o.max_depth
        );
        n_sims += u64::from(o.sims);
        decisions += o.decisions;
        replayed += o.replayed;
        turns += o.turns;
        depth += u64::from(o.max_depth);
        refused += u64::from(o.refused_mark + o.refused_list);
        stalled += u64::from(o.stalled);
    }
    let per = n_sims.max(1) as f64;
    let _ = writeln!(
        out,
        "budget {sims} total sims {n_sims} decisions {decisions} replayed {replayed} \
         turns {turns} tree_edges_per_root {:.2} decisions_per_sim {:.2} \
         turns_per_sim {:.3} replay_share {:.4} refused {refused} stalled {stalled} \
         hash {fold:016x}",
        depth as f64 / roots.max(1) as f64,
        decisions as f64 / per,
        turns as f64 / per,
        replayed as f64 / decisions.max(1) as f64,
    );
    Ok((n_sims, decisions, replayed, refused + stalled))
}

/// The redeal's own line: one world a root, the pass every simulation of every
/// budget pays first.
fn tree_report_redeal(out: &mut String, tc: &mut TreeCmdr, roots: usize) {
    use core::fmt::Write as _;
    let mut rd = Redeal::new();
    let (mut hidden, mut moved, mut blanked, mut refused) = (0u64, 0u64, 0u64, 0u64);
    for i in 0..roots as u64 {
        let r = (i % roots as u64) as usize;
        let (g, d) = (&mut tc.w.g, &mut tc.w.d);
        let x = &tc.roots[r];
        match rd.world(&x.g, &x.d, g, d, x.dec.answerer, world_seed(SEED, i as u32)) {
            Ok(dealt) => {
                hidden += u64::from(dealt.hidden);
                moved += u64::from(dealt.moved);
                blanked += u64::from(dealt.links_blanked);
            }
            Err(_) => refused += 1,
        }
    }
    let _ = writeln!(
        out,
        "redeal worlds {roots} refused {refused} hidden {hidden} moved {moved} \
         links_blanked {blanked}"
    );
}

/// The tree's report (`gx-bench --search-tree-cmdr`): per root and budget what
/// the search decided and what it saw, the leaf's depth on three clocks per
/// simulation, the replay share, and one `Outcome` hash per root. `Ok(None)`
/// when the release is absent.
pub fn search_tree_cmdr_report() -> Result<Option<String>, Error> {
    use core::fmt::Write as _;
    let Some(mut tc) = TreeCmdr::new()? else {
        return Ok(None);
    };
    let mut out = String::new();
    tree_report_roots(&mut out, &tc);
    let roots = tc.roots();
    let mut s = Searcher::new(tc.program());
    let (mut tot_sims, mut tot_fail, mut tot_replayed, mut tot_decisions) = (0u64, 0u64, 0u64, 0u64);
    for sims in TREE_BUDGETS {
        let (n_sims, decisions, replayed, fail) = tree_report_budget(&mut out, &tc, &mut s, sims)?;
        tot_sims += n_sims;
        tot_decisions += decisions;
        tot_replayed += replayed;
        tot_fail += fail;
    }
    tree_report_redeal(&mut out, &mut tc, roots);
    let _ = writeln!(
        out,
        "totals roots {roots} budgets {} sims {tot_sims} decisions {tot_decisions} \
         replayed {tot_replayed} replay_share {:.4} refusals_and_stalls {tot_fail}",
        TREE_BUDGETS.len(),
        tot_replayed as f64 / tot_decisions.max(1) as f64,
    );
    Ok(Some(out))
}
