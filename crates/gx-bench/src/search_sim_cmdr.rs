// The search sim at one layout, over roots of the four-seat Commander game,
// included by `transition.rs` after `search_sim.rs` (RealWorld, St, Dv, N in
// scope). The definition is `search_sim.rs`'s (docs/bench/methods.md, "Search
// sim"): roots every `SIM_EVERY` common decisions with two or more common
// actions, `SIM_PER_ROOT` simulations a root, action `j mod n` in canonical
// key order, a rollout of D common decisions answered by the game's policy,
// the leaf's lives, both children (an undo mark rolled back and a live-bytes
// fork discarded). Only the game the roots come from changes: the four-seat
// Commander game of `policy_cost` (`real_cmdr::load_fixed`, seed 3, automatic
// payment, `gx_policy::Fixed` answering through `answer_with_names`), where
// the activated-ability walk is half of a decision instead of 7% of it.
//
// Reuses `search_sim.rs`'s `Child`, `Leaf`, `sim_key`, `sim_fold`, `sim_at`
// and the `SIM_*` constants directly (same module), so the two sims share one
// definition; nothing here is copied from `search_sim.rs` but the root
// collection's canonical ordering, which lists through the Commander world's
// own policy call.

use crate::policy_cost::SEED;
use crate::real::Missing;
use crate::real_cmdr::{self, RealCmdr};
use gx_core::control::commander;
use gx_policy::{Ctx as PolCtx, Fixed, Policy as PolTrait, answer_with_names};
use gx_prog::format::FormatId;
use gx_state::journal::MarkHandle;
use gx_view::ce::part::Program;

/// The Commander world: store, `derived`, the caller's `Scratch`.
struct CmdrW {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    /// The answer listing's buffer, zeroed once: a fresh `[0u32; 1024]` each
    /// decision cost 4 KB of zeroing (D-PERF-ZERO), harness cost the rows read
    /// as engine cost. `cw_list` writes the `n` entries the policy reads.
    codes: Box<[u32; 1024]>,
}

impl CmdrW {
    fn new() -> Self {
        Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            codes: Box::new([0; 1024]),
        }
    }
}

/// The policy's state at a decision: each seat's `Fixed` memory and its
/// ordinal (the count of decisions it has answered). Saved with a root and
/// restored with a simulation, so a rollout answers the same whatever ran
/// before it.
#[derive(Clone, Copy)]
struct Pols {
    fixed: [Fixed; N],
    ords: [u32; N],
}

impl Pols {
    fn fresh() -> Self {
        let mut fixed: [Fixed; N] = [Fixed::plain(); N];
        for (s, p) in fixed.iter_mut().enumerate() {
            p.reset(SEED, s as u8);
        }
        Self {
            fixed,
            ords: [0; N],
        }
    }
}

/// One Commander root: the position, its decision, the canonical order of its
/// common actions and the policy's state at it.
struct CmdrRoot {
    g: Box<St>,
    d: Box<Dv>,
    pols: Pols,
    dec: Decision,
    /// Its common-decision index in the game.
    at: u64,
    /// The game's turn at the root (the report).
    turn: u32,
    /// Its decision kind (the `RealStats::by_kind` index).
    kind: u8,
    /// Common actions, in canonical (key) order: engine index of each.
    order: [u16; 64],
    keys: [u64; 64],
    /// Number of common actions.
    n: u16,
}

/// Whether a decision is a common one: every posed decision but the mana
/// window and a mulligan (`search_sim.rs`'s `until_common`).
fn cw_common(d: &Decision) -> bool {
    match d.kind {
        DecisionKind::Mulligan => false,
        DecisionKind::Choose => d.topic != Topic::Mana,
        _ => true,
    }
}

/// The world's own listing of `d`'s actions, the list `policy_cost` answers
/// over: the posed memo, else a fresh enumeration truncated to `d.count`.
fn cw_list(w: &mut CmdrW, cmdr: &RealCmdr, d: &Decision, out: &mut [u32]) -> usize {
    cw_list_in(&mut w.g, &mut w.d, &mut w.x, cmdr, d, out)
}

