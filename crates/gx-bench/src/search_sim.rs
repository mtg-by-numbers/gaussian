// The search sim at one layout, included by `transition.rs` after
// `real_game.rs` (RealWorld, St, Dv, N in scope). The definition is
// docs/bench/search-sim.md: roots taken from the real-card four-seat game,
// one simulation = make a child, apply one root action (the simulation
// number modulo the root's action count, in the canonical order), roll out
// D more common decisions with the game's fixed policy, read the leaf, drop
// the child. Two child methods: an undo mark rolled back (`Mark`) and a
// live-bytes fork discarded (`Fork`).

/// Every this many common decisions of the game, the next decision that has
/// two or more common actions is a root.
pub const SIM_EVERY: u64 = 50;
/// Simulations run from one root before the next (simulation `j` of a root
/// tries action `j` modulo the root's action count).
pub const SIM_PER_ROOT: u64 = 16;
/// The first common decision index from which a declare-attackers decision
/// becomes an extra root when the regular roots hold none (mid game).
pub const SIM_ATTACK_FROM: u64 = 500;
/// Turns the game that supplies the roots may run.
const SIM_TURNS: u32 = 40;

/// How a simulation makes and drops its child.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Child {
    /// Open an undo mark on the root, roll it back after the leaf, re-pose.
    Mark,
    /// Fork the root's live bytes into a second buffer, discard it.
    Fork,
}

/// The engine-independent key of an action code: kind, source and target
/// (seat, or 16 plus the object's slot). `None` for the mana window's own
/// actions, which the reference engine does not pose (it pays itself).
pub fn sim_key(code: u32) -> Option<u64> {
    let a = arg_of(code);
    let (k, src, tgt) = match class_of(code) {
        class::PASS => (0u64, 0u32, 0u32),
        class::KEEP => (1, 0, 0),
        class::SPECIAL => (2, u32::from(gx_core::control::land::split(a).0), 0),
        class::CAST => (3, u32::from(gx_core::control::cast::split(a).0), 0),
        class::ATTACK => (4, a >> 12, a & 0xfff),
        class::BLOCK => (5, a >> 12, a & 0xfff),
        class::DONE => (6, 0, 0),
        class::CHOOSE => (7, 0, a),
        class::MANA => return None,
        class::MULLIGAN => (9, 0, 0),
        class::ORDER => (10, 0, a),
        _ => (11, a, 0),
    };
    Some(k << 40 | u64::from(src) << 20 | u64::from(tgt))
}

/// The policy's own counters, saved and restored with a child.
#[derive(Clone, Copy)]
struct Pol {
    land_turn: [u32; N],
    turn: u32,
    active: u8,
    stats: RealStats,
}

/// One root: a position of the game, its decision and its canonical order.
pub struct SimRoot {
    g: Box<St>,
    d: Box<Dv>,
    pol: Pol,
    dec: Decision,
    /// Its common-decision index in the game.
    pub at: u64,
    /// Its decision kind (the `RealStats::by_kind` index).
    pub kind: u8,
    /// Common actions, in canonical (key) order: engine index of each.
    order: [u16; 64],
    keys: [u64; 64],
    /// Number of common actions.
    pub n: u16,
}

/// What one simulation's leaf is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Leaf {
    /// Each seat's life.
    pub life: [i32; 4],
    /// The game is over.
    pub over: bool,
    /// Common decisions rolled out.
    pub common: u32,
    /// Decisions posed in the rollout (common plus the mana window's).
    pub posed: u32,
    /// Bytes saved in the mark buffer (`Mark`), else 0.
    pub saved: u64,
}

