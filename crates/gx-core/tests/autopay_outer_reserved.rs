//! Autopay and mana potential must respect an enclosing activation's
//! `outer_reserved` source (`costs::outer`: `{T}` for every cost, self-removal for
//! every cost but a tap, CR 118.3, 601.2g, 601.2h, 602.2b) so a mana ability never
//! loops against rollback. Invented cards only; zero allocations.

gx_alloc::install!();

use gx_compile::layout::types as ty;
use gx_core::control::activate::operand;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, class, code};
use gx_prog::filter::{self as pf, Filter, Subtypes};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell_legs;
use gx_prog::spell::{Ability, Leg, Pips, Spell, Target, Timing, leg, mana_bit};
use gx_state::event::{Event, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Program, features::Features};

const RED: usize = 3;
const GREEN: usize = 4;

const SUB_ALPHA: u16 = 51;
const SUB_BETA: u16 = 52;

const FILLER: u16 = 1;
// Invented creatures and land:
const SAC_PINGER: u16 = 2; // Creature: "{R}, Sacrifice this creature: Deal 2 damage to target player"
const TAP_PINGER: u16 = 3; // Creature: "{R}, {T}: Deal 2 damage to target player"
const TAP_DORK: u16 = 4; // Creature: "{T}, Tap an untapped creature you control: Add {R}"
const RED_LAND: u16 = 5; // Land: "{T}: Add {R}"
const HELPER: u16 = 6; // Vanilla creature
const SAC_ALPHA: u16 = 7; // SUB_ALPHA creature: "{R}, Sacrifice this creature: Deal 2 damage to target player"
const TAP_ALPHA: u16 = 8; // SUB_ALPHA creature: "{R}, {T}: Deal 2 damage to target player"
const ALPHA_TAPPER: u16 = 9; // Creature: "{T}, Tap an untapped SUB_ALPHA creature you control: Add {R}"
const BETA_TAPPER: u16 = 10; // Creature: "{T}, Tap an untapped SUB_BETA creature you control: Add {R}"
const BETA_HELPER: u16 = 11; // Vanilla SUB_BETA creature
const GREEN_SAC_PINGER: u16 = 12; // Creature: "{T}: Add {G}" & "{R}, Sacrifice this creature: Deal 2 damage to target player"
const GUARD: u16 = 13; // Creature: "{R}, {T}, Tap an untapped SUB_ALPHA creature you control: Deal 2 damage to target player"
const RED_ALPHA: u16 = 14; // SUB_ALPHA creature: "{T}: Add {R}"
const RED_DORK: u16 = 15; // Creature: "{T}: Add {R}"

// "{R}, <the named cost of this creature>: Deal 2 damage to target player", each SUB_ALPHA:
const BOTH_ALPHA: u16 = 16; // {T} and sacrifice
const EXILE_ALPHA: u16 = 17; // exile
const RETURN_ALPHA: u16 = 18; // return to hand
// Creature: "{T}, <the named cost of a SUB_ALPHA creature you control>: Add {R}"
const ALPHA_SACKER: u16 = 19; // sacrifice
const ALPHA_EXILER: u16 = 20; // exile
const ALPHA_RETURNER: u16 = 21; // return to hand

const fn w(t: u8) -> u32 {
    mana::word(mana::key(0, t, mana::GENERIC), 1)
}
const ADD_R: [u32; 1] = [w(RED as u8)];
const ADD_G: [u32; 1] = [w(GREEN as u8)];
const PLAYER: [Target; 1] = [Target::plain(0, 0, true)];

const fn red_cost(n: u8) -> Pips {
    let mut p = [0u8; 8];
    p[RED] = n;
    p
}

const fn leg_of(kind: u8, sub: u16, bits: u16) -> Leg {
    let mut f = Filter::ANY;
    if bits != 0 {
        let (m, c) = ((bits as u128) << pf::sig::TYPES, &mut f.clauses[0]);
        (c.mask, c.want, c.patch, f.n) = (m, m, pf::patch::NONE, 1);
    }
    if sub != 0 {
        let a = &mut f.atoms[0];
        (a.kind, a.cmp, a.value, a.clauses, f.atoms_n) =
            (pf::atom::SUBTYPE, pf::cmp::EQ, sub as i16, 0xff, 1);
        f = f.with_needs();
    }
    Leg {
        kind,
        n: 1,
        filter: f,
    }
}

