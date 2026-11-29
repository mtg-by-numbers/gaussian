// The real-card game at one layout, included by `transition.rs` after
// `world.rs` (St, Dv, N, Scratch in scope). A fixed deterministic policy
// plays four decks of real cards (`crate::real`): every seat keeps, plays a
// land at its first precombat-main priority (a host stand-in: playing a land
// is not a listed action yet, so the driver moves it with `act`, cause
// `Play`, and then passes), casts the first castable spell at its
// postcombat-main priority with an empty stack, pays from the mana window
// in listed order, targets an opponent (a seat, then an object it owns)
// where it can, attacks with everything and blocks nothing. The policy's
// own reads use fixed arrays, so a game runs under the armed checking
// allocator.

use gx_core::control::step::id as stepid;
use gx_core::legal::{self, arg_of, class, class_of};

use crate::real::{self, Real};

/// What one real game did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RealStats {
    /// Turns begun.
    pub turns: u32,
    /// Decisions posed and answered.
    pub decisions: u64,
    /// Spells cast (a `CAST` answered).
    pub casts: u32,
    /// Lands played (the host stand-in).
    pub lands: u32,
    /// Attackers declared.
    pub attacks: u32,
    /// Life lost by seats during the combat steps (combat damage to players).
    pub combat_damage: i64,
    /// The game ended.
    pub over: bool,
    /// Allocations seen while armed.
    pub allocs: u32,
}

/// One real-card game: store, `derived`, `Scratch` and the program.
pub struct RealWorld {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    /// The program and decks.
    pub real: Real,
    land_turn: [u32; N],
    turn: u32,
    active: u8,
    /// The counts so far.
    pub stats: RealStats,
}

fn real_error(m: real::Missing) -> Error {
    Error::at("real cards", m)
}

impl RealWorld {
    /// A started game of the four real decks, stepped to its first decision.
    /// `Ok(None)` when the release is absent.
    pub fn started() -> Result<Option<(Self, Decision)>, Error> {
        if N != 4 {
            return Err(Error::at("real_game", "four-seat decks only"));
        }
        let real = match real::load() {
            Ok(r) => r,
            Err(real::Missing::Absent) => return Ok(None),
            Err(e) => return Err(real_error(e)),
        };
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(3));
        let mut w = Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            real,
            land_turn: [u32::MAX; N],
            turn: 0,
            active: u8::MAX,
            stats: RealStats::default(),
        };
        let decks: [&[u16]; N] = core::array::from_fn(|i| w.real.decks[i % 4].as_slice());
        {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &w.real.book, &mut *w.x);
            let mut log = ();
            let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut w.g, &mut w.d, &mut log, &mut env);
            game::start(
                &mut cx,
                &Setup {
                    decks: &decks,
                    life: 20,
                    format: 0,
                },
            )
            .map_err(Error::of("start"))?;
        }
        let o = w.step().map_err(Error::of("first step"))?;
        let d = decision(o, "first step")?;
        Ok(Some((w, d)))
    }

    fn step(&mut self) -> Result<Outcome, StepError> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.real.book, &mut *self.x);
        step::<NoJournal, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env)
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Result<Outcome, StepError> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.real.book, &mut *self.x);
        apply::<NoJournal, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i)
    }

    /// Copies `from`'s store, `derived` and counters (a restart).
    pub fn copy_from(&mut self, from: &RealWorld) {
        *self.g = *from.g;
        *self.d = *from.d;
        self.land_turn = from.land_turn;
        self.turn = from.turn;
        self.active = from.active;
        self.stats = from.stats;
    }

    fn cursor(&mut self) -> u8 {
        EmitStore::regions(&mut *self.g).turn_plan.cursor
    }

    fn life(&self) -> i64 {
        self.g.seats.iter().take(N).map(|s| i64::from(s.life)).sum()
    }

    /// The posing frame's legal list into `out`; returns its length.
    fn list(&mut self, d: &Decision, out: &mut [u32; 512]) -> usize {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.real.book, &mut *self.x);
        let mut log = ();
        let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut self.g, &mut self.d, &mut log, &mut env);
        let Some(f) = cx.frame(d.frame) else { return 0 };
        let n = (u32::from(d.count) as usize).min(out.len());
        for (i, e) in out.iter_mut().enumerate().take(n) {
            *e = legal::nth(&mut cx, f, d.kind, i as u32).unwrap_or(0);
        }
        n
    }

    fn owner_of(&mut self, slot: u32) -> u8 {
        let r = EmitStore::regions(&mut *self.g);
        r.slots.get(slot as usize).map_or(u8::MAX, |s| s.owner())
    }

    /// A land in `seat`'s hand, if any.
    fn land_in_hand(&mut self, seat: u8) -> Option<ObjRef> {
        let r = EmitStore::regions(&mut *self.g);
        let hand = zone::segment(r.order, r.zones, r.index, zone::hand(usize::from(seat)));
        hand.iter().copied().find_map(|s| {
            let sl = r.slots.get(usize::from(s))?;
            let row = self.real.book.row(sl.card)?;
            (row.types & gx_compile::poc::types::LAND != 0).then_some(ObjRef {
                slot: s,
                incarnation: sl.incarnation,
            })
        })
    }

    fn play_land(&mut self, o: ObjRef) -> Result<(), Error> {
        let to = pack_dest(zone::battlefield(N), Pos::Bottom);
        let ev = Event::zone_move(0, o.to_u32(), to, Cause::Play);
        let mut pcx = PullCx::new(&self.real.book, &mut *self.x);
        act::act::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &mut pcx, &[ev], &[], &[])
            .map_err(Error::of("play land"))?;
        self.stats.lands += 1;
        Ok(())
    }

    /// The policy's answer to `d`, as an index into its list.
    fn choose(&mut self, d: &Decision) -> Result<u16, Error> {
        let mut codes = [0u32; 512];
        let n = self.list(d, &mut codes);
        let codes = &codes[..n];
        let find = |c: u8| codes.iter().position(|&x| class_of(x) == c);
        let at = |i: Option<usize>| i.map_or(0, |i| i as u16);
        Ok(match d.kind {
            DecisionKind::Mulligan => at(find(class::KEEP)),
            DecisionKind::Priority => {
                let active = self.g.header.seat_fields[2];
                let empty = World::stack_of(&mut self.g) == 0;
                let c = self.cursor();
                if d.seat == active && empty && c == stepid::MAIN1 && self.land_turn[usize::from(d.seat)] != self.turn {
                    self.land_turn[usize::from(d.seat)] = self.turn;
                    if let Some(o) = self.land_in_hand(d.seat) {
                        self.play_land(o)?;
                    }
                    0
                } else if d.seat == active && empty && c == stepid::MAIN2 {
                    match find(class::CAST) {
                        Some(i) => {
                            self.stats.casts += 1;
                            i as u16
                        }
                        None => 0,
                    }
                } else {
                    0
                }
            }
            DecisionKind::DeclareAttackers => match find(class::ATTACK) {
                Some(i) => {
                    self.stats.attacks += 1;
                    i as u16
                }
                None => at(find(class::DONE)),
            },
            DecisionKind::DeclareBlockers => at(find(class::DONE)),
            DecisionKind::Choose => {
                if let Some(i) = find(class::DONE) {
                    i as u16
                } else if let Some(i) = find(class::MANA) {
                    i as u16
                } else {
                    // A target: an opponent seat, then an object an opponent owns.
                    let seat = d.seat;
                    let opp_seat = codes.iter().position(|&x| {
                        class_of(x) == class::CHOOSE && arg_of(x) < 16 && arg_of(x) != u32::from(seat)
                    });
                    let opp_obj = || {
                        codes.iter().position(|&x| {
                            class_of(x) == class::CHOOSE && arg_of(x) >= 16 && {
                                let o = arg_of(x) - 16;
                                o < 0xffff && self.owner_of(o) != seat
                            }
                        })
                    };
                    at(opp_seat.or_else(opp_obj))
                }
            }
            DecisionKind::TriggerOrder => 0,
        })
    }

    /// One policy step: answers `d` and steps to the next outcome.
    pub fn play(&mut self, d: &Decision) -> Result<Outcome, Error> {
        let active = self.g.header.seat_fields[2];
        if active != self.active {
            self.active = active;
            self.turn += 1;
            self.stats.turns += 1;
        }
        let i = self.choose(d)?;
        let c0 = self.cursor();
        let before = self.life();
        let o = self.apply(d, i).map_err(Error::of("apply"))?;
        self.stats.decisions += 1;
        if (stepid::ATTACKERS..=stepid::DAMAGE).contains(&c0) {
            self.stats.combat_damage += (before - self.life()).max(0);
        }
        if o == Outcome::Over {
            self.stats.over = true;
        }
        Ok(o)
    }
}

