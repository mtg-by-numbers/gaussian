//! The neutral search driver: one plain algorithm (UCT with uniform random
//! rollouts to the end of the game), written against the public engine API, so
//! the same definition can be written against another engine's. It measures the
//! engine under a search, not `gx-search`'s player; it reads the true store.
//!
//! ```text
//! neutral_uct script  DECK_A DECK_B SCRIPT  GAMES   [n2|n4]   a fixed scripted game, applied from its first main phase
//! neutral_uct playout DECK_A DECK_B TURN    N       [n2|n4]   N uniform playouts from the root
//! neutral_uct uct     DECK_A DECK_B TURN    SIMS    [n2|n4] [full|leaf] [fork|mark]
//! neutral_uct fork    DECK_A DECK_B TURN    N       [n2|n4]   N copies of the root
//! neutral_uct list    DECK_A DECK_B TURN    N       [n2|n4]   N listings of the root's legal actions
//! neutral_uct try     DECK_A DECK_B TURN    N       [n2|n4]   N times: mark, apply one action, roll back, pose again
//! ```
//!
//! The root is the first priority decision with two or more searched options in
//! the active player's first main phase at or after turn TURN of a game that a
//! fixed build-up policy plays: in its first main phase a seat plays a land (the
//! kind it has fewer of on the battlefield, the first of the deck list on a tie),
//! then casts creatures while one is listed; it never burns, attacks or blocks, and discards
//! burn first, then creatures, then lands.
//! The driver shuffles the libraries itself (Fisher-Yates over `draw`, seeds
//! 1, 2, ...), so another engine's driver reaches the same position. `@N` after
//! TURN asks for N or more creatures too (a crowded board). Automatic payment is on; a mana ability is
//! never drawn at priority (it only empties lands), so a cast is one decision
//! plus its target. Every seat keeps its hand. A SCRIPT line is one of
//! `main T P`, `land P`, `creature P`, `burn_player P`, `burn_creature P`,
//! `attack P`; the decks are then dealt in file order. Counted work sits in the
//! `counted_*` functions for Callgrind's `--toggle-collect`.

gx_alloc::install!(root);

use std::process::ExitCode;

use gx_bench::real::RealBook;
use gx_bench::real_cmdr::link::{self, Pool};
use gx_bench::real_cmdr::names::{Names, list_of, read_list};

/// Cards the script names by role.
#[derive(Clone, Copy, Default)]
pub struct Roles {
    creature: u16,
    burn: u16,
    lands: [u16; 2],
}

/// What the runs did.
#[derive(Clone, Copy, Debug, Default)]
pub struct Tally {
    pub games: u64,
    pub decisions: u64,
    /// Decisions with two or more searched options.
    pub choices: u64,
    /// Decisions by kind: priority, choose, trigger order, attack, block, mulligan.
    pub kinds: [u64; 6],
    pub turns: u64,
    pub wins: [u64; 2],
    pub draws: u64,
    pub capped: u64,
    pub nodes: u64,
    pub tree_steps: u64,
    pub best: usize,
}

/// `splitmix64`, so another engine's driver can draw the same stream.
fn draw(state: &mut u64, n: usize) -> usize {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^= z >> 31;
    (((z >> 32) * n as u64) >> 32) as usize
}

fn cpu_ns() -> u64 {
    // utime of this process, in clock ticks of 10 ms: runs last seconds.
    let s = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
    let ticks: u64 = s
        .rsplit(')')
        .next()
        .and_then(|r| r.split_whitespace().nth(11))
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    ticks * 10_000_000
}

/// Opens `perf stat --control=fifo` around a round, with the environment variables and the pipes vizier's harness uses.
fn gate(round: usize) -> Option<(std::fs::File, std::fs::File)> {
    use std::io::Write;
    let dir = std::path::PathBuf::from(std::env::var_os("VIZIER_PERF_DIR")?);
    if round == 0 {
        return None;
    }
    let mut c = std::fs::File::options()
        .write(true)
        .open(dir.join("control"))
        .expect("perf control");
    let mut a = std::fs::File::open(dir.join("ack")).expect("perf ack");
    c.write_all(b"enable\n").expect("perf");
    ack(&mut a);
    Some((c, a))
}

fn ack(a: &mut std::fs::File) {
    use std::io::Read;
    let mut b = [0u8; 1];
    while b[0] != b'\n' {
        a.read_exact(&mut b).expect("perf ack");
    }
}

fn ungate(g: Option<(std::fs::File, std::fs::File)>) {
    use std::io::Write;
    if let Some((mut c, mut a)) = g {
        c.write_all(b"disable\n").expect("perf");
        ack(&mut a);
    }
}