/// [`cw_list`] over the world's parts, so a caller can list into `w.codes`.
fn cw_list_in(
    g: &mut St,
    dv: &mut Dv,
    x: &mut Scratch,
    cmdr: &RealCmdr,
    d: &Decision,
    out: &mut [u32],
) -> usize {
    if let Some(codes) = legal::posed(&*x, &*g, d)
        && let Some(dst) = out.get_mut(..codes.len())
    {
        dst.copy_from_slice(codes);
        return codes.len();
    }
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &cmdr.book, x);
    let mut log = ();
    let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(g, dv, &mut log, &mut env);
    let Some(f) = cx.frame(d.frame) else {
        return 0;
    };
    let n = (u32::from(d.count) as usize).min(out.len());
    let mut sink = legal::Sink::all(&mut out[..n]);
    legal::enumerate(&mut cx, f, d.kind, &mut sink);
    n
}

/// `search_sim.rs`'s canonical order: (keys, engine indexes, n). A block names
/// its attacker by row; the key names it by slot.
fn cw_canonical(w: &mut CmdrW, cmdr: &RealCmdr, d: &Decision) -> ([u64; 64], [u16; 64], u16) {
    let mut codes = [0u32; 512];
    let n = cw_list(w, cmdr, d, &mut codes);
    let mut pairs = [(u64::MAX, u16::MAX); 64];
    let mut m = 0;
    for (i, &c) in codes.iter().take(n).enumerate() {
        let c = if class_of(c) == class::BLOCK {
            let a = arg_of(c);
            let at = gx_core::control::combat::row(&mut *w.g, (a & 0xfff) as usize)
                .map_or(0xfff, |r| r.obj & 0xfff);
            code(class::BLOCK, (a & !0xfff) | at)
        } else {
            c
        };
        if let (Some(k), Some(p)) = (sim_key(c), pairs.get_mut(m)) {
            *p = (k, i as u16);
            m += 1;
        }
    }
    if let Some(s) = pairs.get_mut(..m) {
        s.sort_unstable();
    }
    let mut keys = [u64::MAX; 64];
    let mut order = [u16::MAX; 64];
    for (i, p) in pairs.iter().take(m).enumerate() {
        keys[i] = p.0;
        order[i] = p.1;
    }
    (keys, order, m as u16)
}

fn cw_apply<J: Journal>(
    w: &mut CmdrW,
    cmdr: &RealCmdr,
    d: &Decision,
    i: u16,
) -> Result<Outcome, Error> {
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &cmdr.book, &mut *w.x);
    apply::<J, (), St, StoreRng>(&mut w.g, &mut w.d, &mut (), &mut env, d.tag, i)
        .map_err(Error::of("apply"))
}

fn cw_step<J: Journal>(w: &mut CmdrW, cmdr: &RealCmdr) -> Result<Outcome, Error> {
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &cmdr.book, &mut *w.x);
    step::<J, (), St, StoreRng>(&mut w.g, &mut w.d, &mut (), &mut env)
        .map_err(Error::of("step"))
}

/// The game's policy answers `d` and the answer is applied: `policy_cost`'s
/// `ask` and `apply_decision` for `Fixed::plain`, whose `needs_chars` is off.
fn cw_answer<J: Journal>(
    w: &mut CmdrW,
    cmdr: &RealCmdr,
    pols: &mut Pols,
    d: &Decision,
) -> Result<Outcome, Error> {
    let turn = EmitStore::regions(&mut *w.g).turn_plan.turn_no;
    let s = usize::from(d.answerer);
    let Some(pol) = pols.fixed.get_mut(s) else {
        return Err(Error::at("search_sim_cmdr: seat", d.answerer));
    };
    let ordinal = pols.ords.get(s).copied().unwrap_or(0);
    let cx = PolCtx {
        seed: SEED,
        seat: d.answerer,
        ordinal,
        turn,
    };
    if let Some(o) = pols.ords.get_mut(s) {
        *o = o.saturating_add(1);
    }
    let n = cw_list_in(&mut w.g, &mut w.d, &mut w.x, cmdr, d, &mut w.codes[..]);
    let ans = answer_with_names(
        pol,
        &mut *w.g,
        None,
        d,
        &w.codes[..n],
        &cx,
        cmdr.book.choosable_names(),
    );
    cw_apply::<J>(w, cmdr, d, ans)
}