const LEGS: [Leg; 9] = [
    leg_of(leg::SACRIFICE_SELF, 0, 0),
    leg_of(leg::TAP_UNTAPPED, 0, ty::CREATURE),
    leg_of(leg::TAP_UNTAPPED, SUB_ALPHA, ty::CREATURE),
    leg_of(leg::TAP_UNTAPPED, SUB_BETA, ty::CREATURE),
    leg_of(spell_legs::MOVE_SELF_EXILE, 0, 0),
    leg_of(spell_legs::MOVE_SELF, 0, 0),
    leg_of(leg::SACRIFICE, SUB_ALPHA, ty::CREATURE),
    leg_of(leg::MOVE_EXILE, SUB_ALPHA, ty::CREATURE),
    leg_of(leg::MOVE, SUB_ALPHA, ty::CREATURE),
];

struct Book {
    add: [Op; 2],
    ping: [Op; 2],
}

impl Book {
    fn new() -> Self {
        let mut add = [Op::ZERO; 2];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        let mut ping = [Op::ZERO; 2];
        assemble("DEAL_DAMAGE ctx.self, r0, #2\nRET", &mut ping).unwrap();
        Self { add, ping }
    }

    fn mana(&self, r: u16, consts: &'static [u32], costs: &'static [Leg]) -> Option<Ability<'_>> {
        let mut a = Ability::default();
        (a.tap, a.mana, a.costs) = (true, mana_bit(false, true, false, false), costs);
        (a.effect.ops, a.effect.consts, a.effect.routine) = (&self.add, consts, r);
        Some(a)
    }

    fn ping_act(&self, r: u16, tap: bool, costs: &'static [Leg]) -> Option<Ability<'_>> {
        Some(Ability {
            cost: red_cost(1),
            tap,
            costs,
            effect: Spell {
                ops: &self.ping,
                targets: &PLAYER,
                routine: r,
                timing: Timing::Instant,
                regs: 1,
                ..Spell::EMPTY
            },
            ..Ability::default()
        })
    }

    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let r = 100 + 8 * card + u16::from(i);
        match (card, i) {
            (SAC_PINGER | SAC_ALPHA, 0) => self.ping_act(r, false, &LEGS[0..1]),
            (TAP_PINGER | TAP_ALPHA, 0) => self.ping_act(r, true, &[]),
            (TAP_DORK, 0) => self.mana(r, &ADD_R, &LEGS[1..2]),
            (GUARD, 0) => self.ping_act(r, true, &LEGS[2..3]),
            (RED_LAND | RED_ALPHA | RED_DORK, 0) => self.mana(r, &ADD_R, &[]),
            (ALPHA_TAPPER, 0) => self.mana(r, &ADD_R, &LEGS[2..3]),
            (BETA_TAPPER, 0) => self.mana(r, &ADD_R, &LEGS[3..4]),
            (GREEN_SAC_PINGER, 0) => self.mana(r, &ADD_G, &[]),
            (BOTH_ALPHA, 0) => self.ping_act(r, true, &LEGS[0..1]),
            (EXILE_ALPHA, 0) => self.ping_act(r, false, &LEGS[4..5]),
            (RETURN_ALPHA, 0) => self.ping_act(r, false, &LEGS[5..6]),
            (ALPHA_SACKER, 0) => self.mana(r, &ADD_R, &LEGS[6..7]),
            (ALPHA_EXILER, 0) => self.mana(r, &ADD_R, &LEGS[7..8]),
            (ALPHA_RETURNER, 0) => self.mana(r, &ADD_R, &LEGS[8..9]),
            (GREEN_SAC_PINGER, 1) => self.ping_act(r, false, &LEGS[0..1]),
            _ => None,
        }
    }
}

impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let mut f = Face::default();
        f.types = match c {
            RED_LAND => ty::LAND,
            SAC_PINGER | TAP_PINGER | TAP_DORK | HELPER | SAC_ALPHA | TAP_ALPHA | ALPHA_TAPPER
            | BETA_TAPPER | BETA_HELPER | GREEN_SAC_PINGER | GUARD | RED_ALPHA | RED_DORK => ty::CREATURE,
            BOTH_ALPHA..=ALPHA_RETURNER => ty::CREATURE,
            _ => return f,
        };
        (f.power, f.toughness, f.name) = (1, 1, u32::from(c));
        f
    }

    fn subtypes(&self, c: u16, _: u8) -> Subtypes {
        match c {
            SAC_ALPHA | TAP_ALPHA | RED_ALPHA | BOTH_ALPHA | EXILE_ALPHA | RETURN_ALPHA => [SUB_ALPHA, 0, 0, 0],
            BETA_HELPER => [SUB_BETA, 0, 0, 0],
            _ => [0; 4],
        }
    }

    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.ability_of(card, i)
    }

    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        let k = r.checked_sub(100)?;
        self.ability_of(k / 8, (k % 8) as u8)
    }

    fn features(&self) -> Features {
        Features {
            flex_mana: true,
            ..Features::NONE
        }
    }
}

