// The real-card game at one layout, included by `transition.rs` after
// `world.rs` (St, Dv, N, Scratch in scope). A fixed deterministic policy
// plays four decks of real cards (`crate::real`): every seat keeps, plays a
// land at its first precombat-main priority (the listed `SPECIAL` action,
// CR 116.2a, 305.1) and then passes, casts the first castable spell at its
// postcombat-main priority with an empty stack, pays from the mana window
// in listed order, targets an opponent (a seat, then an object it owns)
// where it can, attacks with everything and blocks nothing. The policy's
// own reads use fixed arrays, so a game runs under the armed checking
// allocator.

use gx_core::control::step::id as stepid;
use gx_core::legal::{self, arg_of, class, class_of, code};

use crate::real::{self, Real};
use crate::real_cmdr::Reach;
use gx_state::journal::Full;

/// How [`RealWorld`]'s fixed policy plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Policy {
    /// The proof-of-concept games' policy (module doc): its numbers are
    /// pinned by the stream pins and the `real_game` bench rows.
    Poc,
    /// The Commander game's ([`crate::real_cmdr`]): the same, and also it
    /// casts its commander whenever that is listed at its own main-phase
    /// priority with an empty stack (CR 903.8), activates the first listed
    /// ability at its postcombat main when nothing is castable (at most
    /// [`ACTIVATIONS`] a turn, so a free ability cannot loop), answers a
    /// `Choose` that is not a mana window with its first listed option
    /// (targets, modes, cards, replacement and state-based offers) and
    /// orders triggers first listed first.
    Commander,
    /// Uniform over the posed list, the Commander game's setup: each
    /// answer is `gx-policy`'s `random` draw (`gx_policy::random`) from the
    /// decision seed of (game seed, seat, the seat's decision ordinal), so a
    /// game is a function of its seed. No livelock guard: the driver's
    /// decision cap ends a game that does not.
    Uniform,
}

/// Activations per turn the Commander policy makes at most.
pub const ACTIVATIONS: u32 = 4;

/// A started Commander game: the world, its first decision and the census
/// family per card id (index = id - 1).
pub type CmdrStart = (RealWorld, Decision, Vec<&'static str>);

/// How a [`RealWorld`] is seated: what [`RealWorld::seat`] takes.
pub struct Seating {
    /// Each seat's library (deck `i % 4` for seat `i`).
    pub libraries: [Vec<u16>; N],
    /// Each seat's commander (CR 903.3), set up in the command zone.
    pub commanders: [Option<u16>; N],
    /// The store's random seed.
    pub seed: u64,
    /// Commander rules: format row 0's multiplayer life (903.7) and the
    /// commanders through `commander::start_with` (903.6).
    pub commander: bool,
    /// Game options (05 "Automatic payment").
    pub options: game::Options,
    /// The policy.
    pub policy: Policy,
    /// Record the game: the `Full` journal and reach counts ([`Reach`]).
    pub record: bool,
}

/// The Commander game's counts beyond [`RealStats`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CmdrStats {
    /// Commander casts the policy chose (a `CAST` of a commander).
    pub commander_casts: u32,
    /// Abilities the policy activated (an `ACTIVATE` answered).
    pub activations: u32,
    /// Decisions by topic (`Topic` as index).
    pub by_topic: [u64; 9],
    /// Capacity stalls counted by `step` and `apply` (D6, D9).
    pub stalls: u32,
    /// Approximated mana-source listings summed across `step` and `apply`
    /// environments (saturating; report-only, never a stall).
    pub mana_approx: u32,
    /// Largest `env.mana_approx` seen in a single `step` or `apply`
    /// environment (lower bound on sources approximated in one listing;
    /// report-only, never a stall).
    pub mana_approx_max: u32,
    /// What the policy saw the engine roll back this turn.
    pub memo: Memory,
}