/// The Commander game at `policy_cost`'s settings: the pinned decks, 40 life,
/// the Commander row, automatic payment, seed 3.
fn cw_start(w: &mut CmdrW, cmdr: &RealCmdr) -> Result<Decision, Error> {
    *w.g = St::EMPTY;
    *w.d = Dv::ZERO;
    *w.x = Scratch::ZERO;
    w.g.set_rng(&Xoshiro256::from_seed(SEED));
    let decks: [&[u16]; N] = core::array::from_fn(|i| cmdr.decks[i].as_slice());
    let cmds: [&[u16]; N] = core::array::from_fn(|i| core::slice::from_ref(&cmdr.commanders[i]));
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &cmdr.book, &mut *w.x);
        let mut log = ();
        let mut cx =
            Ctx::<NoJournal, (), St, StoreRng>::new(&mut w.g, &mut w.d, &mut log, &mut env);
        let setup = Setup {
            decks: &decks,
            life: 40,
            format: FormatId::Commander as u8,
        };
        commander::start_with(&mut cx, &setup, &cmds, game::Options { autopay: true })
            .map_err(Error::of("start"))?;
    }
    let o = cw_step::<NoJournal>(w, cmdr)?;
    decision(o, "first step")
}

/// Answers non-common decisions by the policy until a common decision is
/// posed or the game ends.
fn cw_until_common<J: Journal>(
    w: &mut CmdrW,
    cmdr: &RealCmdr,
    pols: &mut Pols,
    mut o: Outcome,
    posed: &mut u32,
) -> Result<Outcome, Error> {
    for _ in 0..512 {
        let Outcome::Decision(d) = o else { return Ok(o) };
        if cw_common(&d) {
            return Ok(o);
        }
        o = cw_answer::<J>(w, cmdr, pols, &d)?;
        *posed += 1;
    }
    Err(Error::at("search_sim_cmdr", "mana window did not close"))
}

/// The rollout: `depth` common decisions by the policy from `o`, then to the
/// next common decision; returns the leaf's counts.
#[inline(never)]
fn cw_rollout<J: Journal>(
    w: &mut CmdrW,
    cmdr: &RealCmdr,
    pols: &mut Pols,
    o: Outcome,
    depth: u32,
) -> Result<(Outcome, u32, u32), Error> {
    let mut posed = 0u32;
    let mut o = cw_until_common::<J>(w, cmdr, pols, o, &mut posed)?;
    let mut k = 0u32;
    while k < depth {
        let Outcome::Decision(d) = o else { break };
        o = cw_answer::<J>(w, cmdr, pols, &d)?;
        posed += 1;
        if cw_common(&d) {
            k += 1;
        }
        o = cw_until_common::<J>(w, cmdr, pols, o, &mut posed)?;
    }
    Ok((o, k, posed))
}

#[inline(never)]
fn cw_leaf(w: &CmdrW, o: &Outcome) -> ([i32; 4], bool) {
    let mut life = [0i32; 4];
    for (l, s) in life.iter_mut().zip(w.g.seats.iter()) {
        *l = s.life;
    }
    (life, !matches!(o, Outcome::Decision(_)))
}

#[inline(never)]
fn cw_child_mark(w: &mut CmdrW) -> Result<MarkHandle, Error> {
    open_mark::<Undo, (), St>(&mut *w.g, &()).map_err(Error::of("mark"))
}