type St = n4::Store;
type Dv = n4::Derived;

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    fn new(cards: &[u16]) -> (Self, Decision, u16) {
        Self::with(cards, true)
    }

    fn with(cards: &[u16], autopay: bool) -> (Self, Decision, u16) {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
        };
        let decks = [&[FILLER; 20][..]; 4];
        w.g.set_rng(&Xoshiro256::from_seed(17));
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &w.book, &mut *w.x);
        {
            let mut cx =
                Ctx::<Undo, (), St, StoreRng>::new(&mut *w.g, &mut *w.d, &mut log, &mut env);
            let setup = Setup {
                decks: &decks,
                life: 20,
                format: 0,
            };
            game::start_with(&mut cx, &setup, Options { autopay }).unwrap();
            let bf = pack_dest(zone::battlefield(4), Pos::Bottom);
            for s in 0..4u32 {
                for (k, &card) in cards.iter().enumerate() {
                    let b = cx.batch().unwrap();
                    let id = 300 + 32 * s + k as u32;
                    let ev = Event::zone_move(b, id, bf, Cause::Create).with_b(u32::from(card));
                    let sl = &mut cx.g.slots[cx.emit_with(&ev, &[]).unwrap().slot as usize];
                    sl.set_owner(s as u8);
                    sl.set_controller(s as u8);
                    sl.status &= !status::SICK;
                }
            }
        }
        let mut o = step::<Undo, (), St, StoreRng>(&mut w.g, &mut w.d, &mut (), &mut env).unwrap();
        let dec = loop {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}");
            };
            if d.kind == DecisionKind::Priority {
                break d;
            }
            o = apply::<Undo, (), St, StoreRng>(&mut w.g, &mut w.d, &mut (), &mut env, d.tag, 0)
                .unwrap();
        };
        let base = 300 + 32 * u16::from(dec.seat);
        (w, dec, base)
    }

    fn legal_codes(&mut self, dec: Decision) -> ([u32; 16], usize) {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx =
            Ctx::<Undo, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        let f = cx.frame(dec.frame).unwrap();
        let n = legal::fill(&mut cx, f, dec.kind) as usize;
        let mut out = [0u32; 16];
        for (i, dst) in out.iter_mut().enumerate().take(n) {
            *dst = legal::nth(&mut cx, f, dec.kind, i as u32).unwrap();
        }
        (out, n)
    }

    fn find_action(&mut self, dec: Decision, want: u32) -> Option<u16> {
        let (codes, n) = self.legal_codes(dec);
        codes
            .iter()
            .take(n)
            .position(|&c| c == want)
            .map(|i| i as u16)
    }

    fn apply_idx(&mut self, dec: Decision, idx: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<Undo, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, dec.tag, idx)
            .unwrap()
    }

    fn activate_ping(&mut self, dec: Decision, slot: u16, ab: u8) -> Decision {
        let idx = self
            .find_action(dec, code(class::ACTIVATE, operand(slot, ab)))
            .expect("expected activation to be offered");
        // Choose target player (index 0).
        let Outcome::Decision(tgt) = self.apply_idx(dec, idx) else {
            panic!("expected target player choice");
        };
        assert_eq!(tgt.kind, DecisionKind::Choose);
        let Outcome::Decision(after) = self.apply_idx(tgt, 0) else {
            panic!("expected decision after targeting");
        };
        after
    }
}

#[test]
fn sac_self_with_only_tap_dork_is_paid_by_tapping_what_is_sacrificed() {
    let (mut w, dec, base) = World::new(&[SAC_PINGER, TAP_DORK]);
    taps_what_is_given_up(&mut w, dec, (base, 0));
}

/// CR 601.2g, 601.2h, 602.2b: the mana comes before the cost is paid, and a tapped creature can
/// still be given up. Ability `i` of the creature in `slot` ({R} and itself) is paid by the
/// next one's `{T}` and the tap of that creature, which then leaves the battlefield.
fn taps_what_is_given_up(w: &mut World, dec: Decision, (slot, i): (u16, u8)) {
    let armed = gx_alloc::check::arm();
    let pick = w.activate_ping(dec, slot, i);
    assert_eq!(pick.kind, DecisionKind::Choose);
    let (codes, n) = w.legal_codes(pick);
    assert_eq!((n, codes[0]), (1, code(class::CHOOSE, u32::from(slot) + 16)));
    let Outcome::Decision(done) = w.apply_idx(pick, 0) else {
        panic!("expected Priority after the tap");
    };
    assert_eq!(armed.disarm(), 0);
    assert_eq!(done.kind, DecisionKind::Priority);
    let of = |s: u16| &w.g.slots[usize::from(s)];
    assert_ne!(of(slot).zone, zone::battlefield(4));
    assert_ne!(of(slot + 1).status & status::TAPPED, 0);
}

