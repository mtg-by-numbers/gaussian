//! Automatic payment never poses a mana window whose one entry is a free source
//! its own rule 1 takes (`autopay::lone`, rule 6; CR 601.2g, 605.3a; #6508).
//! Board A, the seed 1631 shape: a land of `{T}: add {B}`, a once-each-turn
//! `pay 1 life: add {C}` and a `{B}, {T}, discard a card: add {B}{B}{B}` pay a
//! `{3}{B}` spell. The payer floats the life source (rule 3), and the land then
//! no longer pays alone, so rule 2 takes nothing; the discard is the seat's
//! choice (rule 5). The window would list the land only: the payer taps it, and
//! the window lists the discard source only, which the seat answers. Board B:
//! the land and the discard source pay `{2}{B}`, the first window of the path.
//! Board A paying `{2}{B}`, and the same with a self-sacrificing `{C}` source for
//! the life source: the land and the discard source pay without it, so the payer
//! spends neither life nor the permanent (rule 3, #6520). A life source beside a
//! source that gives up another permanent the payment needs anyway pays no life
//! when that source covers the payment without it (#6533), and sacrifices no
//! source of its own beside it either (#6541).
//! Every run is armed: zero allocations.

gx_alloc::install!();

use gx_core::control::activate::operand;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, class_of, code};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, Spell, Timing, leg, mana_bit};
use gx_state::event::{Event, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const SPELL: u16 = 1;
/// A land: `{T}: add {B}`.
const MIRE: u16 = 2;
/// Pay 1 life: add `{C}`, once each turn.
const PACT: u16 = 3;
/// `{B}, {T}`, discard a card: add `{B}{B}{B}`.
const WITCH: u16 = 4;
/// Sacrifice this: add `{C}`.
const GEM: u16 = 5;
/// Sacrifice another permanent: add `{C}{C}`.
const ALTAR: u16 = 6;
/// An artifact with no ability.
const VASE: u16 = 7;

const fn unit(ty: u8, n: u8) -> u32 {
    mana::word(mana::key(0, ty, mana::GENERIC), n)
}
const KB: [u32; 1] = [unit(2, 1)];
const KC: [u32; 1] = [unit(5, 1)];
const KBBB: [u32; 1] = [unit(2, 3)];
const B_COST: [u8; 8] = [0, 0, 1, 0, 0, 0, 0, 0];
const LIFE_ONCE: [Leg; 2] = [
    Leg {
        kind: leg::LIFE,
        n: 1,
        filter: Filter::ANY,
    },
    Leg {
        kind: leg::ONCE_PER_TURN,
        n: 0x8001,
        filter: Filter::ANY,
    },
];
const SAC_SELF: [Leg; 1] = [Leg {
    kind: leg::SACRIFICE_SELF,
    n: 1,
    filter: Filter::ANY,
}];
const SAC_OTHER: [Leg; 1] = [Leg {
    kind: leg::SACRIFICE_OTHER,
    n: 1,
    filter: Filter::ANY,
}];
const KCC: [u32; 1] = [unit(5, 2)];
const DISCARD: [Leg; 1] = [Leg {
    kind: leg::DISCARD,
    n: 1,
    filter: Filter::ANY,
}];
const DECK: [u16; 20] = [SPELL; 20];

struct Book {
    spell: [Op; 2],
    add: [Op; 3],
    cost: [u8; 8],
}

impl Book {
    fn new(cost: [u8; 8]) -> Self {
        let (mut spell, mut add) = ([Op::ZERO; 2], [Op::ZERO; 3]);
        assemble("RET", &mut spell).unwrap();
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        Self { spell, add, cost }
    }

    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let (tap, cost, consts, costs): (bool, [u8; 8], &[u32], &[Leg]) = match (card, i) {
            (MIRE, 0) => (true, [0; 8], &KB, &[]),
            (PACT, 0) => (false, [0; 8], &KC, &LIFE_ONCE),
            (WITCH, 0) => (true, B_COST, &KBBB, &DISCARD),
            (GEM, 0) => (false, [0; 8], &KC, &SAC_SELF),
            (ALTAR, 0) => (false, [0; 8], &KCC, &SAC_OTHER),
            _ => return None,
        };
        Some(Ability {
            any_player: false,
            cost,
            tap,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops: &self.add,
                consts,
                routine: 100 + 8 * card + u16::from(i),
                ..Spell::EMPTY
            },
            costs,
            identity: 0,
            zone: 0,
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let types = match card {
            MIRE => gx_compile::layout::types::LAND,
            VASE => gx_compile::layout::types::ARTIFACT,
            SPELL => gx_compile::layout::types::CREATURE,
            _ => 0,
        };
        Face { types, ..Face::default() }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card == SPELL).then_some(Spell {
            cost: self.cost,
            timing: Timing::Instant,
            ops: &self.spell,
            regs: 1,
            routine: 7,
            ..Spell::EMPTY
        })
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == 7).then(|| self.spell(SPELL, 0)).flatten()
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.ability_of(card, i)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        [MIRE, PACT, WITCH, GEM, ALTAR]
            .into_iter()
            .filter_map(|c| self.ability_of(c, 0))
            .find(|a| a.effect.routine == r)
    }
    fn features(&self) -> Features {
        Features::NONE
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    /// A started game under automatic payment whose seats each control
    /// `cards`, in order from slot `300 + 4 * seat`.
    fn new(cost: [u8; 8], cards: &[u16]) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(cost),
        };
        w.g.set_rng(&Xoshiro256::from_seed(3));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let setup = Setup { decks: &decks, life: 20, format: 0 };
            game::start_with(cx, &setup, Options { autopay: true }).unwrap();
        });
        for s in 0..4u8 {
            for (k, &card) in cards.iter().enumerate() {
                let o = w.with(|cx| {
                    let b = cx.batch().unwrap();
                    let to = pack_dest(zone::battlefield(4), Pos::Bottom);
                    let ev = Event::zone_move(b, src(s, k as u32), to, Cause::Create)
                        .with_b(u32::from(card));
                    cx.emit_with(&ev, &[]).unwrap()
                });
                w.g.slots[o.slot as usize].set_controller(s);
            }
        }
        w
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }
    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap()
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i).unwrap()
    }
    fn nth(&mut self, d: &Decision, i: u16) -> u32 {
        let posing = d.frame;
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
        })
    }
    /// The first priority decision that lists the cast, and that entry's index.
    fn cast_offered(&mut self) -> Option<(Decision, u16)> {
        let mut o = self.step();
        for _ in 0..400 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority
                && let Some(at) = (0..d.count).find(|&i| class_of(self.nth(&d, i)) == class::CAST)
            {
                return Some((d, at));
            }
            o = self.apply(&d, 0);
        }
        None
    }
    fn tapped(&self, slot: u32) -> bool {
        self.g.slots[slot as usize].status & status::TAPPED != 0
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

fn src(seat: u8, k: u32) -> u32 {
    300 + 4 * u32::from(seat) + k
}

/// Casts the spell under automatic payment on `board`, whose source `land`
/// is the free land and `witch` the discard source: the first decision the
/// cast poses is the window listing the discard source alone, with the land
/// already tapped (never a window of the land alone); the seat answers it,
/// then the discard, and the spell is cast.
fn pays_without_asking_for_the_land(cost: [u8; 8], board: &[u16], land: u32, witch: u32) {
    let mut w = World::new(cost, board);
    let armed = gx_alloc::check::arm();
    let (d, at) = w.cast_offered().expect("the cast is listed");
    let seat = d.seat;
    let win = decision(w.apply(&d, at));
    assert_eq!((win.kind, win.seat), (DecisionKind::Choose, seat));
    let only = code(class::MANA, operand(src(seat, witch) as u16, 0));
    assert_eq!((win.count, w.nth(&win, 0)), (1, only), "the window offers the discard source alone");
    assert!(w.tapped(src(seat, land)), "the payer taps the land itself");
    let discard = decision(w.apply(&win, 0));
    assert_eq!((discard.kind, discard.seat), (DecisionKind::Choose, seat));
    let next = decision(w.apply(&discard, 0));
    assert_eq!(armed.disarm(), 0);
    assert_eq!((next.kind, next.seat), (DecisionKind::Priority, seat));
    assert!(w.tapped(src(seat, witch)));
}

/// Board A (#6508, the seed 1631 shape): the life source floats first, then
/// the payer taps the land rather than offer it alone.
#[test]
fn the_payer_taps_a_lone_free_land_after_floating_a_life_source() {
    let cost = [0, 0, 1, 0, 0, 0, 0, 3];
    pays_without_asking_for_the_land(cost, &[MIRE, PACT, WITCH], 0, 2);
}

/// Board B: no life source; the first window would offer the land alone.
#[test]
fn the_payer_taps_a_lone_free_land_before_a_discard_source() {
    let cost = [0, 0, 1, 0, 0, 0, 0, 2];
    pays_without_asking_for_the_land(cost, &[MIRE, WITCH], 0, 1);
}

/// Casts the spell under automatic payment, the seat answering each window
/// with the land (source 0), else the discard source (source 2), else its first
/// entry (the card to discard). Returns the seat and how many windows listed
/// the land, once the spell is cast and the discard source paid.
fn pays_by_choice(w: &mut World) -> (u8, usize) {
    let armed = gx_alloc::check::arm();
    let (d, at) = w.cast_offered().expect("the cast is listed");
    let seat = d.seat;
    let mut o = w.apply(&d, at);
    let [land, witch] = [0, 2].map(|k| code(class::MANA, operand(src(seat, k) as u16, 0)));
    let mut lands = 0;
    for _ in 0..8 {
        let d = decision(o);
        if d.kind == DecisionKind::Priority {
            break;
        }
        assert_eq!((d.kind, d.seat), (DecisionKind::Choose, seat));
        let mut find = |want: u32| (0..d.count).find(|&i| w.nth(&d, i) == want);
        let pick = find(land);
        lands += usize::from(pick.is_some());
        let pick = pick.or_else(|| find(witch)).unwrap_or(0);
        o = w.apply(&d, pick);
    }
    let d = decision(o);
    assert_eq!(armed.disarm(), 0);
    assert_eq!((d.kind, d.seat), (DecisionKind::Priority, seat), "the spell is cast");
    assert!(w.tapped(src(seat, 2)), "the discard source paid");
    (seat, lands)
}

/// Board A paying `{2}{B}` (#6520): the land and the discard source pay it
/// without the life source, so the payer pays no life itself (CR 605.3a,
/// 601.2g: a mana ability is activated only when its player chooses, and the
/// payer takes a costly one only when the payment cannot be made without it).
/// The seat is asked, picks the land and the discard source, never the life
/// source, and the spell is cast at 20 life.
#[test]
fn the_payer_spends_no_life_the_rest_pays_without() {
    let mut w = World::new([0, 0, 1, 0, 0, 0, 0, 2], &[MIRE, PACT, WITCH]);
    let (seat, lands) = pays_by_choice(&mut w);
    assert!(lands >= 1, "the seat is asked for the land");
    assert_eq!(w.g.seats[usize::from(seat)].life, 20, "no life was paid");
}

/// The same board with a `sacrifice this: add {C}` source for the life source:
/// the land and the discard source pay `{2}{B}` without it, so the payer keeps
/// it (#6520, the self-sacrificing half of the same rule).
#[test]
fn the_payer_sacrifices_nothing_the_rest_pays_without() {
    let mut w = World::new([0, 0, 1, 0, 0, 0, 0, 2], &[MIRE, GEM, WITCH]);
    let (seat, lands) = pays_by_choice(&mut w);
    assert!(lands >= 1, "the seat is asked for the land");
    let gem = w.g.slots[src(seat, 1) as usize].zone;
    assert_eq!(gem, zone::battlefield(4), "the sacrificing source is kept");
}

/// The land, the life source and a source that gives up another permanent the
/// payer picks itself (rule 5) paying `{2}`: the rest the payer weighs leaves
/// that source out, since its cost is a loss the payer would choose, so the land
/// alone does not pay and the payer pays the life, as it did before #6520,
/// rather than sacrifice the artifact (rule 3 takes life before a permanent).
#[test]
fn the_payer_pays_life_rather_than_sacrifice_another_permanent() {
    let mut w = World::new([0, 0, 0, 0, 0, 0, 0, 2], &[MIRE, PACT, ALTAR, VASE]);
    let armed = gx_alloc::check::arm();
    let (d, at) = w.cast_offered().expect("the cast is listed");
    let seat = d.seat;
    let next = decision(w.apply(&d, at));
    assert_eq!(armed.disarm(), 0);
    assert_eq!((next.kind, next.seat), (DecisionKind::Priority, seat), "paid with no window");
    assert_eq!(w.g.seats[usize::from(seat)].life, 19, "the life source paid");
    assert!(w.tapped(src(seat, 0)), "the land paid");
    let kept = w.g.slots[src(seat, 3) as usize].zone;
    assert_eq!(kept, zone::battlefield(4), "no permanent was sacrificed");
}

/// The land, the life source, the source that gives up another permanent and
/// the artifact paying `{3}` (#6533): the land and the life source pay only
/// two, so a permanent goes in every payment; with the artifact given up, the
/// land and that source pay the three without the life. The payer pays no
/// life (CR 605.3a, 601.2g): it gives up the artifact, taps the land, and the
/// life source stays on the battlefield.
#[test]
fn the_payer_pays_no_life_beside_a_sacrifice_the_payment_needs() {
    let mut w = World::new([0, 0, 0, 0, 0, 0, 0, 3], &[MIRE, PACT, ALTAR, VASE]);
    let armed = gx_alloc::check::arm();
    let (d, at) = w.cast_offered().expect("the cast is listed");
    let seat = d.seat;
    let next = decision(w.apply(&d, at));
    assert_eq!(armed.disarm(), 0);
    assert_eq!((next.kind, next.seat), (DecisionKind::Priority, seat), "paid with no window");
    assert_eq!(w.g.seats[usize::from(seat)].life, 20, "no life was paid");
    assert!(w.tapped(src(seat, 0)), "the land paid");
    let pact = w.g.slots[src(seat, 1) as usize].zone;
    assert_eq!(pact, zone::battlefield(4), "the life source is kept");
    let vase = w.g.slots[src(seat, 3) as usize].zone;
    assert_ne!(vase, zone::battlefield(4), "the artifact was given up");
}

/// Casts the spell of `cost` under automatic payment on `board` with no window,
/// and returns the seat and which of its `board` sources left the battlefield.
fn pays_alone(cost: [u8; 8], board: &[u16]) -> (World, u8, [bool; 4]) {
    let mut w = World::new(cost, board);
    let armed = gx_alloc::check::arm();
    let (d, at) = w.cast_offered().expect("the cast is listed");
    let seat = d.seat;
    let next = decision(w.apply(&d, at));
    assert_eq!(armed.disarm(), 0);
    assert_eq!((next.kind, next.seat), (DecisionKind::Priority, seat), "paid with no window");
    let gone = [0, 1, 2, 3].map(|k| w.g.slots[src(seat, k) as usize].zone != zone::battlefield(4));
    (w, seat, gone)
}

/// The land, the life source, the self-sacrificing `{C}` source and the source
/// that gives up another permanent paying `{3}` (#6541): the land and the life
/// pay two, so a permanent goes in every payment, and the land tapped first and
/// then given up pays the three with that source, at no life and one permanent.
/// The payer sacrifices neither its `{C}` source nor any life beside it (CR
/// 605.3a, 601.2g): both would be losses the payment does not need.
#[test]
fn the_payer_sacrifices_no_source_beside_a_sacrifice_the_payment_needs() {
    let (w, seat, gone) = pays_alone([0, 0, 0, 0, 0, 0, 0, 3], &[MIRE, PACT, GEM, ALTAR]);
    assert_eq!(w.g.seats[usize::from(seat)].life, 20, "no life was paid");
    assert_eq!(gone, [true, false, false, false], "only the land was given up");
}

/// The land, the self-sacrificing `{C}` source, the source that gives up
/// another permanent and the artifact paying `{3}` (#6541): the land and that
/// source, giving up the artifact, pay the three. The payer loses the artifact
/// alone, taps the land and keeps its `{C}` source (CR 605.3a, 601.2g).
#[test]
fn the_payer_gives_up_one_permanent_where_one_sacrifice_pays() {
    let (w, seat, gone) = pays_alone([0, 0, 0, 0, 0, 0, 0, 3], &[MIRE, GEM, ALTAR, VASE]);
    assert_eq!(gone, [false, false, false, true], "only the artifact was given up");
    assert!(w.tapped(src(seat, 0)), "the land paid");
}