#[inline(never)]
fn cw_drop_mark(w: &mut CmdrW, cmdr: &RealCmdr, h: MarkHandle) -> Result<Decision, Error> {
    let mut keeps = [Event::ZERO; 4];
    rollback::<Undo, (), St>(&mut w.g, &mut w.d, &mut (), h, &mut keeps, &[])
        .map_err(Error::of("rollback"))?;
    // Rollback re-bumps the generations it restores, so the root's tag is
    // stale: `step` re-poses the same decision.
    let o = cw_step::<NoJournal>(w, cmdr)?;
    decision(o, "re-pose")
}

/// The Commander search sim: the working world, its roots and the child
/// buffers, exactly as `search_sim.rs`'s `Sim` over the Commander game.
pub struct SimCmdr {
    w: CmdrW,
    cmdr: RealCmdr,
    roots: Vec<CmdrRoot>,
    /// The root whose buffers are swapped into `w` (`Mark`), if any.
    held: Option<usize>,
}

impl SimCmdr {
    /// The Commander game played by `Fixed`, its roots taken every
    /// [`SIM_EVERY`] common decisions. `Ok(None)` when the release is absent.
    pub fn new() -> Result<Option<Self>, Error> {
        if N != 4 {
            return Err(Error::at("search_sim_cmdr", "four-seat decks only"));
        }
        let cmdr = match real_cmdr::load_fixed() {
            Ok(c) => c,
            Err(Missing::Absent) => {
                eprintln!("search_sim_cmdr: SKIP: {}", gx_front::ogram::ABSENT);
                return Ok(None);
            }
            Err(e) => return Err(Error::at("real cards", e)),
        };
        let mut w = CmdrW::new();
        let first = cw_start(&mut w, &cmdr)?;
        let mut pols = Pols::fresh();
        let mut roots: Vec<CmdrRoot> = Vec::new();
        let mut o = Outcome::Decision(first);
        let mut common = 0u64;
        let mut next = 0u64;
        let mut has_atk = false;
        while let Outcome::Decision(d) = o {
            let turn = EmitStore::regions(&mut *w.g).turn_plan.turn_no;
            if turn > SIM_TURNS {
                break;
            }
            let is_common = cw_common(&d);
            let atk = d.kind == DecisionKind::DeclareAttackers
                && !has_atk
                && common >= SIM_ATTACK_FROM;
            if is_common && (common >= next || atk) {
                let (keys, order, n) = cw_canonical(&mut w, &cmdr, &d);
                if n >= 2 {
                    roots.push(CmdrRoot {
                        g: Box::new(*w.g),
                        d: Box::new(*w.d),
                        pols,
                        dec: d,
                        at: common,
                        turn,
                        kind: RealWorld::kind_index(&d) as u8,
                        order,
                        keys,
                        n,
                    });
                    has_atk |= d.kind == DecisionKind::DeclareAttackers;
                    if !atk {
                        next += SIM_EVERY;
                        while next <= common {
                            next += SIM_EVERY;
                        }
                    }
                }
            }
            o = cw_answer::<NoJournal>(&mut w, &cmdr, &mut pols, &d)?;
            if is_common {
                common += 1;
            }
        }
        Ok(Some(Self {
            w,
            cmdr,
            roots,
            held: None,
        }))
    }

    /// The number of roots the game gave.
    pub fn roots(&self) -> usize {
        self.roots.len()
    }

    /// The canonical action keys of root `r`.
    pub fn keys(&self, r: usize) -> &[u64] {
        self.roots.get(r).map_or(&[], |x| &x.keys[..usize::from(x.n)])
    }

    fn hold(&mut self, r: usize) {
        if self.held == Some(r) {
            return;
        }
        self.release();
        if let Some(x) = self.roots.get_mut(r) {
            core::mem::swap(&mut self.w.g, &mut x.g);
            core::mem::swap(&mut self.w.d, &mut x.d);
            self.held = Some(r);
        }
    }