/// CR 118.3, 601.2g, 601.2h, 602.2b, every pair: what a mana ability gives up for its cost
/// against what the ability it pays for still needs of the same creature. Only a tap leaves
/// the creature there to be sacrificed, exiled or returned, and only if it needs no `{T}`.
const PAIRS: [(u16, [bool; 4]); 5] = [
    // tapped, sacrificed, exiled, returned by the mana ability
    (TAP_ALPHA, [false; 4]),
    (BOTH_ALPHA, [false; 4]),
    (SAC_ALPHA, [true, false, false, false]),
    (EXILE_ALPHA, [true, false, false, false]),
    (RETURN_ALPHA, [true, false, false, false]),
];
const GIVES_UP: [u16; 4] = [ALPHA_TAPPER, ALPHA_SACKER, ALPHA_EXILER, ALPHA_RETURNER];

#[test]
fn an_ability_is_offered_when_its_mana_leaves_its_source_for_its_own_cost() {
    for (outer, wants) in PAIRS {
        for (inner, want) in GIVES_UP.into_iter().zip(wants) {
            let (mut w, dec, base) = World::new(&[outer, inner]);
            let at = w.find_action(dec, code(class::ACTIVATE, operand(base, 0)));
            assert_eq!(at.is_some(), want, "{outer} paid by {inner}");
            if want {
                taps_what_is_given_up(&mut w, dec, (base, 0));
            }
        }
    }
}

/// The same pairs in the window of an ability another creature can pay for: a mana ability
/// with only the source to give up is listed when the source stays for its own cost.
#[test]
fn a_window_lists_the_mana_abilities_that_leave_the_source_for_its_own_cost() {
    for (outer, wants) in PAIRS {
        for (inner, want) in GIVES_UP.into_iter().zip(wants) {
            let (mut w, dec, base) = World::with(&[outer, inner, RED_DORK], false);
            let window = w.activate_ping(dec, base, 0);
            let mana = |s: u16| code(class::MANA, operand(s, 0));
            let listed = w.find_action(window, mana(base + 1)).is_some();
            assert_eq!(listed, want, "{outer} paid by {inner}");
            assert!(w.find_action(window, mana(base + 2)).is_some());
        }
    }
}

