//! CR 102.1, 611.3a, 613.8a: "during your turn" statics that make other
//! permanents creatures, one a player. A changed permanent is walked alone
//! while the turn stands, and two such statics of different players are no
//! dependency pair: each reaches and reads its own player's permanents only.
//! A pair that is one across players stays one, and every result equals a
//! rebuild from a zeroed `derived`. A static of one step (CR 500.1) is woken by the step alone.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT};
use gx_prog::filter::{Clause, Filter as ProgFilter, patch};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::n4::{Derived as Dv, N, S, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer, static_cond};
use gx_view::chars;
use gx_view::derive::{self, Buffer, Pull, ViewId};

const RELIC: u16 = 1; // an artifact
const WAKER: u16 = 10; // on your turn your artifacts are 4/4 Golem creatures
const HERALD: u16 = 11; // your creatures are also enchantments
const STIRRER: u16 = 12; // all artifacts are creatures
const CENSUS: u16 = 13; // +1/+1 to itself for each creature you control
const TIDAL: u16 = 14; // during upkeep your artifacts are creatures

const GOLEM: u16 = 7;
const SP_TYPES_REACHED: u32 = 128;

const fn st(routine: u16, parts: u8) -> [Static; 1] {
    [Static {
        routine,
        parts,
        zones: 0,
    }]
}
const S_WAKER: [Static; 1] = st(10, 3);
const S_HERALD: [Static; 1] = st(11, 1);
const S_STIRRER: [Static; 1] = st(12, 1);
const S_CENSUS: [Static; 1] = st(13, 1);
const S_TIDAL: [Static; 1] = st(14, 1);

/// "Artifacts you control", in the program filter as the compiler writes it.
struct Prog(ProgFilter);

impl Prog {
    fn new() -> Self {
        let mut f = ProgFilter::ANY;
        f.clauses[0] = Clause {
            mask: u128::from(ARTIFACT),
            want: u128::from(ARTIFACT),
            patch: patch::CTRL_EQ,
        };
        f.n = 1;
        Self(f.with_reads())
    }
}

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: match card {
                RELIC => ARTIFACT,
                CENSUS => CREATURE,
                _ => ENCHANTMENT,
            },
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn subtype_types(&self, id: u16) -> u16 {
        if id == GOLEM { CREATURE } else { 0 }
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            WAKER => &S_WAKER,
            HERALD => &S_HERALD,
            STIRRER => &S_STIRRER,
            CENSUS => &S_CENSUS,
            TIDAL => &S_TIDAL,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        let scope = |types_any, ctl| Filter {
            self_only: false,
            types_any,
            ctl,
            other: false,
            attached: false,
        };
        let mk = |layer, op, arg, filter| Part {
            ext: 0,
            layer,
            op,
            arg,
            p: 4,
            t: 4,
            from_regs: false,
            cda: false,
            filter,
        };
        let (creature, any) = (u64::from(CREATURE), scope(0, Rel::Any));
        Some(match (routine, i) {
            (10, 0) => mk(layer::L4, Op::AddTypes, creature, any),
            (10, 1) => mk(layer::L4, Op::AddSubtypes, u64::from(GOLEM), any),
            (10, 2) => mk(layer::L7B, Op::SetPt, 0, any),
            (14, 0) => {
                mk(layer::L4, Op::AddTypes, creature, scope(ARTIFACT, Rel::You))
            }
            (11, 0) => {
                let mine = scope(CREATURE, Rel::You);
                mk(layer::L4, Op::AddTypes, u64::from(ENCHANTMENT), mine)
            }
            (12, 0) => mk(layer::L4, Op::AddTypes, creature, scope(ARTIFACT, Rel::Any)),
            (13, 0) => Part {
                p: 1,
                t: 1,
                ..mk(layer::L7C, Op::ModPtCount, creature | (1 << 16), Filter::SELF)
            },
            _ => return None,
        })
    }
    fn has_part_filters(&self) -> bool {
        true
    }
    fn part_filter(&self, routine: u16, _part: u8) -> Option<&ProgFilter> {
        (routine == 10).then_some(&self.0)
    }
    fn has_static_conds(&self) -> bool {
        true
    }
    fn has_dynamic_static_conds(&self) -> bool {
        true
    }
    fn static_cond(&self, card: u16, _face: u8, _i: u8) -> u8 {
        match card {
            WAKER => static_cond::DURING_YOUR_TURN,
            TIDAL => static_cond::DURING_STEP,
            _ => static_cond::NONE,
        }
    }
    fn static_cond_arg(&self, card: u16, _face: u8, _i: u8) -> (u16, u8) {
        // Step 1 is the upkeep; no `whose` bits, so anyone's.
        (u16::from(card == TIDAL), 0)
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    w: Box<Scratch>,
    p: Prog,
}