macro_rules! world {
    ($m:ident, $n:ident) => {
        mod $m {
            use super::{Roles, Tally, draw};
            use gx_bench::real::RealBook;
            use gx_core::control::game::{self, Options, Setup};
            use gx_core::control::{
                Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step,
            };
            use gx_core::legal::operand::{Action, OBJECT_BASE, decode};
            use gx_core::legal::{self, class, class_of};
            use gx_prog::format::FormatId;
            use gx_state::event::{EmitStore, Event, Purpose, SourceFlag, open_mark, rollback};
            use gx_state::fork::$n as fk;
            use gx_state::journal::{Journal, NoJournal, Undo};
            use gx_state::rng::{ChanceError, ChanceSource, Rng, Xoshiro256};
            use gx_state::scratch::$n::Scratch;
            use gx_state::store::$n as lay;
            use gx_state::zone;
            use std::hint::black_box;

            type St = lay::Store;
            type Dv = lay::Derived;
            const N: usize = lay::N;
            /// Decisions a playout may take before it is counted as capped.
            const CAP: u64 = 20_000;
            /// UCT's exploration constant.
            const C: f64 = 1.4;

            struct Ordered(Rng);
            impl ChanceSource for Ordered {
                const FLAG: SourceFlag = SourceFlag::Tape;
                fn chance(&mut self, p: Purpose, bound: u32) -> Result<u32, ChanceError> {
                    match p {
                        Purpose::Seating => Ok(0),
                        _ => self.0.chance(p, bound),
                    }
                }
                fn shuffle(&mut self, order: &mut [u16]) -> Result<(), ChanceError> {
                    for (k, s) in order.iter_mut().enumerate() {
                        *s = k as u16;
                    }
                    Ok(())
                }
            }

            pub struct W<'b> {
                g: Box<St>,
                d: Box<Dv>,
                x: Box<Scratch>,
                book: &'b RealBook,
            }

            pub struct Root {
                g: Box<St>,
                d: Box<Dv>,
                dec: Decision,
                pub turn: u32,
                pub creatures: usize,
                pub options: usize,
            }

            struct Node {
                kids: Vec<u32>,
                opts: Vec<u16>,
                n: u32,
                w: f64,
                seat: u8,
            }

            impl<'b> W<'b> {
                pub fn start(book: &'b RealBook, decks: [&[u16]; 2], ordered: bool, seed: u64) -> (Self, Outcome) {
                    let mut w = W { g: Box::new(St::EMPTY), d: Box::new(Dv::ZERO), x: Box::new(Scratch::ZERO), book };
                    w.g.set_rng(&Xoshiro256::from_seed(seed));
                    let setup = Setup { decks: &decks, life: 20, format: FormatId::Limited as u8 };
                    let opts = Options { autopay: true };
                    let o = if ordered {
                        let mut src = Ordered(Rng::new(Xoshiro256::from_seed(seed)));
                        let o = {
                            let mut env = Env::new(&mut src, book, &mut *w.x);
                            let mut log = ();
                            {
                                let mut cx = Ctx::<NoJournal, (), St, Ordered>::new(&mut w.g, &mut w.d, &mut log, &mut env);
                                game::start_with(&mut cx, &setup, opts).expect("start");
                            }
                            step::<NoJournal, (), St, Ordered>(&mut w.g, &mut w.d, &mut (), &mut env).expect("first step")
                        };
                        w.g.set_rng(&src.0.state);
                        o
                    } else {
                        let mut src = StoreRng;
                        let mut env = Env::new(&mut src, book, &mut *w.x);
                        let mut log = ();
                        {
                            let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut w.g, &mut w.d, &mut log, &mut env);
                            game::start_with(&mut cx, &setup, opts).expect("start");
                        }
                        step::<NoJournal, (), St, StoreRng>(&mut w.g, &mut w.d, &mut (), &mut env).expect("first step")
                    };
                    (w, o)
                }

                fn act<J: Journal>(&mut self, d: &Decision, i: u16) -> Outcome {
                    let mut src = StoreRng;
                    let mut env = Env::new(&mut src, self.book, &mut *self.x);
                    apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i).expect("apply")
                }

                fn relist(&mut self, d: &Decision, out: &mut [u32; 1024]) -> usize {
                    let mut src = StoreRng;
                    let mut env = Env::new(&mut src, self.book, &mut *self.x);
                    let mut log = ();
                    let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut self.g, &mut self.d, &mut log, &mut env);
                    let f = cx.frame(d.frame).expect("frame");
                    let n = usize::from(d.count).min(out.len());
                    let mut sink = legal::Sink::all(&mut out[..n]);
                    legal::enumerate(&mut cx, f, d.kind, &mut sink);
                    n
                }

                fn codes(&mut self, d: &Decision, out: &mut [u32; 1024]) -> usize {
                    if let Some(c) = legal::posed(&*self.x, &*self.g, d) {
                        out[..c.len()].copy_from_slice(c);
                        return c.len();
                    }
                    self.relist(d, out)
                }

                /// The options searched: the list without priority mana abilities
                /// and mulligans.
                fn options(&mut self, d: &Decision, out: &mut [u16; 1024]) -> usize {
                    let mut buf = [0u32; 1024];
                    let n = self.codes(d, &mut buf);
                    let mut m = 0;
                    for (i, &c) in buf[..n].iter().enumerate() {
                        let k = class_of(c);
                        if (d.kind == DecisionKind::Priority && k == class::MANA) || k == class::MULLIGAN {
                            continue;
                        }
                        out[m] = i as u16;
                        m += 1;
                    }
                    if m == 0 && n > 0 {
                        out[0] = 0;
                        m = 1;
                    }
                    m
                }

                pub fn turn(&mut self) -> u32 {
                    EmitStore::regions(&mut *self.g).turn_plan.turn_no
                }

                fn creatures(&mut self, roles: Roles) -> usize {
                    let r = EmitStore::regions(&mut *self.g);
                    zone::segment(r.order, r.zones, r.index, zone::battlefield(N))
                        .iter()
                        .filter(|&&s| r.slots[usize::from(s)].card == roles.creature)
                        .count()
                }

                fn count(&mut self, z: u8) -> usize {
                    let r = EmitStore::regions(&mut *self.g);
                    zone::segment(r.order, r.zones, r.index, z).len()
                }

                fn lands(&mut self, seat: u8, id: u16) -> usize {
                    let r = EmitStore::regions(&mut *self.g);
                    zone::segment(r.order, r.zones, r.index, zone::battlefield(N))
                        .iter()
                        .map(|&s| &r.slots[usize::from(s)])
                        .filter(|s| s.card == id && s.owner() == seat)
                        .count()
                }

                /// The build-up policy's answer.
                fn build(&mut self, d: &Decision, roles: Roles) -> u16 {
                    let mut buf = [0u32; 1024];
                    let n = self.codes(d, &mut buf);
                    let acts: Vec<Action> = buf[..n].iter().map(|&c| decode(c)).collect();
                    let idle = acts.iter().position(|a| matches!(a, Action::Pass | Action::Keep | Action::Done)).unwrap_or(0);
                    if d.kind == DecisionKind::Choose {
                        // Discards: burn first, then a creature, then a land of either kind in order.
                        let rank = |c: u16| [roles.burn, roles.creature, roles.lands[0]].iter().position(|&x| x == c).unwrap_or(3);
                        let of = |c: u32| if class_of(c) == class::CHOOSE { legal::arg_of(c).checked_sub(OBJECT_BASE) } else { None };
                        let best = (0..n).filter_map(|i| of(buf[i]).map(|s| (rank(card(&mut self.g, s as u16)), i))).min();
                        return best.map_or(idle, |b| b.1) as u16;
                    }
                    if !self.first_main(d) {
                        return idle as u16;
                    }
                    let [a, b] = roles.lands;
                    let order = if self.lands(d.seat, b) < self.lands(d.seat, a) { [b, a] } else { [a, b] };
                    for id in order {
                        let at = acts.iter().position(|x| matches!(x, Action::PlayLand { slot, .. } if card(&mut self.g, *slot) == id));
                        if let Some(i) = at {
                            return i as u16;
                        }
                    }
                    let at = acts.iter().position(|x| matches!(x, Action::Cast { slot, .. } if card(&mut self.g, *slot) == roles.creature));
                    at.unwrap_or(idle) as u16
                }

                fn first_main(&mut self, d: &Decision) -> bool {
                    let r = EmitStore::regions(&mut *self.g);
                    d.kind == DecisionKind::Priority
                        && r.turn_plan.cursor == gx_core::control::step::id::MAIN1
                        && d.seat == r.header.seat_fields[2]
                        && zone::segment(r.order, r.zones, r.index, zone::stack(N)).is_empty()
                }

                fn winner(&self) -> Option<usize> {
                    match self.g.header.seat_fields[5] {
                        1 => Some(0),
                        2 => Some(1),
                        _ => None,
                    }
                }

                fn load(&mut self, r: &Root) {
                    fk::fork(&r.g, &r.d, &mut self.g, &mut self.d);
                    legal::clear_tag(&mut self.x.legal_tag);
                }

                fn rollout<J: Journal>(&mut self, mut o: Outcome, rng: &mut u64, t: &mut Tally) {
                    let mut opts = [0u16; 1024];
                    for _ in 0..CAP {
                        let Outcome::Decision(d) = o else { return };
                        let n = self.options(&d, &mut opts);
                        t.choices += u64::from(n > 1);
                        t.kinds[d.kind as usize] += 1;
                        let i = opts[draw(rng, n)];
                        o = self.act::<J>(&d, i);
                        t.decisions += 1;
                    }
                    t.capped += 1;
                }
            }

            fn note(w: &mut W, t: &mut Tally) {
                t.games += 1;
                t.turns += u64::from(w.turn());
                match w.winner() {
                    Some(s) => t.wins[s] += 1,
                    None => t.draws += 1,
                }
            }

            pub fn root(book: &RealBook, decks: [&[u16]; 2], roles: Roles, turn: u32, crowd: usize) -> Root {
                // Games of seeds 1, 2, ... until one reaches such a position.
                for seed in 1..1_000u64 {
                    let mut rng = seed;
                    let libs = decks.map(|d| {
                        let mut d = d.to_vec();
                        for i in (1..d.len()).rev() {
                            d.swap(i, draw(&mut rng, i + 1));
                        }
                        d
                    });
                    let (mut w, mut o) = W::start(book, [&libs[0], &libs[1]], true, seed);
                    let mut opts = [0u16; 1024];
                    while let Outcome::Decision(d) = o {
                        let n = w.options(&d, &mut opts);
                        if n >= 2 && w.turn() >= turn && w.first_main(&d) && w.creatures(roles) >= crowd {
                            let (t, c) = (w.turn(), w.creatures(roles));
                            let hands = [0, 1].map(|s| w.count(zone::hand(s)));
                            let field = w.count(zone::battlefield(N));
                            eprintln!(
                                "root: seed {seed} turn {t} creatures {c} permanents {field} hands {hands:?} options {n} life {:?}",
                                [w.g.seats[0].life, w.g.seats[1].life]
                            );
                            return Root { g: w.g, d: w.d, dec: d, turn: t, creatures: c, options: n };
                        }
                        let i = w.build(&d, roles);
                        o = w.act::<NoJournal>(&d, i);
                    }
                }
                panic!("no such position");
            }

            #[inline(never)]
            fn counted_playouts(w: &mut W, r: &Root, n: u64) -> Tally {
                let mut t = Tally::default();
                let mut rng = 7u64;
                for _ in 0..n {
                    w.load(r);
                    w.rollout::<NoJournal>(Outcome::Decision(r.dec), &mut rng, &mut t);
                    note(w, &mut t);
                }
                t
            }

            pub fn playouts(book: &RealBook, r: &Root, n: u64) -> Tally {
                let mut w = blank(book);
                counted_playouts(&mut w, r, n)
            }

            fn blank(book: &RealBook) -> W<'_> {
                W { g: Box::new(St::EMPTY), d: Box::new(Dv::ZERO), x: Box::new(Scratch::ZERO), book }
            }

            #[inline(never)]
            fn counted_fork(w: &mut W, r: &Root, n: u64) {
                for _ in 0..n {
                    w.load(black_box(r));
                    black_box(&mut *w.g);
                }
            }

            pub fn forks(book: &RealBook, r: &Root, n: u64) -> Tally {
                counted_fork(&mut blank(book), r, n);
                Tally { games: n, ..Tally::default() }
            }

            #[inline(never)]
            fn counted_list(w: &mut W, r: &Root, n: u64) -> u64 {
                let mut out = [0u32; 1024];
                let mut s = 0;
                for _ in 0..n {
                    s += black_box(w.relist(black_box(&r.dec), &mut out)) as u64;
                }
                s
            }

            pub fn lists(book: &RealBook, r: &Root, n: u64) -> Tally {
                let mut w = blank(book);
                w.load(r);
                Tally { games: n, decisions: counted_list(&mut w, r, n), ..Tally::default() }
            }

            fn mark(w: &mut W) -> gx_state::journal::MarkHandle {
                open_mark::<Undo, (), St>(&mut *w.g, &()).expect("mark")
            }

            /// Rolls back and poses the root again (its tag moved).
            fn undo(w: &mut W, h: gx_state::journal::MarkHandle) -> Decision {
                let mut keeps = [Event::ZERO; 4];
                rollback::<Undo, (), St>(&mut w.g, &mut w.d, &mut (), h, &mut keeps, &[]).expect("rollback");
                let mut src = StoreRng;
                let mut env = Env::new(&mut src, w.book, &mut *w.x);
                match step::<NoJournal, (), St, StoreRng>(&mut w.g, &mut w.d, &mut (), &mut env) {
                    Ok(Outcome::Decision(d)) => d,
                    o => panic!("pose again: {o:?}"),
                }
            }

            #[inline(never)]
            fn counted_try(w: &mut W, r: &Root, n: u64, opts: &[u16]) {
                let mut d = r.dec;
                for i in 0..n {
                    let h = mark(w);
                    black_box(w.act::<Undo>(&d, opts[i as usize % opts.len()]));
                    d = undo(w, h);
                }
            }

            pub fn tries(book: &RealBook, r: &Root, n: u64) -> Tally {
                let mut w = blank(book);
                w.load(r);
                let mut opts = [0u16; 1024];
                let m = w.options(&r.dec, &mut opts);
                counted_try(&mut w, r, n, &opts[..m]);
                Tally { games: n, ..Tally::default() }
            }

            /// UCT over the root: one simulation makes a child of the root (a
            /// copy, or a mark), descends, adds one node, plays to the end (or,
            /// with `leaf`, reads the life totals at once), and backs the value
            /// up. A node's children are its options by index; the actor of each
            /// node maximises its own value.
            #[inline(never)]
            fn counted_uct(w: &mut W, r: &Root, sims: u64, leaf: bool, marks: bool) -> Tally {
                let mut t = Tally::default();
                let mut rng = 7u64;
                let mut nodes: Vec<Node> = vec![new_node(w, r)];
                let mut path: Vec<usize> = Vec::new();
                let mut dec = r.dec;
                for _ in 0..sims {
                    let h = if marks {
                        Some(mark(w))
                    } else {
                        w.load(r);
                        None
                    };
                    let v = if marks {
                        simulate::<Undo>(w, dec, &mut nodes, &mut path, &mut rng, leaf, &mut t)
                    } else {
                        simulate::<NoJournal>(w, dec, &mut nodes, &mut path, &mut rng, leaf, &mut t)
                    };
                    for &k in &path {
                        let nd = &mut nodes[k];
                        nd.n += 1;
                        nd.w += v;
                    }
                    if let Some(h) = h {
                        dec = undo(w, h);
                    }
                }
                t.nodes = nodes.len() as u64;
                t.best = nodes[0]
                    .kids
                    .iter()
                    .enumerate()
                    .max_by_key(|(_, k)| if **k == 0 { 0 } else { nodes[**k as usize].n })
                    .map_or(0, |(i, _)| i);
                t
            }

            fn new_node(w: &mut W, r: &Root) -> Node {
                w.load(r);
                node_at(w, &r.dec)
            }

            fn node_at(w: &mut W, d: &Decision) -> Node {
                let mut opts = [0u16; 1024];
                let n = w.options(d, &mut opts);
                Node { kids: vec![0; n], opts: opts[..n].to_vec(), n: 0, w: 0.0, seat: d.answerer }
            }

            /// Returns seat 0's value in 0..=1.
            fn simulate<J: Journal>(
                w: &mut W, dec: Decision, nodes: &mut Vec<Node>, path: &mut Vec<usize>, rng: &mut u64, leaf: bool, t: &mut Tally,
            ) -> f64 {
                path.clear();
                path.push(0);
                let mut at = 0usize;
                let mut o = Outcome::Decision(dec);
                while let Outcome::Decision(d) = o {
                    let i = pick(nodes, at);
                    o = w.act::<J>(&d, nodes[at].opts[i]);
                    t.tree_steps += 1;
                    let kid = nodes[at].kids[i] as usize;
                    if kid != 0 {
                        at = kid;
                        path.push(at);
                        continue;
                    }
                    let nd = match o {
                        Outcome::Decision(d) => node_at(w, &d),
                        _ => Node { kids: Vec::new(), opts: Vec::new(), n: 0, w: 0.0, seat: 0 },
                    };
                    nodes.push(nd);
                    let k = nodes.len() - 1;
                    nodes[at].kids[i] = k as u32;
                    path.push(k);
                    break;
                }
                if leaf && matches!(o, Outcome::Decision(_)) {
                    t.games += 1;
                    let (a, b) = (f64::from(w.g.seats[0].life), f64::from(w.g.seats[1].life));
                    return 0.5 + (a - b).clamp(-20.0, 20.0) / 40.0;
                }
                w.rollout::<J>(o, rng, t);
                note(w, t);
                w.winner().map_or(0.5, |s| if s == 0 { 1.0 } else { 0.0 })
            }

            fn pick(nodes: &[Node], at: usize) -> usize {
                let nd = &nodes[at];
                let l = f64::from(nd.n.max(1)).ln();
                let mut best = (0, f64::MIN);
                for (i, &k) in nd.kids.iter().enumerate() {
                    if k == 0 {
                        return i;
                    }
                    let c = &nodes[k as usize];
                    let n = f64::from(c.n);
                    let q = c.w / n;
                    let q = if nd.seat == 0 { q } else { 1.0 - q };
                    let u = q + C * (l / n).sqrt();
                    if u > best.1 {
                        best = (i, u);
                    }
                }
                best.0
            }

            pub fn uct(book: &RealBook, r: &Root, sims: u64, leaf: bool, marks: bool) -> Tally {
                let mut w = blank(book);
                counted_uct(&mut w, r, sims, leaf, marks)
            }

            // ------------------------------------------------ the scripted game

            fn find(w: &mut W, d: &Decision, f: impl Fn(&Action, &mut St) -> bool) -> u16 {
                let mut buf = [0u32; 1024];
                let n = w.codes(d, &mut buf);
                let at = buf[..n].iter().position(|&c| f(&decode(c), &mut w.g));
                match at {
                    Some(i) => i as u16,
                    None => panic!("no such action at {d:?}: {:?}", buf[..n].iter().map(|&c| decode(c)).collect::<Vec<_>>()),
                }
            }

            fn card(g: &mut St, slot: u16) -> u16 {
                EmitStore::regions(g).slots[usize::from(slot)].card
            }

            struct Line {
                o: Outcome,
                log: Vec<u16>,
                passes: u32,
            }

            impl Line {
                fn d(&self) -> Decision {
                    match self.o {
                        Outcome::Decision(d) => d,
                        o => panic!("the game stopped early: {o:?}"),
                    }
                }
                fn go(&mut self, w: &mut W, i: u16) {
                    let d = self.d();
                    self.o = w.act::<NoJournal>(&d, i);
                    self.log.push(i);
                }
                /// The answer that does nothing: pass, or finish the declaration.
                fn idle(&mut self, w: &mut W) {
                    let d = self.d();
                    let i = find(w, &d, |a, _| matches!(a, Action::Pass | Action::Keep | Action::Done));
                    self.passes += u32::from(d.kind == DecisionKind::Priority);
                    self.go(w, i);
                }
                fn cast(&mut self, w: &mut W, card_id: u16, taps: u32, target: Option<u32>) {
                    for _ in 0..taps {
                        let d = self.d();
                        let i = find(w, &d, |a, _| matches!(a, Action::Mana { .. }));
                        self.go(w, i);
                    }
                    let d = self.d();
                    let i = find(w, &d, |a, g| matches!(a, Action::Cast { slot, .. } if card(g, *slot) == card_id));
                    self.go(w, i);
                    while let Outcome::Decision(d) = self.o {
                        if d.kind != DecisionKind::Choose {
                            break;
                        }
                        let mut buf = [0u32; 1024];
                        let n = w.codes(&d, &mut buf);
                        let i = buf[..n]
                            .iter()
                            .position(|&c| class_of(c) == class::CHOOSE && Some(legal::arg_of(c)) == target)
                            .unwrap_or(0);
                        self.go(w, i as u16);
                    }
                    while matches!(self.o, Outcome::Decision(_)) && {
                        let r = EmitStore::regions(&mut *w.g);
                        !zone::segment(r.order, r.zones, r.index, zone::stack(N)).is_empty()
                    } {
                        self.idle(w);
                    }
                }
            }

            /// Plays the script once and returns the root at its first main
            /// phase, the answers from there, and a line on the game.
            fn transcript(book: &RealBook, decks: [&[u16]; 2], roles: Roles, script: &str) -> (Root, Vec<u16>, String) {
                let (mut w, o) = W::start(book, decks, true, 1);
                let mut l = Line { o, log: Vec::new(), passes: 0 };
                let mut root = None;
                for line in script.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
                    let p: Vec<&str> = line.split_whitespace().collect();
                    let num = |i: usize| p[i].parse::<u32>().expect("number");
                    match p[0] {
                        "main" => {
                            let (turn, seat) = (num(1), num(2) as u8 - 1);
                            loop {
                                let d = l.d();
                                if w.turn() == turn && d.seat == seat && w.first_main(&d) {
                                    break;
                                }
                                assert!(w.turn() <= turn, "past turn {turn}");
                                l.idle(&mut w);
                            }
                            if root.is_none() {
                                let mut c = blank(book);
                                fk::fork(&w.g, &w.d, &mut c.g, &mut c.d);
                                root = Some(Root { g: c.g, d: c.d, dec: l.d(), turn, creatures: 0, options: 0 });
                                l.log.clear();
                                l.passes = 0;
                            }
                        }
                        "land" => {
                            let i = find(&mut w, &l.d(), |a, _| matches!(a, Action::PlayLand { .. }));
                            l.go(&mut w, i);
                        }
                        "creature" => l.cast(&mut w, roles.creature, 2, None),
                        "burn_player" => l.cast(&mut w, roles.burn, 1, Some(2 - num(1))),
                        "burn_creature" => {
                            let r = EmitStore::regions(&mut *w.g);
                            let slot = zone::segment(r.order, r.zones, r.index, zone::battlefield(N))
                                .iter()
                                .copied()
                                .find(|&s| r.slots[usize::from(s)].card == roles.creature)
                                .expect("a creature");
                            l.cast(&mut w, roles.burn, 1, Some(u32::from(slot) + OBJECT_BASE));
                        }
                        "attack" => {
                            while l.d().kind != DecisionKind::DeclareAttackers {
                                l.idle(&mut w);
                            }
                            let i = find(&mut w, &l.d(), |a, _| matches!(a, Action::Attack { .. }));
                            l.go(&mut w, i);
                        }
                        "life" => {
                            let have = [w.g.seats[0].life, w.g.seats[1].life];
                            let want = [p[1].parse::<i32>().expect("life"), p[2].parse::<i32>().expect("life")];
                            assert_eq!(have, want, "life totals at turn {}", w.turn());
                        }
                        k => panic!("script word {k}"),
                    }
                }
                assert!(matches!(l.o, Outcome::Over), "the script must end the game: {:?}", l.o);
                let s = format!(
                    "script: turns {} answers {} of them priority passes {} life {:?} winner {:?}",
                    w.turn(), l.log.len(), l.passes, [w.g.seats[0].life, w.g.seats[1].life], w.winner()
                );
                (root.expect("a main line"), l.log, s)
            }

            #[inline(never)]
            fn counted_script(w: &mut W, r: &Root, log: &[u16]) -> Outcome {
                let mut o = Outcome::Decision(r.dec);
                for &i in log {
                    let Outcome::Decision(d) = o else { break };
                    o = w.act::<NoJournal>(&d, i);
                }
                o
            }

            pub fn scripted(book: &RealBook, decks: [&[u16]; 2], roles: Roles, script: &str, games: u64) -> Tally {
                let (r, log, s) = transcript(book, decks, roles, script);
                eprintln!("{s}");
                let mut w = blank(book);
                let mut t = Tally::default();
                for _ in 0..games {
                    w.load(&r);
                    let o = counted_script(&mut w, &r, &log);
                    assert!(matches!(o, Outcome::Over));
                    t.decisions += log.len() as u64;
                    note(&mut w, &mut t);
                }
                t
            }

            /// The scripted game under vizier's `engine-comparison` protocol: the worlds are made and loaded before the
            /// clock, only the answers are timed, round 0 is a warm-up, and every end state is checked after the clock.
            /// `list` also asks for the searched options at every decision. Gives nanoseconds a round.
            pub fn timed(book: &RealBook, decks: [&[u16]; 2], roles: Roles, script: &str, games: usize, rounds: usize, list: bool) -> Vec<u128> {
                let (r, log, s) = transcript(book, decks, roles, script);
                eprintln!("{s}");
                let mut out = Vec::new();
                for round in 0..=rounds {
                    let mut ws: Vec<W> = (0..games)
                        .map(|_| {
                            let mut w = blank(book);
                            w.load(&r);
                            w
                        })
                        .collect();
                    let gate = super::gate(round);
                    let t = std::time::Instant::now();
                    for w in &mut ws {
                        if list {
                            black_box(listed_script(w, &r, &log));
                        } else {
                            black_box(counted_script(w, &r, &log));
                        }
                    }
                    let ns = t.elapsed().as_nanos();
                    super::ungate(gate);
                    for w in &mut ws {
                        assert_eq!((w.turn(), w.winner()), (9, Some(0)));
                        assert_eq!([w.g.seats[0].life, w.g.seats[1].life], [18, -1]);
                    }
                    if round > 0 {
                        out.push(ns);
                    }
                }
                out
            }

            /// One search step at every position of the script, as vizier's traversal bench does it: copy the position and play,
            /// or (`undo`) play and take back. Every answer makes the next list of options. Returns the steps timed.
            pub fn branch(book: &RealBook, decks: [&[u16]; 2], roles: Roles, script: &str, repeats: usize, rounds: usize, undo_it: bool) -> usize {
                let (r, log, s) = transcript(book, decks, roles, script);
                eprintln!("{s}");
                let mut w = blank(book);
                w.load(&r);
                let mut at = Vec::new();
                let mut o = Outcome::Decision(r.dec);
                for &i in &log {
                    let Outcome::Decision(d) = o else { break };
                    let mut c = blank(book);
                    fk::fork(&w.g, &w.d, &mut c.g, &mut c.d);
                    at.push((Root { g: c.g, d: c.d, dec: d, turn: 0, creatures: 0, options: 0 }, i));
                    o = w.act::<NoJournal>(&d, i);
                }
                for round in 0..=rounds {
                    let gate = super::gate(round);
                    for _ in 0..repeats {
                        for (r, i) in &at {
                            w.load(black_box(r));
                            if undo_it {
                                let h = mark(&mut w);
                                black_box(w.act::<Undo>(&r.dec, *i));
                                black_box(undo(&mut w, h));
                            } else {
                                black_box(w.act::<NoJournal>(&r.dec, *i));
                            }
                        }
                    }
                    super::ungate(gate);
                }
                at.len() * repeats * rounds
            }

            #[inline(never)]
            fn listed_script(w: &mut W, r: &Root, log: &[u16]) -> Outcome {
                let mut o = Outcome::Decision(r.dec);
                let mut opts = [0u16; 1024];
                for &i in log {
                    let Outcome::Decision(d) = o else { break };
                    black_box(w.options(&d, &mut opts));
                    o = w.act::<NoJournal>(&d, i);
                }
                o
            }

            pub fn sizes() -> [usize; 3] {
                [size_of::<St>(), size_of::<Dv>(), size_of::<Scratch>()]
            }
        }
    };
}