/// The FNV-1a fold of one simulation's (root, action, leaf lives, game over).
pub fn sim_fold(h: u64, root: u64, action: u64, leaf: &Leaf) -> u64 {
    let mut h = h;
    let mut eat = |x: u64| {
        for b in x.to_le_bytes() {
            h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
    };
    eat(root);
    eat(action);
    for l in leaf.life {
        eat(l as u32 as u64);
    }
    eat(u64::from(leaf.over));
    h
}

/// The search sim: the working world, its roots and the child buffers.
pub struct Sim {
    /// The working world (the root itself under `Mark`, the child under `Fork`).
    pub w: RealWorld,
    /// The roots.
    pub roots: Vec<SimRoot>,
    /// The root whose buffers are swapped into `w` (`Mark`), if any.
    held: Option<usize>,
}

impl RealWorld {
    fn pol(&self) -> Pol {
        Pol {
            land_turn: self.land_turn,
            turn: self.turn,
            active: self.active,
            stats: self.stats,
        }
    }

    fn set_pol(&mut self, p: &Pol) {
        self.land_turn = p.land_turn;
        self.turn = p.turn;
        self.active = p.active;
        self.stats = p.stats;
    }

    /// The common actions of `d` in canonical order: (keys, engine indexes, n).
    fn canonical(&mut self, d: &Decision) -> ([u64; 64], [u16; 64], u16) {
        let mut codes = [0u32; 512];
        let n = self.list(d, &mut codes);
        let mut pairs = [(u64::MAX, u16::MAX); 64];
        let mut m = 0;
        for (i, &c) in codes.iter().take(n).enumerate() {
            // A block names its attacker by row; the key names it by slot.
            let c = if class_of(c) == class::BLOCK {
                let a = arg_of(c);
                let at = gx_core::control::combat::row(&mut *self.g, (a & 0xfff) as usize).map_or(0xfff, |r| r.obj & 0xfff);
                legal::code(class::BLOCK, (a & !0xfff) | at)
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

    /// One policy step that reports whether the decision was common (not a
    /// mana-window or mulligan decision).
    fn play_common<J: Journal>(&mut self, d: &Decision) -> Result<(Outcome, bool), Error> {
        let before = (self.stats.by_kind[1], self.stats.by_kind[5]);
        let o = self.play_j::<J>(d)?;
        Ok((o, before == (self.stats.by_kind[1], self.stats.by_kind[5])))
    }

    /// Answers non-common decisions (the mana window) by the policy until a
    /// common decision is posed or the game ends.
    fn until_common<J: Journal>(&mut self, mut o: Outcome, posed: &mut u32) -> Result<Outcome, Error> {
        for _ in 0..512 {
            let Outcome::Decision(d) = o else { return Ok(o) };
            // Only a `Choose` (a target or the mana window) or a mulligan
            // can be non-common; every other kind is common without a listing.
            let common = match d.kind {
                DecisionKind::Mulligan => false,
                DecisionKind::Choose => d.topic != Topic::Mana,
                _ => true,
            };
            if common {
                return Ok(o);
            }
            o = self.play_j::<J>(&d)?;
            *posed += 1;
        }
        Err(Error::at("search_sim", "mana window did not close"))
    }

    /// The rollout: `depth` common decisions by the policy from `o`, then
    /// to the next common decision; returns the leaf's counts.
    #[inline(never)]
    fn sim_rollout<J: Journal>(&mut self, o: Outcome, depth: u32) -> Result<(Outcome, u32, u32), Error> {
        let mut posed = 0u32;
        let mut o = self.until_common::<J>(o, &mut posed)?;
        let mut k = 0u32;
        while k < depth {
            let Outcome::Decision(d) = o else { break };
            let (next, common) = self.play_common::<J>(&d)?;
            posed += 1;
            if common {
                k += 1;
            }
            o = self.until_common::<J>(next, &mut posed)?;
        }
        Ok((o, k, posed))
    }

    #[inline(never)]
    fn sim_leaf(&self, o: &Outcome) -> ([i32; 4], bool) {
        let mut life = [0i32; 4];
        for (l, s) in life.iter_mut().zip(self.g.seats.iter()) {
            *l = s.life;
        }
        (life, !matches!(o, Outcome::Decision(_)))
    }

    #[inline(never)]
    fn sim_act<J: Journal>(&mut self, d: &Decision, i: u16) -> Result<Outcome, Error> {
        self.apply::<J>(d, i).map_err(Error::of("root action"))
    }
}

/// The main-line trace is on (`GX_SIM_TRACE` set; the report mode only).
///
/// Read once per process: the main-line loop asks this at every common
/// decision, and an environment lookup there takes the environment lock.
fn trace_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("GX_SIM_TRACE").is_some())
}

#[inline(never)]
fn sim_child_fork(w: &mut RealWorld, r: &SimRoot) {
    fk::fork(&r.g, &r.d, &mut w.g, &mut w.d);
    // The last rollout, from this root or another, may have left a list
    // under the tag of a decision this fork reaches (04 "Flow").
    legal::clear_tag(&mut w.x.legal_tag);
    w.set_pol(&r.pol);
}

#[inline(never)]
fn sim_child_mark(w: &mut RealWorld) -> Result<gx_state::journal::MarkHandle, Error> {
    open_mark::<Undo, (), St>(&mut *w.g, &()).map_err(Error::of("mark"))
}

#[inline(never)]
fn sim_drop_mark(
    w: &mut RealWorld,
    h: gx_state::journal::MarkHandle,
    pol: &Pol,
) -> Result<Decision, Error> {
    let mut keeps = [Event::ZERO; 4];
    rollback::<Undo, (), St>(&mut w.g, &mut w.d, &mut (), h, &mut keeps, &[]).map_err(Error::of("rollback"))?;
    w.set_pol(pol);
    // Rollback re-bumps the generations it restores, so the root's tag is
    // stale: `step` re-poses the same decision.
    let o = w.step().map_err(Error::of("re-pose"))?;
    decision(o, "re-pose")
}

impl Sim {
    /// The game played by the policy, its roots taken every
    /// [`SIM_EVERY`] common decisions. `Ok(None)` when the release is absent.
    pub fn new() -> Result<Option<Self>, Error> {
        Self::new_with(false)
    }

    /// [`Self::new`] with the payment switch: off, every cast pays through
    /// mana-window decisions; on (the `_autopay` benches), the game starts
    /// with `Options { autopay: true }` and the engine pays casts itself (05
    /// "Automatic payment"), as the reference engine does.
    pub fn new_with(autopay: bool) -> Result<Option<Self>, Error> {
        let Some((mut w, first)) = RealWorld::started_with(false, game::Options { autopay })? else {
            return Ok(None);
        };
        let mut roots = Vec::new();
        let mut posed = 0u32;
        let mut o = w.until_common::<NoJournal>(Outcome::Decision(first), &mut posed)?;
        let mut common = 0u64;
        let mut next = 0u64;
        let mut has_atk = false;
        while let Outcome::Decision(d) = o {
            if w.stats.turns > SIM_TURNS {
                break;
            }
            let atk = d.kind == DecisionKind::DeclareAttackers && !has_atk && common >= SIM_ATTACK_FROM;
            if common >= next || atk {
                let (keys, order, n) = w.canonical(&d);
                if n >= 2 {
                    roots.push(SimRoot {
                        g: Box::new(*w.g),
                        d: Box::new(*w.d),
                        pol: w.pol(),
                        dec: d,
                        at: common,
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
            if trace_on() {
                let (keys, _, n) = w.canonical(&d);
                let ks: Vec<String> = keys.iter().take(usize::from(n)).map(|k| format!("{k:x}")).collect();
                eprintln!("line {common} turn {} seat {} kind {:?} n {n} keys {}", w.stats.turns, d.seat, d.kind, ks.join(","));
            }
            let (nx, c) = w.play_common::<NoJournal>(&d)?;
            if c {
                common += 1;
            }
            o = w.until_common::<NoJournal>(nx, &mut posed)?;
        }
        Ok(Some(Self { w, roots, held: None }))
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
            self.w.set_pol(&x.pol);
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
            return Err(Error::at("search_sim", "no root"));
        }
        let a = (j % n) as usize;
        match how {
            Child::Fork => {
                self.release();
                let x = self.roots.get(r).ok_or_else(|| Error::at("search_sim", r))?;
                sim_child_fork(&mut self.w, x);
                let (dec, i) = (x.dec, x.order[a]);
                let o = self.w.sim_act::<NoJournal>(&dec, i)?;
                let (o, common, posed) = self.w.sim_rollout::<NoJournal>(o, depth)?;
                let (life, over) = self.w.sim_leaf(&o);
                Ok(Leaf { life, over, common, posed, saved: 0 })
            }
            Child::Mark => {
                self.hold(r);
                let (dec, i, pol) = match self.roots.get(r) {
                    Some(x) => (x.dec, x.order[a], x.pol),
                    None => return Err(Error::at("search_sim", r)),
                };
                let h = sim_child_mark(&mut self.w)?;
                let head0 = self.w.g.mark_buffer.head();
                let o = self.w.sim_act::<Undo>(&dec, i)?;
                let (o, common, posed) = self.w.sim_rollout::<Undo>(o, depth)?;
                let (life, over) = self.w.sim_leaf(&o);
                let saved = (self.w.g.mark_buffer.head() - head0) as u64;
                let d = sim_drop_mark(&mut self.w, h, &pol)?;
                if let Some(x) = self.roots.get_mut(r) {
                    x.dec = d;
                }
                Ok(Leaf { life, over, common, posed, saved })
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

/// Simulation `i` of the measured sequence: root `(i / SIM_PER_ROOT) mod R`,
/// action index `i mod SIM_PER_ROOT`.
pub fn sim_at(i: u64, roots: usize) -> (usize, u64) {
    (((i / SIM_PER_ROOT) % roots.max(1) as u64) as usize, i % SIM_PER_ROOT)
}

fn search_sim(n: u64, depth: u32, how: Child, autopay: bool) -> Result<Run, Error> {
    let Some(mut s) = Sim::new_with(autopay)? else {
        eprintln!("search_sim: SKIP: {}", gx_front::ogram::ABSENT);
        return Ok(Run::default());
    };
    let roots = s.roots.len();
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

/// `search_sim_d0_mark`: one search simulation at depth 0, child by mark.
pub fn search_sim_d0_mark(n: u64) -> Result<Run, Error> {
    search_sim(n, 0, Child::Mark, false)
}
/// Depth 0, mark, automatic payment.
pub fn search_sim_d0_mark_autopay(n: u64) -> Result<Run, Error> {
    search_sim(n, 0, Child::Mark, true)
}
/// Depth 8, mark.
pub fn search_sim_d8_mark(n: u64) -> Result<Run, Error> {
    search_sim(n, 8, Child::Mark, false)
}
/// Depth 8, mark, automatic payment.
pub fn search_sim_d8_mark_autopay(n: u64) -> Result<Run, Error> {
    search_sim(n, 8, Child::Mark, true)
}
/// Depth 32, mark.
pub fn search_sim_d32_mark(n: u64) -> Result<Run, Error> {
    search_sim(n, 32, Child::Mark, false)
}
/// Depth 32, mark, automatic payment.
pub fn search_sim_d32_mark_autopay(n: u64) -> Result<Run, Error> {
    search_sim(n, 32, Child::Mark, true)
}
/// Depth 0, fork.
pub fn search_sim_d0_fork(n: u64) -> Result<Run, Error> {
    search_sim(n, 0, Child::Fork, false)
}
/// Depth 0, fork, automatic payment.
pub fn search_sim_d0_fork_autopay(n: u64) -> Result<Run, Error> {
    search_sim(n, 0, Child::Fork, true)
}
/// Depth 8, fork.
pub fn search_sim_d8_fork(n: u64) -> Result<Run, Error> {
    search_sim(n, 8, Child::Fork, false)
}
/// Depth 8, fork, automatic payment.
pub fn search_sim_d8_fork_autopay(n: u64) -> Result<Run, Error> {
    search_sim(n, 8, Child::Fork, true)
}
/// Depth 32, fork.
pub fn search_sim_d32_fork(n: u64) -> Result<Run, Error> {
    search_sim(n, 32, Child::Fork, false)
}
/// Depth 32, fork, automatic payment.
pub fn search_sim_d32_fork_autopay(n: u64) -> Result<Run, Error> {
    search_sim(n, 32, Child::Fork, true)
}

/// The sameness report (`gx-bench --search-sim`): each root, then each
/// simulation's leaf, and per (depth, child) the fold of every simulation
/// of the sequence (R x SIM_PER_ROOT) with whether every root came back
/// live byte for byte. `Ok(None)` when the release is absent.
pub fn search_sim_report() -> Result<Option<String>, Error> {
    search_sim_report_with(false)
}

/// [`search_sim_report`] with the payment switch (`gx-bench --search-sim autopay`).
pub fn search_sim_report_with(autopay: bool) -> Result<Option<String>, Error> {
    use core::fmt::Write as _;
    let Some(mut s) = Sim::new_with(autopay)? else { return Ok(None) };
    let mut out = String::new();
    let roots = s.roots.len();
    let _ = writeln!(out, "roots {roots} every {SIM_EVERY} per_root {SIM_PER_ROOT}");
    for r in 0..roots {
        let x = &s.roots[r];
        let _ = write!(out, "root {r} at {} kind {} turn {} seat {} n {} keys", x.at, x.kind, x.pol.stats.turns, x.dec.seat, x.n);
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
                let _ = writeln!(out, "sim D{depth} {how:?} r{r} a{a} life {:?} over {} common {} posed {}", leaf.life, leaf.over, leaf.common, leaf.posed);
            }
            s.release();
            let same = (0..roots).filter(|&r| s.root_store(r).is_some_and(|g| Sim::live_eq(g, &before[r]))).count();
            let _ = writeln!(out, "hash D{depth} {how:?} {h:016x} sims {} common {common} posed {posed} saved {saved} roots_live_equal {same}/{roots}", roots as u64 * SIM_PER_ROOT);
        }
    }
    Ok(Some(out))
}

/// The seeded uniform-random policy's stream for `seat`: Xoshiro256**
/// (the deal's generator) seeded through splitmix64 from `seed << 8 | seat`.
pub fn random_stream(seed: u64, seat: u8) -> Xoshiro256 {
    Xoshiro256::from_seed(seed << 8 | u64::from(seat))
}

/// What a random game did.
#[derive(Clone, Copy, Debug, Default)]
pub struct RandomStats {
    /// Decisions posed.
    pub decisions: u64,
    /// Turns begun.
    pub turns: u32,
    /// The game ended.
    pub over: bool,
    /// The winners' seat mask.
    pub winners: u8,
    /// Each seat's life at the end.
    pub life: [i32; 4],
    /// Decisions by kind (`RealStats::by_kind` order).
    pub by_kind: [u64; 7],
}

/// `games` games of the real decks under the random policy with `seed`,
/// at most `turns` turns each; `trace` gets the first game's decisions (kind,
/// count, the canonical key of each listed option in listed order, the pick).
pub fn random_games(seed: u64, games: u32, turns: u32, trace: &mut String) -> Result<Option<RandomStats>, Error> {
    use core::fmt::Write as _;
    let Some((w0, first)) = RealWorld::started()? else { return Ok(None) };
    let mut w = w0;
    let Some((mut snap, _)) = RealWorld::started()? else { return Ok(None) };
    snap.copy_from(&w);
    let mut st = RandomStats::default();
    for g in 0..games {
        w.copy_from(&snap);
        let mut rng: [Xoshiro256; N] = core::array::from_fn(|s| random_stream(seed, s as u8));
        st = RandomStats::default();
        let mut o = Outcome::Decision(first);
        while let Outcome::Decision(d) = o {
            let tn = EmitStore::regions(&mut *w.g).turn_plan.turn_no;
            if tn > turns || st.decisions > 20_000 {
                break;
            }
            let mut codes = [0u32; 512];
            let n = w.list(&d, &mut codes);
            let k = RealWorld::kind_index(&d);
            if let Some(c) = st.by_kind.get_mut(k) {
                *c += 1;
            }
            let pick = rng.get_mut(usize::from(d.seat)).map_or(0, |r| r.below(u32::from(d.count).max(1)) as u16);
            if g == 0 {
                let _ = write!(trace, "{} turn {tn} seat {} kind {k} n {} keys", st.decisions, d.seat, d.count);
                for &c in codes.iter().take(n) {
                    match sim_key(c) {
                        Some(x) => {
                            let _ = write!(trace, " {x:x}");
                        }
                        None => trace.push_str(" m"),
                    }
                }
                let _ = writeln!(trace, " pick {pick}");
            }
            o = w.apply::<NoJournal>(&d, pick).map_err(Error::of("random apply"))?;
            st.decisions += 1;
        }
        st.turns = EmitStore::regions(&mut *w.g).turn_plan.turn_no;
        st.over = !matches!(o, Outcome::Decision(_));
        st.winners = w.g.header.seat_fields[5];
        for (l, s) in st.life.iter_mut().zip(w.g.seats.iter()) {
            *l = s.life;
        }
    }
    Ok(Some(st))
}

/// The line a skipped real-card bench prints (the card data is absent).
pub fn absent() -> &'static str {
    gx_front::ogram::ABSENT
}