impl World {
    /// Four seats, seat 0 active, `cards` as (card, seat) from slot 0 on.
    fn new(cards: &[(u16, u8)]) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            w: Box::new(Scratch::ZERO),
            p: Prog::new(),
        };
        let setup = Event::new(K::GameSetup, 0).with_seat(0);
        assert!(w.em(setup.with_b(20).with_c(4)));
        w.turn(0);
        for (s, &(card, seat)) in cards.iter().enumerate() {
            w.create(s as u32, card, seat);
        }
        w
    }
    fn em(&mut self, ev: Event) -> bool {
        emit::<NoJournal, (), St>(&mut *self.g, &mut *self.d, &mut (), &ev, &[]).is_ok()
    }
    fn turn(&mut self, seat: u8) {
        assert!(self.em(Event::new(K::TurnBegin, 0).with_seat(seat)));
    }
    fn step(&mut self, step: u32) {
        assert!(self.em(Event::new(K::StepBegin, 0).with_c(step).with_seat(0)));
    }
    fn create(&mut self, slot: u32, card: u16, seat: u8) {
        let to = pack_dest(zone::battlefield(N), Pos::Bottom);
        let b = u32::from(card) | (u32::from(seat) << 24);
        assert!(self.em(Event::zone_move(0, slot, to, Cause::Create).with_b(b)));
    }
    fn obj(&self, slot: u16) -> u32 {
        self.g.obj(slot).expect("live").to_u32()
    }
    fn leave(&mut self, slot: u16) {
        let to = pack_dest(zone::graveyard(0), Pos::Top);
        let ev = Event::zone_move(0, self.obj(slot), to, Cause::Destroy);
        assert!(self.em(ev));
    }
    fn give(&mut self, slot: u16, seat: u8) {
        let ev = Event::new(K::ControlChange, 0).with_a(self.obj(slot));
        assert!(self.em(ev.with_seat(seat)));
    }
    /// Pulls `chars` and returns the slots its refresh tested; the result
    /// equals a rebuild.
    fn pull(&mut self) -> u32 {
        let got = chars::pull(&*self.g, &mut *self.d, &self.p, &mut *self.w).expect("chars");
        let mut full = Box::new(Dv::ZERO);
        let mut work = Box::new(Scratch::ZERO);
        derive::pull(&*self.g, &mut *full, &self.p, &mut *work, ViewId::Chars).expect("full");
        assert_eq!(self.d.ce_entries, full.ce_entries, "entries");
        assert_eq!(self.d.ce_orders, full.ce_orders, "header");
        let (a, b) = (self.d.view(), full.view());
        let plain = |v, s| {
            let e: ChEntry = chars::get(v, s).expect("slot");
            ChEntry {
                r#gen: 0,
                changed: 0,
                ..e
            }
        };
        for s in 0..S {
            assert!(plain(&a, s) == plain(&b, s), "slot {s} differs from a rebuild");
        }
        match got {
            Pull::Refreshed { entries, .. } => entries,
            _ => 0,
        }
    }
    fn types(&self, slot: usize) -> u16 {
        chars::types(&chars::get(&self.d.view(), slot).expect("slot"))
    }
    /// Whether `ce`'s header says layer 4 holds a dependency pair.
    fn pair(&self) -> bool {
        let b = &self.d.ce_orders[8..12];
        u32::from_le_bytes([b[0], b[1], b[2], b[3]]) & SP_TYPES_REACHED != 0
    }
}

/// Relics a seat has in [`two_wakers`]: slots 2 to 11, then 12 to 21.
const RELICS: u16 = 10;

fn two_wakers() -> World {
    let mut cards = vec![(WAKER, 0), (WAKER, 1)];
    cards.extend((0..2 * RELICS).map(|k| (RELIC, (k / RELICS) as u8)));
    World::new(&cards)
}

/// What one changed relic costs: its slot, and no rebuild of `ce`'s list.
const ONE: u32 = 1;

/// A relic that enters or leaves is walked alone while the turn stands; the
/// members are walked when another player becomes active, and change.
#[test]
fn a_changed_permanent_is_walked_alone_until_the_turn_moves() {
    let mut w = two_wakers();
    w.pull();
    assert!(!w.pair(), "each reaches its own player's relics");
    assert_eq!((w.types(2), w.types(12)), (ARTIFACT | CREATURE, ARTIFACT));
    for _ in 0..3 {
        w.create(40, RELIC, 0);
        let n = w.pull();
        assert!(n <= ONE, "a relic enters: {n} tested");
        assert_eq!(w.types(40), ARTIFACT | CREATURE);
        w.leave(40);
        let n = w.pull();
        assert!(n <= ONE, "a relic leaves: {n} tested");
        let o = w.obj(40);
        assert!(w.em(Event::zone_move(0, o, pack_dest(zone::NONE, Pos::Top), Cause::Cease)));
        w.pull();
    }
    w.turn(1);
    let n = w.pull();
    assert!(n >= 2 * u32::from(RELICS), "the turn moves: {n} tested");
    assert_eq!((w.types(2), w.types(12)), (ARTIFACT, ARTIFACT | CREATURE));
    w.turn(2);
    w.pull();
    assert_eq!((w.types(2), w.types(12)), (ARTIFACT, ARTIFACT));
}