impl World {
    fn stack_of(g: &mut St) -> usize {
        let r = EmitStore::regions(g);
        zone::segment(r.order, r.zones, r.index, zone::stack(N)).len()
    }
}

/// Plays the real game for up to `turns` turns under the armed checking
/// allocator. `Ok(None)` when the release is absent.
pub fn real_play(turns: u32) -> Result<Option<(RealStats, Real)>, Error> {
    let Some((mut w, mut d)) = RealWorld::started()? else {
        return Ok(None);
    };
    let a = gx_alloc::check::arm();
    let mut r = Ok(());
    while w.stats.turns <= turns {
        match w.play(&d) {
            Ok(Outcome::Decision(next)) => d = next,
            Ok(_) => break,
            Err(e) => {
                r = Err(e);
                break;
            }
        }
    }
    w.stats.allocs = a.disarm();
    r?;
    let stats = w.stats;
    Ok(Some((stats, w.real)))
}

/// Turns a `real_game` bench game runs before it restarts.
const BENCH_TURNS: u32 = 40;

/// `real_game`: one policy step (choose, apply, step to the next decision)
/// of the four-seat real-card game per unit; a game that ends, or reaches
/// [`BENCH_TURNS`], restarts from its first decision (one copy). Skips
/// (zero work) when the release is absent.
pub fn real_game(n: u64) -> Result<Run, Error> {
    let Some((mut w, first)) = RealWorld::started()? else {
        eprintln!("real_game: SKIP: {}", gx_front::ogram::ABSENT);
        return Ok(Run::default());
    };
    let Some((mut snap, _)) = RealWorld::started()? else {
        return Ok(Run::default());
    };
    snap.copy_from(&w);
    let mut d = first;
    armed(|| {
        let mut work = 0u64;
        for _ in 0..n {
            match w.play(&d)? {
                Outcome::Decision(next) if w.stats.turns <= BENCH_TURNS => d = next,
                _ => {
                    w.copy_from(&snap);
                    d = first;
                }
            }
            work += 1;
        }
        Ok(work)
    })
}