#[test]
fn tap_self_with_only_tap_dork_is_unpayable() {
    let (mut w, dec, base) = World::new(&[TAP_PINGER, TAP_DORK]);
    let armed = gx_alloc::check::arm();
    assert_eq!(
        w.find_action(dec, code(class::ACTIVATE, operand(base, 0))),
        None,
        "{{T}} ability must not count tap-other dork tapping the reserved source"
    );
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn sac_self_and_tap_self_with_red_land_autopay_cleanly() {
    let (mut w1, dec1, base1) = World::new(&[SAC_PINGER, TAP_DORK, RED_LAND]);
    let armed = gx_alloc::check::arm();
    let next1 = w1.activate_ping(dec1, base1, 0);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(next1.kind, DecisionKind::Priority);
    assert_eq!(
        w1.g.slots[usize::from(base1)].zone,
        zone::graveyard(usize::from(dec1.seat))
    );
    assert_eq!(
        w1.g.slots[usize::from(base1 + 1)].status & status::TAPPED,
        0
    );
    assert_ne!(
        w1.g.slots[usize::from(base1 + 2)].status & status::TAPPED,
        0
    );

    let (mut w2, dec2, base2) = World::new(&[TAP_PINGER, TAP_DORK, RED_LAND]);
    let armed = gx_alloc::check::arm();
    let next2 = w2.activate_ping(dec2, base2, 0);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(next2.kind, DecisionKind::Priority);
    assert_ne!(w2.g.slots[usize::from(base2)].status & status::TAPPED, 0);
    assert_eq!(
        w2.g.slots[usize::from(base2 + 1)].status & status::TAPPED,
        0
    );
    assert_ne!(
        w2.g.slots[usize::from(base2 + 2)].status & status::TAPPED,
        0
    );
}

#[test]
fn sac_self_is_paid_by_the_first_tap_dork_with_what_is_sacrificed() {
    // ALPHA_TAPPER's only SUB_ALPHA creature is SAC_ALPHA, which can be tapped before it is
    // sacrificed (CR 601.2g, 601.2h): BETA_TAPPER and its helper stay untapped.
    let (mut w, dec, base) = World::new(&[SAC_ALPHA, ALPHA_TAPPER, BETA_TAPPER, BETA_HELPER]);
    taps_what_is_given_up(&mut w, dec, (base, 0));
    for s in [base + 2, base + 3] {
        assert_eq!(w.g.slots[usize::from(s)].status & status::TAPPED, 0);
    }
}

#[test]
fn tap_self_skips_starved_tap_dork_and_picks_viable_tap_dork() {
    let (mut w, dec, base) = World::new(&[TAP_ALPHA, ALPHA_TAPPER, BETA_TAPPER, BETA_HELPER]);
    let armed = gx_alloc::check::arm();
    let pick = w.activate_ping(dec, base, 0);
    assert_eq!(pick.kind, DecisionKind::Choose);
    let (codes, n) = w.legal_codes(pick);
    assert_eq!(n, 1);
    assert_eq!(codes[0], code(class::CHOOSE, u32::from(base + 3) + 16));
    let Outcome::Decision(done) = w.apply_idx(pick, 0) else {
        panic!("expected Priority after tapping helper");
    };
    assert_eq!(armed.disarm(), 0);
    assert_eq!(done.kind, DecisionKind::Priority);
    assert_ne!(w.g.slots[usize::from(base)].status & status::TAPPED, 0);
    assert_eq!(w.g.slots[usize::from(base + 1)].status & status::TAPPED, 0);
    assert_ne!(w.g.slots[usize::from(base + 2)].status & status::TAPPED, 0);
    assert_ne!(w.g.slots[usize::from(base + 3)].status & status::TAPPED, 0);
}

#[test]
fn sac_self_with_extra_helper_taps_helper_and_finishes() {
    let (mut w, dec, base) = World::new(&[SAC_PINGER, TAP_DORK, HELPER]);
    let armed = gx_alloc::check::arm();
    let pick = w.activate_ping(dec, base, 0);
    assert_eq!(pick.kind, DecisionKind::Choose);
    let (codes, n) = w.legal_codes(pick);
    assert_eq!(n, 2, "the creature to sacrifice can be tapped first");
    assert_eq!(codes[0], code(class::CHOOSE, u32::from(base) + 16));
    assert_eq!(codes[1], code(class::CHOOSE, u32::from(base + 2) + 16));
    let Outcome::Decision(done) = w.apply_idx(pick, 1) else {
        panic!("expected Priority after tapping helper");
    };
    assert_eq!(armed.disarm(), 0);
    assert_eq!(done.kind, DecisionKind::Priority);
    assert_eq!(
        w.g.slots[usize::from(base)].zone,
        zone::graveyard(usize::from(dec.seat))
    );
    assert_ne!(w.g.slots[usize::from(base + 1)].status & status::TAPPED, 0);
    assert_ne!(w.g.slots[usize::from(base + 2)].status & status::TAPPED, 0);
}

#[test]
fn sac_self_mana_dork_is_tapped_by_the_tap_dork_and_then_sacrificed() {
    let (mut w, dec, base) = World::new(&[GREEN_SAC_PINGER, TAP_DORK]);
    taps_what_is_given_up(&mut w, dec, (base, 1));
}

/// CR 601.2g, 601.2h, 602.2b (#6735): the payer leaves the one permanent the
/// activation's own tap leg can take, whichever of the two sources comes first.
#[test]
fn the_payer_leaves_what_the_tap_leg_needs_in_either_order() {
    for cards in [[GUARD, RED_ALPHA, RED_DORK], [GUARD, RED_DORK, RED_ALPHA]] {
        let (mut w, dec, base) = World::new(&cards);
        let alpha = base + if cards[1] == RED_ALPHA { 1 } else { 2 };
        let armed = gx_alloc::check::arm();
        let pick = w.activate_ping(dec, base, 0);
        assert_eq!(pick.kind, DecisionKind::Choose, "{cards:?}: undone");
        let (codes, n) = w.legal_codes(pick);
        assert_eq!((n, codes[0]), (1, code(class::CHOOSE, u32::from(alpha) + 16)));
        let Outcome::Decision(done) = w.apply_idx(pick, 0) else {
            panic!("expected Priority after the tap");
        };
        assert_eq!(armed.disarm(), 0);
        assert_eq!(done.kind, DecisionKind::Priority);
        assert_eq!(w.g.zones[usize::from(zone::stack(4))].len, 1);
    }
}