/// CR 613.8a: seat 1's newer "all artifacts are creatures" changes what seat
/// 0's older "creatures you control are enchantments" applies to, so the older
/// one waits. Different controllers alone prove nothing.
#[test]
fn a_dependency_across_players_still_holds() {
    let mut w = World::new(&[(RELIC, 0), (RELIC, 1), (HERALD, 0), (STIRRER, 1)]);
    w.pull();
    assert!(w.pair(), "the stirrer reaches the herald's relic");
    assert_eq!(w.types(0), ARTIFACT | CREATURE | ENCHANTMENT, "613.8a");
    assert_eq!(w.types(1), ARTIFACT | CREATURE, "not the herald's");
    w.leave(3);
    w.pull();
    assert!(!w.pair());
    assert_eq!(w.types(0), ARTIFACT);
}

/// CR 613.8a: the same two statics under one player are a pair, and so they
/// are for two players while something changes control.
#[test]
fn one_player_or_a_control_change_keeps_the_pair() {
    let mut w = World::new(&[(RELIC, 0), (HERALD, 0), (WAKER, 0)]);
    w.pull();
    assert!(w.pair(), "one player");
    assert_eq!(w.types(0), ARTIFACT | CREATURE | ENCHANTMENT, "613.8a");
    let mut w = World::new(&[(RELIC, 0), (HERALD, 0), (WAKER, 1), (RELIC, 1)]);
    w.pull();
    assert!(!w.pair(), "two players");
    // A controller away from its base: whose permanents a static reaches is
    // layer 2's to say, so nothing is proved.
    w.give(3, 0);
    w.pull();
    assert!(w.pair(), "control changes");
}

/// A counted size beside a turn static still counts the creatures it makes.
#[test]
fn a_counted_size_follows_the_turn_static() {
    let mut w = two_wakers();
    w.create(30, CENSUS, 0);
    let size = |w: &World| chars::power(&w.d.view(), 30).expect("slot");
    w.pull();
    assert_eq!(size(&w), 1 + 10);
    w.create(31, RELIC, 0);
    w.pull();
    assert_eq!(size(&w), 1 + 11);
    w.turn(1);
    w.pull();
    assert_eq!(size(&w), 1);
}

/// CR 500.1, 611.3a: a step that begins with no other write still moves a
/// static of that step, after the pull has kept its answer.
#[test]
fn a_step_alone_wakes_a_step_static() {
    let mut w = World::new(&[(RELIC, 0), (TIDAL, 0)]);
    w.pull();
    w.pull();
    assert_eq!(w.types(0), ARTIFACT);
    w.step(1);
    w.pull();
    assert_eq!(w.types(0), ARTIFACT | CREATURE, "its step began");
    w.pull();
    w.step(2);
    w.pull();
    assert_eq!(w.types(0), ARTIFACT, "its step is over");
}

/// Random events over all the statics: every pull equals a rebuild.
#[test]
fn random_events_equal_a_rebuild() {
    let (mut events, mut paired, mut plain) = (0u32, 0u32, 0u32);
    for seed in 1..=8u64 {
        let mut rng = Xoshiro256::from_seed(seed);
        let deal = [
            WAKER, WAKER, RELIC, RELIC, RELIC, RELIC, HERALD, STIRRER, CENSUS, WAKER, RELIC, RELIC,
        ];
        let cards: Vec<_> = deal.iter().map(|&c| (c, rng.below(4) as u8)).collect();
        let mut w = World::new(&cards);
        for _ in 0..400 {
            for _ in 0..=rng.below(2) {
                let s = rng.below(deal.len() as u32) as u16;
                let Some(o) = w.g.obj(s).map(|o| o.to_u32()) else {
                    continue;
                };
                let live = w.g.slots[usize::from(s)].zone == zone::battlefield(N);
                let seat = rng.below(4) as u8;
                let ev = match rng.below(8) {
                    0 | 1 => Event::new(K::TurnBegin, 0).with_seat(seat),
                    2 if live => Event::new(K::ControlChange, 0).with_a(o).with_seat(seat),
                    3 if live => Event::new(K::Tap, 0).with_a(o),
                    4 if live => Event::new(K::PhaseOut, 0).with_a(o),
                    5 if live => Event::new(K::PhaseIn, 0).with_a(o),
                    _ => {
                        let to = if live { zone::graveyard(0) } else { zone::battlefield(N) };
                        Event::zone_move(0, o, pack_dest(to, Pos::Top), Cause::Effect)
                    }
                };
                events += u32::from(w.em(ev));
            }
            w.pull();
            let n = if w.pair() { &mut paired } else { &mut plain };
            *n += 1;
        }
    }
    assert!(events > 2_000, "events applied: {events}");
    assert!(paired > 100 && plain > 100, "pairs {paired}, none {plain}");
}