impl CmdrStats {
    /// Absorbs one `step` or `apply` environment's stall and
    /// approximated-mana counts (report-only; never a stall).
    pub fn absorb(&mut self, stalls: u32, approx: u32) {
        self.stalls = self.stalls.saturating_add(stalls);
        self.mana_approx = self.mana_approx.saturating_add(approx);
        self.mana_approx_max = self.mana_approx_max.max(approx);
    }
}

/// What one real game did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RealStats {
    /// Turns begun.
    pub turns: u32,
    /// Decisions posed and answered.
    pub decisions: u64,
    /// Spells cast (a `CAST` answered).
    pub casts: u32,
    /// Lands played (a `SPECIAL` answered).
    pub lands: u32,
    /// Attackers declared.
    pub attacks: u32,
    /// Life lost by seats during the combat steps (combat damage to players).
    pub combat_damage: i64,
    /// The game ended.
    pub over: bool,
    /// Seats that started with a commander (the Commander game only).
    pub commanders: u32,
    /// Allocations seen while armed.
    pub allocs: u32,
    /// The winners' seat mask (13-seat-header `winners`), 0 while the game runs.
    pub winners: u8,
    /// Each seat's life at the end.
    pub life: [i32; 4],
    /// Decisions by kind: priority, mana window, attackers, blockers,
    /// target, mulligan, trigger order.
    pub by_kind: [u64; 7],
    /// Casts the policy saw the engine roll back (and then did not pick again that turn).
    pub abandons: u32,
    /// The code the policy answered its last decision with (`u32::MAX`: none or unlisted).
    pub chosen: u32,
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
    /// The policy.
    pub policy: Policy,
    /// The Commander policy's counts.
    pub cmdr: CmdrStats,
    /// The record, when the game is recorded.
    pub reach: Option<Box<Reach>>,
    acts_turn: (u32, u32),
    /// The game seed, for [`Policy::Uniform`]'s draws.
    seed: u64,
    /// Each seat's decision ordinal so far, for [`Policy::Uniform`].
    ordinals: [u32; N],
}

fn real_error(m: real::Missing) -> Error {
    Error::at("real cards", m)
}

impl RealWorld {
    /// A started game of the four real decks, stepped to its first decision.
    /// `Ok(None)` when the release is absent.
    pub fn started() -> Result<Option<(Self, Decision)>, Error> {
        Self::started_as(false)
    }

    /// [`Self::started`]; with `commander`, at the Commander row's settings
    /// (CR 903): the row's multiplayer starting life (40, 903.7) and, for
    /// each deck that holds a legendary creature, that card as its commander
    /// in the command zone (taken out of the deck, so it stays 100 cards).
    pub fn started_as(commander: bool) -> Result<Option<(Self, Decision)>, Error> {
        Self::started_with(commander, game::Options::DEFAULT)
    }

    /// [`Self::started_as`] with game options (`autopay`: the engine pays
    /// casts by 05's rule; the same decks, deal and policy).
    pub fn started_with(commander: bool, options: game::Options) -> Result<Option<(Self, Decision)>, Error> {
        if N != 4 {
            return Err(Error::at("real_game", "four-seat decks only"));
        }
        let real = match real::load() {
            Ok(r) => r,
            Err(real::Missing::Absent) => return Ok(None),
            Err(e) => return Err(real_error(e)),
        };
        let cmdrs: [Option<u16>; N] = core::array::from_fn(|i| if commander { commander_in(&real, i % 4) } else { None });
        let libraries: [Vec<u16>; N] = core::array::from_fn(|i| {
            let d = &real.decks[i % 4];
            match cmdrs[i].and_then(|c| d.iter().position(|&x| x == c)) {
                Some(p) => d.iter().enumerate().filter(|&(j, _)| j != p).map(|(_, &x)| x).collect(),
                None => d.clone(),
            }
        });
        let seating = Seating {
            libraries,
            commanders: cmdrs,
            seed: 3,
            commander,
            // The Commander settings have always started with the default
            // options (`commander::start`); kept so its numbers stay.
            options: if commander { game::Options::DEFAULT } else { options },
            policy: Policy::Poc,
            record: false,
        };
        Self::seat(real, seating).map(Some)
    }