world!(two, n2);
world!(four, n4);

fn main() -> ExitCode {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.len() < 5 {
        eprintln!("usage: see the module comment");
        return ExitCode::from(2);
    }
    let names = Names::load().expect("card release");
    let pool = Pool::load().expect("card release");
    let read = |f: &str| list_of(&read_list(&names, std::path::Path::new(f)).expect("deck").1);
    let lists = [read(&a[1]), read(&a[2])];
    let linked = match link::link(&pool, &lists) {
        Ok(l) => l,
        Err(r) => {
            eprintln!("link refused: {:?}", r.by_reason);
            return ExitCode::FAILURE;
        }
    };
    let book: &RealBook = &linked.book;
    let decks: [&[u16]; 2] = [&linked.decks[0], &linked.decks[1]];
    let mut roles = Roles::default();
    use gx_compile::layout::types::{CREATURE, INSTANT, LAND};
    for &c in decks[0].iter().chain(decks[1]) {
        let t = book.row(c).map_or(0, |r| r.types);
        if t & CREATURE != 0 {
            roles.creature = c;
        }
        if t & INSTANT != 0 {
            roles.burn = c;
        }
        if t & LAND != 0 && !roles.lands.contains(&c) {
            let at = usize::from(roles.lands[0] != 0);
            roles.lands[at] = c;
        }
    }
    let n: u64 = a[4].parse().expect("count");
    let has = |w: &str| a.iter().skip(5).any(|x| x == w);
    if a[0] == "timed" {
        // timed DECK_A DECK_B SCRIPT GAMES ROUNDS [list]: one line of milliseconds a game, a round each.
        let s = std::fs::read_to_string(&a[3]).expect("script");
        let rounds: usize = a[5].parse().expect("rounds");
        let v = two::timed(book, decks, roles, &s, n as usize, rounds, has("list"));
        let ms: Vec<String> = v
            .iter()
            .map(|&ns| format!("{:.5}", ns as f64 / 1e6 / n as f64))
            .collect();
        println!("{}", ms.join(" "));
        return ExitCode::SUCCESS;
    }
    if a[0] == "branch" {
        // branch DECK_A DECK_B SCRIPT REPEATS ROUNDS [undo]: the number of steps between the counters.
        let s = std::fs::read_to_string(&a[3]).expect("script");
        let rounds: usize = a[5].parse().expect("rounds");
        println!(
            "steps {}",
            two::branch(book, decks, roles, &s, n as usize, rounds, has("undo"))
        );
        return ExitCode::SUCCESS;
    }
    macro_rules! run {
        ($m:ident) => {{
            let t0;
            let t;
            if a[0] == "script" {
                let s = std::fs::read_to_string(&a[3]).expect("script");
                t0 = cpu_ns();
                t = $m::scripted(book, decks, roles, &s, n);
            } else {
                let (turn, crowd) = a[3].split_once('@').unwrap_or((&a[3], "0"));
                let r = $m::root(
                    book,
                    decks,
                    roles,
                    turn.parse().expect("turn"),
                    crowd.parse().expect("creatures"),
                );
                t0 = cpu_ns();
                t = match a[0].as_str() {
                    "playout" => $m::playouts(book, &r, n),
                    "uct" => $m::uct(book, &r, n, has("leaf"), has("mark")),
                    "fork" => $m::forks(book, &r, n),
                    "list" => $m::lists(book, &r, n),
                    "try" => $m::tries(book, &r, n),
                    k => panic!("mode {k}"),
                };
            }
            (t, cpu_ns() - t0, $m::sizes())
        }};
    }
    let (t, ns, sizes) = if has("n4") { run!(four) } else { run!(two) };
    println!(
        "{} n={n} cpu_ms={} us_per={:.3} sizes={sizes:?} {t:?}",
        a[0],
        ns / 1_000_000,
        ns as f64 / 1000.0 / n as f64
    );
    ExitCode::SUCCESS
}