    /// Gives the held root its buffers back.
    pub fn release(&mut self) {
        if let Some(r) = self.held.take()
            && let Some(x) = self.roots.get_mut(r)
        {
            core::mem::swap(&mut self.w.g, &mut x.g);
            core::mem::swap(&mut self.w.d, &mut x.d);
        }
    }

    /// Simulation `j` from root `r` at rollout depth `depth`.
    pub fn sim(&mut self, r: usize, j: u64, depth: u32, how: Child) -> Result<Leaf, Error> {
        let n = self.roots.get(r).map_or(0, |x| u64::from(x.n));
        if n == 0 {
            return Err(Error::at("search_sim_cmdr", "no root"));
        }
        let a = (j % n) as usize;
        match how {
            Child::Fork => {
                self.release();
                let Some(x) = self.roots.get(r) else {
                    return Err(Error::at("search_sim_cmdr", r));
                };
                fk::fork(&x.g, &x.d, &mut self.w.g, &mut self.w.d);
                let mut pols = x.pols;
                let (dec, i) = (x.dec, x.order.get(a).copied().unwrap_or(0));
                let o = cw_apply::<NoJournal>(&mut self.w, &self.cmdr, &dec, i)?;
                let (o, common, posed) =
                    cw_rollout::<NoJournal>(&mut self.w, &self.cmdr, &mut pols, o, depth)?;
                let (life, over) = cw_leaf(&self.w, &o);
                Ok(Leaf {
                    life,
                    over,
                    common,
                    posed,
                    saved: 0,
                })
            }
            Child::Mark => {
                self.hold(r);
                let Some(x) = self.roots.get(r) else {
                    return Err(Error::at("search_sim_cmdr", r));
                };
                let (dec, i, mut pols) = (x.dec, x.order.get(a).copied().unwrap_or(0), x.pols);
                let h = cw_child_mark(&mut self.w)?;
                let head0 = self.w.g.mark_buffer.head();
                let o = cw_apply::<Undo>(&mut self.w, &self.cmdr, &dec, i)?;
                let (o, common, posed) =
                    cw_rollout::<Undo>(&mut self.w, &self.cmdr, &mut pols, o, depth)?;
                let (life, over) = cw_leaf(&self.w, &o);
                let saved = (self.w.g.mark_buffer.head() - head0) as u64;
                let d = cw_drop_mark(&mut self.w, &self.cmdr, h)?;
                if let Some(x) = self.roots.get_mut(r) {
                    x.dec = d;
                }
                Ok(Leaf {
                    life,
                    over,
                    common,
                    posed,
                    saved,
                })
            }
        }
    }

    /// The root store `r` (held or not), for byte checks.
    pub fn root_store(&self, r: usize) -> Option<&St> {
        if self.held == Some(r) {
            Some(&self.w.g)
        } else {
            self.roots.get(r).map(|x| &*x.g)
        }
    }

    /// Whether store `a` equals store `b` live byte for live byte.
    pub fn live_eq(a: &St, b: &St) -> bool {
        fk::live_eq(a, b)
    }
}

fn search_sim_cmdr(n: u64, depth: u32, how: Child) -> Result<Run, Error> {
    let Some(mut s) = SimCmdr::new()? else {
        eprintln!("search_sim_cmdr: SKIP: {}", gx_front::ogram::ABSENT);
        return Ok(Run::default());
    };
    let roots = s.roots();
    let mut saved = 0u64;
    let r = armed(|| {
        let mut work = 0u64;
        for i in 0..n {
            let (r, j) = sim_at(i, roots);
            let leaf = s.sim(r, j, depth, how)?;
            work += u64::from(leaf.common);
            saved += leaf.saved;
        }
        Ok(work)
    });
    s.release();
    r.map(|r| Run {
        bytes: match how {
            Child::Mark => saved / n.max(1),
            Child::Fork => FORK_BYTES,
        },
        ..r
    })
}