    /// The one constructor: a started game of `real`'s program seated as
    /// `s` says, stepped to its first decision. The proof-of-concept games
    /// ([`Self::started_with`]) and the Commander game
    /// ([`Self::commander_game`]) both come through here.
    pub fn seat(real: Real, s: Seating) -> Result<(Self, Decision), Error> {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(s.seed));
        let reach = s.record.then(|| Box::new(Reach::new(real.book.len())));
        let mut w = Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            real,
            land_turn: [u32::MAX; N],
            turn: 0,
            active: u8::MAX,
            stats: RealStats::default(),
            policy: s.policy,
            cmdr: CmdrStats { memo: Memory::seeded(s.seed), ..CmdrStats::default() },
            reach,
            acts_turn: (u32::MAX, 0),
            seed: s.seed,
            ordinals: [0; N],
        };
        let decks: [&[u16]; N] = core::array::from_fn(|i| s.libraries[i].as_slice());
        let lists: [&[u16]; N] = core::array::from_fn(|i| s.commanders[i].as_slice());
        w.stats.commanders = s.commanders.iter().filter(|c| c.is_some()).count() as u32;
        {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &w.real.book, &mut *w.x);
            // Format row 0 is Commander (`gx_prog::format::FORMATS`).
            let life = if s.commander {
                gx_core::control::commander::starting_life(0, N).unwrap_or(20)
            } else {
                20
            };
            let setup = Setup {
                decks: &decks,
                life,
                format: 0,
            };
            match w.reach.as_deref_mut() {
                None => {
                    let mut log = ();
                    let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut w.g, &mut w.d, &mut log, &mut env);
                    if s.commander {
                        gx_core::control::commander::start_with(&mut cx, &setup, &lists, s.options)
                    } else {
                        game::start_with(&mut cx, &setup, s.options)
                    }
                }
                Some(log) => {
                    let mut cx = Ctx::<Full, Reach, St, StoreRng>::new(&mut w.g, &mut w.d, log, &mut env);
                    if s.commander {
                        gx_core::control::commander::start_with(&mut cx, &setup, &lists, s.options)
                    } else {
                        game::start_with(&mut cx, &setup, s.options)
                    }
                }
            }
            .map_err(Error::of("start"))?;
        }
        let o = w.step().map_err(Error::of("first step"))?;
        let d = decision(o, "first step")?;
        Ok((w, d))
    }

    /// The Commander game of [`crate::real_cmdr`]'s four decks at `seed`:
    /// a commander at every seat, Commander rules, the Commander policy,
    /// recorded. `Ok(None)` when the release is absent.
    pub fn commander_game(seed: u64, options: game::Options) -> Result<Option<CmdrStart>, Error> {
        if N != 4 {
            return Err(Error::at("real_cmdr_game", "four-seat decks only"));
        }
        let c = match crate::real_cmdr::load() {
            Ok(c) => c,
            Err(real::Missing::Absent) => return Ok(None),
            Err(e) => return Err(real_error(e)),
        };
        Self::commander_game_from(c, seed, options)
    }

    fn step(&mut self) -> Result<Outcome, StepError> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.real.book, &mut *self.x);
        let r = match self.reach.as_deref_mut() {
            None => step::<NoJournal, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env),
            Some(log) => step::<Full, Reach, St, StoreRng>(&mut self.g, &mut self.d, log, &mut env),
        };
        self.cmdr.absorb(env.stalls, env.mana_approx);
        r
    }

    fn apply<J: Journal>(&mut self, d: &Decision, i: u16) -> Result<Outcome, StepError> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.real.book, &mut *self.x);
        let r = match self.reach.as_deref_mut() {
            None => apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i),
            Some(log) => {
                let r = apply::<Full, Reach, St, StoreRng>(&mut self.g, &mut self.d, log, &mut env, d.tag, i);
                let slots = &EmitStore::regions(&mut *self.g).slots;
                log.settle(|slot| slots.get(usize::from(slot)).map_or(0, |s| s.card));
                r
            }
        };
        self.cmdr.absorb(env.stalls, env.mana_approx);
        r
    }

    /// Copies `from`'s store, `derived` and counters (a restart).
    pub fn copy_from(&mut self, from: &RealWorld) {
        *self.g = *from.g;
        *self.d = *from.d;
        self.land_turn = from.land_turn;
        self.turn = from.turn;
        self.active = from.active;
        self.stats = from.stats;
        self.cmdr = from.cmdr;
        self.acts_turn = from.acts_turn;
    }

    fn cursor(&mut self) -> u8 {
        EmitStore::regions(&mut *self.g).turn_plan.cursor
    }

    fn life(&self) -> i64 {
        self.g.seats.iter().take(N).map(|s| i64::from(s.life)).sum()
    }

    /// The posing frame's legal list into `out`; returns its length. The
    /// list `step` filled when it posed `d` is copied from the scratch
    /// ([`legal::posed`]); only a list that did not fit is enumerated again.
    fn list(&mut self, d: &Decision, out: &mut [u32; 512]) -> usize {
        if let Some(codes) = legal::posed(&*self.x, &*self.g, d)
            && let Some(dst) = out.get_mut(..codes.len())
        {
            dst.copy_from_slice(codes);
            return codes.len();
        }
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.real.book, &mut *self.x);
        let mut log = ();
        let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut self.g, &mut self.d, &mut log, &mut env);
        let Some(f) = cx.frame(d.frame) else { return 0 };
        let n = (u32::from(d.count) as usize).min(out.len());
        let mut sink = legal::Sink::all(&mut out[..n]);
        legal::enumerate(&mut cx, f, d.kind, &mut sink);
        n
    }

    /// The decision-kind index of [`RealStats::by_kind`].
    fn kind_index(d: &Decision) -> usize {
        match d.kind {
            DecisionKind::Priority => 0,
            DecisionKind::Choose if d.topic == Topic::Mana => 1,
            DecisionKind::Choose => 4,
            DecisionKind::DeclareAttackers => 2,
            DecisionKind::DeclareBlockers => 3,
            DecisionKind::Mulligan => 5,
            DecisionKind::TriggerOrder => 6,
        }
    }

    fn owner_of(&mut self, slot: u32) -> u8 {
        let r = EmitStore::regions(&mut *self.g);
        r.slots.get(slot as usize).map_or(u8::MAX, |s| s.owner())
    }

    /// The policy's answer to `d`, as an index into its list.
    fn choose(&mut self, d: &Decision) -> Result<u16, Error> {
        let mut codes = [0u32; 512];
        let n = self.list(d, &mut codes);
        let codes = &codes[..n];
        if let Some(k) = self.stats.by_kind.get_mut(Self::kind_index(d)) {
            *k += 1;
        }
        let find = |c: u8| codes.iter().position(|&x| class_of(x) == c);
        let at = |i: Option<usize>| i.map_or(0, |i| i as u16);
        if d.kind == DecisionKind::Priority {
            self.note_priority(d, codes);
        }
        if self.policy == Policy::Uniform {
            return Ok(self.uniform(d.seat, codes.len()));
        }
        if self.policy == Policy::Commander
            && let Some(i) = self.commander_choice(d, codes)
        {
            return Ok(i);
        }
        Ok(match d.kind {
            DecisionKind::Mulligan => at(find(class::KEEP)),
            DecisionKind::Priority => {
                let active = self.g.header.seat_fields[2];
                let empty = World::stack_of(&mut self.g) == 0;
                let c = self.cursor();
                let land = find(class::SPECIAL);
                if d.seat == active && empty && c == stepid::MAIN1 && self.land_turn[usize::from(d.seat)] != self.turn {
                    self.land_turn[usize::from(d.seat)] = self.turn;
                    match land {
                        Some(i) => {
                            self.stats.lands += 1;
                            i as u16
                        }
                        None => 0,
                    }
                } else if d.seat == active && empty && c == stepid::MAIN2 {
                    match self.cast_pos(codes) {
                        Some(i) => {
                            self.stats.casts += 1;
                            self.picked_cast(d.seat, codes, i);
                            i as u16
                        }
                        None => 0,
                    }
                } else {
                    0
                }
            }
            DecisionKind::DeclareAttackers if self.declared_before(d.seat) => at(find(class::DONE)),
            DecisionKind::DeclareAttackers => match self.attack_pick(d.seat, codes) {
                Some(i) => {
                    self.stats.attacks += 1;
                    i as u16
                }
                None => {
                    self.cmdr.memo.declared = Some((d.seat, self.turn));
                    at(find(class::DONE))
                }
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

    /// [`Policy::Uniform`]'s answer for `seat` over `n` listed codes: the
    /// `random` draw of `gx_policy::draw` from the seat's next decision seed.
    fn uniform(&mut self, seat: u8, n: usize) -> u16 {
        use gx_policy::seed::{child, decision_seed, tag};
        let k = usize::from(seat) % N;
        let ordinal = self.ordinals[k];
        self.ordinals[k] = ordinal.wrapping_add(1);
        let h = child(decision_seed(self.seed, seat, u64::from(ordinal)), tag::RANDOM);
        let bound = u64::try_from(n).unwrap_or(u64::MAX).min(u64::from(u32::MAX));
        (((h >> 32) * bound) >> 32) as u16
    }

    /// A mana window: the first mana ability with no mana cost. Paying a
    /// costed one's cost with itself again is legal (CR 605.3a) and never
    /// ends, so it stalls the cast's undo mark; `None` falls through.
    fn free_mana(&mut self, d: &Decision, codes: &[u32]) -> Option<u16> {
        let slots = &EmitStore::regions(&mut *self.g).slots;
        let i = codes.iter().position(|&x| match legal::operand::decode(x) {
            legal::operand::Action::Mana { slot, ability } => slots
                .get(usize::from(slot))
                .and_then(|s| self.real.book.row(s.card))
                .and_then(|r| r.abilities.get(usize::from(ability)))
                .is_some_and(|a| a.cost == [0; 8]),
            _ => false,
        })?;
        // A source with an ability per colour: the first free ability of that
        // source whose colour the plan still needs, else the first.
        let legal::operand::Action::Mana { slot: first, .. } = legal::operand::decode(codes[i]) else {
            return Some(i as u16);
        };
        let want = self.plan_colours(d);
        for (j, &x) in codes.iter().enumerate().skip(i) {
            if let legal::operand::Action::Mana { slot, ability } = legal::operand::decode(x)
                && slot == first
                && let Some(t) = self.yield_ty(slot, ability)
                && t < 6
                && want & (1 << t) != 0
            {
                return Some(j as u16);
            }
        }
        Some(i as u16)
    }

    /// The Commander policy's answers where it differs from the
    /// proof-of-concept policy; `None` falls through to it.
    fn commander_choice(&mut self, d: &Decision, codes: &[u32]) -> Option<u16> {
        if let Some(k) = self.cmdr.by_topic.get_mut(d.topic as usize) {
            *k += 1;
        }
        match d.kind {
            // CR 903.9a: the state-based offer lists stay, then go; the
            // policy sends a dead or exiled commander home, so its tax is
            // paid on the next cast (903.8).
            DecisionKind::Choose
                if d.topic == Topic::StateBased
                    && codes == [code(class::CHOOSE, 0), code(class::CHOOSE, 1)] =>
            {
                return Some(1);
            }
            DecisionKind::Choose if d.topic != Topic::Mana => return Some(self.choose_first(d, codes)),
            DecisionKind::Choose => return self.free_mana(d, codes),
            DecisionKind::Priority => {}
            _ => return None,
        }
        let active = self.g.header.seat_fields[2];
        let c = self.cursor();
        if d.seat != active || World::stack_of(&mut self.g) != 0 {
            return None;
        }
        let main1_done = c == stepid::MAIN1 && self.land_turn[usize::from(d.seat)] == self.turn;
        if !(main1_done || c == stepid::MAIN2) {
            return None;
        }
        // CR 903.8: the commander, when it is listed.
        let seat = d.seat;
        let cmdr = codes.iter().position(|&x| {
            class_of(x) == class::CAST
                && matches!(legal::operand::decode(x), legal::operand::Action::Cast { slot, .. }
                    if gx_core::control::commander::from_command(&mut *self.g, seat, slot)
                        && !self.cmdr.memo.rolled(self.turn, slot))
        });
        if let Some(i) = cmdr {
            self.picked_cast(seat, codes, i);
            self.stats.casts += 1;
            self.cmdr.commander_casts += 1;
            return Some(i as u16);
        }
        if c != stepid::MAIN2 || self.cast_pos(codes).is_some() {
            return None;
        }
        if self.acts_turn.0 != self.turn {
            self.acts_turn = (self.turn, 0);
        }
        let act = codes.iter().position(|&x| class_of(x) == class::ACTIVATE);
        match act {
            Some(i) if self.acts_turn.1 < ACTIVATIONS => {
                self.acts_turn.1 += 1;
                self.cmdr.activations += 1;
                Some(i as u16)
            }
            _ => None,
        }
    }

    /// One policy step: answers `d` and steps to the next outcome.
    pub fn play(&mut self, d: &Decision) -> Result<Outcome, Error> {
        self.play_j::<NoJournal>(d)
    }

    /// [`Self::play`] under journal `J` (`Undo` inside a search mark).
    pub fn play_j<J: Journal>(&mut self, d: &Decision) -> Result<Outcome, Error> {
        if self.policy == Policy::Commander && self.stats.decisions >= MAX_DECISIONS {
            // A livelock guard: the game stopped making turns; a counted stall.
            self.cmdr.stalls = self.cmdr.stalls.saturating_add(1);
            return Ok(Outcome::Over);
        }
        let active = self.g.header.seat_fields[2];
        if active != self.active {
            self.active = active;
            self.turn += 1;
        }
        // Real turns: the turn plan's count of `TurnBegin`s (the mulligan
        // round is no turn).
        self.stats.turns = EmitStore::regions(&mut *self.g).turn_plan.turn_no;
        let i = self.choose(d)?;
        self.stats.chosen = self.code_at(d, i);
        let c0 = self.cursor();
        let before = self.life();
        let o = self.apply::<J>(d, i).map_err(Error::of("apply"))?;
        self.stats.decisions += 1;
        if (stepid::ATTACKERS..=stepid::DAMAGE).contains(&c0) {
            self.stats.combat_damage += (before - self.life()).max(0);
        }
        if o == Outcome::Over {
            self.stats.over = true;
        }
        self.stats.winners = self.g.header.seat_fields[5];
        for (l, s) in self.stats.life.iter_mut().zip(self.g.seats.iter()) {
            *l = s.life;
        }
        Ok(o)
    }
}

/// The first legendary creature of `real`'s deck `k` (CR 903.3: a commander), if any.
fn commander_in(real: &Real, k: usize) -> Option<u16> {
    use gx_compile::layout::types::CREATURE;
    real.decks.get(k)?.iter().copied().find(|&c| {
        real.book
            .row(c)
            .is_some_and(|r| r.types & CREATURE != 0 && r.supertypes & 2 != 0)
    })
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
    real_play_as(turns, false)
}

/// [`real_play`]; with `commander`, at Commander settings
/// ([`RealWorld::started_as`]).
pub fn real_play_as(turns: u32, commander: bool) -> Result<Option<(RealStats, Real)>, Error> {
    real_play_with(turns, commander, game::Options::DEFAULT)
}

/// [`real_play_as`] with game options: `real_play_with(turns, false,
/// Options { autopay: true })` is the automatic-payment variant (05
/// "Automatic payment").
pub fn real_play_with(turns: u32, commander: bool, options: game::Options) -> Result<Option<(RealStats, Real)>, Error> {
    let Some((mut w, mut d)) = RealWorld::started_with(commander, options)? else {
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
    real_game_with(n, game::Options::DEFAULT)
}

/// [`real_game`] with automatic payment (05 "Automatic payment"): the same
/// decks, deal and policy; a unit is still one posed decision.
pub fn real_game_autopay(n: u64) -> Result<Run, Error> {
    real_game_with(n, game::Options { autopay: true })
}

fn real_game_with(n: u64, options: game::Options) -> Result<Run, Error> {
    let Some((mut w, first)) = RealWorld::started_with(false, options)? else {
        eprintln!("real_game: SKIP: {}", gx_front::ogram::ABSENT);
        return Ok(Run::default());
    };
    let Some((mut snap, _)) = RealWorld::started_with(false, options)? else {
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

/// One Commander game ([`RealWorld::commander_game`]) played to its end or
/// past `turns` turns, under the armed checking allocator.
pub struct CmdrRun {
    /// The proof-of-concept counts.
    pub stats: RealStats,
    /// The Commander policy's counts.
    pub cmdr: CmdrStats,
    /// The record: chain hash and reach by card id.
    pub reach: Box<Reach>,
    /// The program and decks.
    pub real: Real,
    /// The census family per card id (index = id - 1).
    pub families: Vec<&'static str>,
    /// Commander casts from the command zone per seat and commander index
    /// (13-seat-cmdr `cmd_casts`).
    pub casts: [[u8; 2]; N],
    /// Commander damage per victim seat, summed over every commander
    /// (12-blob-seat `cmd_damage`), and the most from one commander.
    pub cmd_damage: [(u32, u8); N],
    /// Each seat's poison counters.
    pub poison: [u16; N],
    /// Seats that drew from an empty library (01-seat `flags`, CR 704.5b).
    pub drew_empty: u8,
    /// Seats that left the game (13-seat-header `left`).
    pub left: u8,
}

/// Plays the Commander game at `seed` for up to `turns` turns.
/// `Ok(None)` when the release is absent.
pub fn real_cmdr_play(seed: u64, turns: u32) -> Result<Option<CmdrRun>, Error> {
    let Some(start) = RealWorld::commander_game(seed, game::Options::DEFAULT)? else {
        return Ok(None);
    };
    real_cmdr_play_world(start, turns).map(Some)
}

/// `real_cmdr_game`: one policy step of the four-seat Commander game of
/// [`crate::real_cmdr::load_fixed`]'s decks per unit (seed 3, recorded); a
/// game that ends, or reaches [`BENCH_TURNS`], restarts from its first
/// decision. Skips (zero work) when the release is absent.
pub fn real_cmdr_game(n: u64) -> Result<Run, Error> {
    let Some((mut w, first, _)) = RealWorld::commander_game_fixed(3, game::Options::DEFAULT)? else {
        eprintln!("real_cmdr_game: SKIP: {}", gx_front::ogram::ABSENT);
        return Ok(Run::default());
    };
    let Some((mut snap, _, _)) = RealWorld::commander_game_fixed(3, game::Options::DEFAULT)? else {
        return Ok(Run::default());
    };
    snap.copy_from(&w);
    let mut d = first;
    armed(|| {
        let mut work = 0u64;
        for _ in 0..n {
            match w.play_j::<Full>(&d)? {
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

include!("real_game_memory.rs");