/// `search_sim_cmdr_d8_mark`: one search simulation from a Commander root at
/// depth 8, child by mark.
pub fn search_sim_cmdr_d8_mark(n: u64) -> Result<Run, Error> {
    search_sim_cmdr(n, 8, Child::Mark)
}
/// Depth 8, fork.
pub fn search_sim_cmdr_d8_fork(n: u64) -> Result<Run, Error> {
    search_sim_cmdr(n, 8, Child::Fork)
}
/// Depth 32, mark.
pub fn search_sim_cmdr_d32_mark(n: u64) -> Result<Run, Error> {
    search_sim_cmdr(n, 32, Child::Mark)
}
/// Depth 32, fork.
pub fn search_sim_cmdr_d32_fork(n: u64) -> Result<Run, Error> {
    search_sim_cmdr(n, 32, Child::Fork)
}
/// Depth 48, mark.
pub fn search_sim_cmdr_d48_mark(n: u64) -> Result<Run, Error> {
    search_sim_cmdr(n, 48, Child::Mark)
}
/// Depth 48, fork.
pub fn search_sim_cmdr_d48_fork(n: u64) -> Result<Run, Error> {
    search_sim_cmdr(n, 48, Child::Fork)
}

/// The sameness report (`gx-bench --search-sim-cmdr`): each root, then each
/// simulation's leaf, and per (depth, child) the fold of every simulation of
/// the sequence (R x `SIM_PER_ROOT`) with whether every root came back live
/// byte for byte. The same shape as `--search-sim`. `Ok(None)` when the
/// release is absent.
pub fn search_sim_cmdr_report() -> Result<Option<String>, Error> {
    use core::fmt::Write as _;
    let Some(mut s) = SimCmdr::new()? else {
        return Ok(None);
    };
    let mut out = String::new();
    let roots = s.roots();
    let _ = writeln!(
        out,
        "roots {roots} every {SIM_EVERY} per_root {SIM_PER_ROOT}"
    );
    for r in 0..roots {
        let x = &s.roots[r];
        let _ = write!(
            out,
            "root {r} at {} kind {} turn {} seat {} n {} keys",
            x.at, x.kind, x.turn, x.dec.seat, x.n
        );
        for k in s.keys(r) {
            let _ = write!(out, " {k:x}");
        }
        out.push('\n');
    }
    for depth in [0u32, 8, 32] {
        for how in [Child::Mark, Child::Fork] {
            let before: Vec<Box<St>> = (0..roots).map(|r| Box::new(*s.roots[r].g)).collect();
            let mut h = 0xcbf2_9ce4_8422_2325u64;
            let (mut common, mut posed, mut saved) = (0u64, 0u64, 0u64);
            for i in 0..(roots as u64 * SIM_PER_ROOT) {
                let (r, j) = sim_at(i, roots);
                let leaf = s.sim(r, j, depth, how)?;
                let a = j % u64::from(s.roots[r].n);
                h = sim_fold(h, r as u64, a, &leaf);
                common += u64::from(leaf.common);
                posed += u64::from(leaf.posed);
                saved += leaf.saved;
                let _ = writeln!(
                    out,
                    "sim D{depth} {how:?} r{r} a{a} life {:?} over {} common {} posed {}",
                    leaf.life, leaf.over, leaf.common, leaf.posed
                );
            }
            s.release();
            let same = (0..roots)
                .filter(|&r| s.root_store(r).is_some_and(|g| SimCmdr::live_eq(g, &before[r])))
                .count();
            let _ = writeln!(
                out,
                "hash D{depth} {how:?} {h:016x} sims {} common {common} posed {posed} saved {saved} roots_live_equal {same}/{roots}",
                roots as u64 * SIM_PER_ROOT
            );
        }
    }
    Ok(Some(out))
}
