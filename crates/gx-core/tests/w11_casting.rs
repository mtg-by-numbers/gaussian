//! Casting from a graveyard with flashback at the card's own mana cost, at
//! four seats (docs/hld/05-cast-resolve.md "Algorithms"; CR 601.2a, 117.1a,
//! 307.5, 702.34a, 608.2n, 118.9). Invented cards:
//!
//! - "Stub Echo Bolt": a sorcery costing {R}{1}, flashback {3}{R}.
//! - "Stub Snap Echo": an instant costing {2}, flashback {3}.
//! - "Stub Echo Strike": an instant costing {2} that targets a creature,
//!   flashback at its mana cost.
//! - "Stub Plain Snap": an instant costing {2} with no flashback.
//! - "Stub Bear": a creature. "Stub Stone": `{T}`: add `{R}`.
//! - "Stub Night Patron": instant spells you cast cost {1} less.
//! - "Stub Cheap Snap": an instant costing {3}; this spell costs {2} less.
//!
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_core::control::cast;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{Sink, class, class_of, code};
use gx_prog::casting::{Casting, flag};
use gx_prog::costmod::{CostMod, flag as mflag};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, GENERIC, Pips, Spell, Target, Timing, mana_bit};
use gx_state::event::{EmitStore, Event, EventKind as K, mana, open_mark, rollback};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const FILL: u16 = 1;
const ECHO: u16 = 2;
const SNAP: u16 = 3;
const STRIKE: u16 = 4;
const PLAIN: u16 = 5;
const BEAR: u16 = 6;
const STONE: u16 = 7;
const PATRON: u16 = 8;
const CHEAP: u16 = 9;
const STONE_R: u16 = 40;

use gx_compile::layout::types::CREATURE;
const ADD_RED: u32 = mana::word(mana::key(0, 3, mana::GENERIC), 1);
const K_RED: [u32; 1] = [ADD_RED];

/// The cast-as mode of a flashback cast (`cast::origin::FLASHBACK`).
const FLASHBACK: u8 = 8;

/// `{2}` and `{R}{1}`.
const TWO: Pips = [0, 0, 0, 0, 0, 0, 0, 2];
/// `{3}`.
const THREE: Pips = [0, 0, 0, 0, 0, 0, 0, 3];
const RED_ONE: Pips = [0, 0, 0, 1, 0, 0, 0, 1];

struct Book {
    ret: [Op; 2],
    add: [Op; 3],
    flash_echo: [Casting; 1],
    flash_snap: [Casting; 1],
    flash_strike: [Casting; 1],
    reduce_cheap: [Casting; 1],
    strike: [Target; 1],
    patron: [CostMod; 1],
    mods: bool,
}

impl Book {
    fn new(mods: bool) -> Self {
        let mut ret = [Op::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        let mut add = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        let mut one: Pips = [0; 8];
        one[GENERIC] = 1;
        Self {
            ret,
            add,
            flash_echo: [Casting {
                flags: flag::FLASHBACK,
                pips: [0, 0, 0, 1, 0, 0, 0, 3],
                ..Default::default()
            }],
            flash_snap: [Casting {
                flags: flag::FLASHBACK,
                pips: [0, 0, 0, 0, 0, 0, 0, 3],
                ..Default::default()
            }],
            flash_strike: [Casting {
                flags: flag::FLASHBACK | flag::PRINTED,
                pips: [0; 8],
                ..Default::default()
            }],
            reduce_cheap: [Casting {
                flags: flag::REDUCE,
                pips: [0, 0, 0, 0, 0, 0, 0, 2],
                ..Default::default()
            }],
            strike: [Target::plain(1 << 2, CREATURE, false)],
            patron: [CostMod {
                flags: mflag::YOU,
                pips: one,
                filter: Filter::ANY,
                ..CostMod::NONE
            }],
            mods,
        }
    }
    fn spell_of(&self, card: u16) -> Option<Spell<'_>> {
        let (cost, timing, targets): (Pips, Timing, &[Target]) = match card {
            ECHO => (RED_ONE, Timing::Sorcery, &[]),
            SNAP | PLAIN => (TWO, Timing::Instant, &[]),
            CHEAP => (THREE, Timing::Instant, &[]),
            STRIKE => (TWO, Timing::Instant, &self.strike),
            _ => return None,
        };
        Some(Spell {
            cost,
            timing,
            targets,
            ops: &self.ret,
            regs: 1,
            routine: 100 + card,
            ..Spell::EMPTY
        })
    }
    fn stone(&self) -> Ability<'_> {
        Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops: &self.add,
                consts: &K_RED,
                routine: STONE_R,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let types = match card {
            BEAR => CREATURE,
            STONE => 1,
            _ => 0,
        };
        Face {
            types,
            power: 2,
            toughness: 2,
            name: u32::from(card) + 1,
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        self.spell_of(card)
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.spell_of(r.checked_sub(100)?)
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        (card == STONE && i == 0).then(|| self.stone())
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        (r == STONE_R).then(|| self.stone())
    }
    fn has_casting(&self) -> bool {
        true
    }
    fn casting(&self, card: u16, _: u8) -> &[Casting] {
        match card {
            ECHO => &self.flash_echo,
            SNAP => &self.flash_snap,
            STRIKE => &self.flash_strike,
            CHEAP => &self.reduce_cheap,
            _ => &[],
        }
    }
    fn has_cost_mods(&self) -> bool {
        self.mods
    }
    fn cost_mods(&self, card: u16, _: u8) -> &[CostMod] {
        if card == PATRON { &self.patron } else { &[] }
    }
}

const DECK: [u16; 20] = [FILL; 20];

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    placed: [u32; 4],
}

/// The slot of the `k`th permanent placed for `seat`.
fn at(seat: u8, k: u32) -> u32 {
    300 + 20 * u32::from(seat) + k
}

/// The slot of the `k`th graveyard card placed for `seat`.
fn in_grave(seat: u8, k: u32) -> u32 {
    400 + 10 * u32::from(seat) + k
}

/// The slot of the `k`th hand card placed for `seat`.
fn in_hand(seat: u8, k: u32) -> u32 {
    480 + 10 * u32::from(seat) + k
}

fn flash_code(slot: u32) -> u32 {
    code(class::CAST, cast::operand(slot as u16, 0, FLASHBACK))
}

fn hand_code(slot: u32) -> u32 {
    code(class::CAST, cast::operand(slot as u16, 0, 0))
}

impl World {
    fn new(autopay: bool, mods: bool) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(mods),
            placed: [0; 4],
        };
        w.g.set_rng(&Xoshiro256::from_seed(5));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 40,
                format: 0,
            };
            game::start_with(cx, &setup, Options { autopay }).unwrap();
        });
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
    fn em(&mut self, ev: impl FnOnce(u16) -> Event) -> ObjRef {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            cx.emit_with(&ev(b), &[]).unwrap()
        })
    }
    fn put(&mut self, slot: u32, card: u16, seat: u8, z: u8) -> ObjRef {
        let to = pack_dest(z, Pos::Bottom);
        let o = self.em(|b| {
            Event::zone_move(b, slot, to, Cause::Create)
                .with_b(u32::from(card) | u32::from(seat) << 24)
        });
        self.g.slots[usize::from(o.slot)].set_controller(seat);
        o
    }
    fn board(&mut self, seat: u8, cards: &[u16]) -> Vec<ObjRef> {
        let bf = zone::battlefield(4);
        cards
            .iter()
            .map(|&c| {
                let k = self.placed[usize::from(seat)];
                self.placed[usize::from(seat)] += 1;
                self.put(at(seat, k), c, seat, bf)
            })
            .collect()
    }
    /// `card` in `seat`'s graveyard, the `k`th; its slot.
    fn grave(&mut self, seat: u8, k: u32, card: u16) -> u32 {
        let z = zone::graveyard(usize::from(seat));
        u32::from(self.put(in_grave(seat, k), card, seat, z).slot)
    }
    fn hand(&mut self, seat: u8, k: u32, card: u16) -> u32 {
        let z = zone::hand(usize::from(seat));
        u32::from(self.put(in_hand(seat, k), card, seat, z).slot)
    }
    fn pool(&mut self, seat: u8, n: u8) {
        let key = mana::key(0, 5, mana::GENERIC);
        self.em(|b| {
            Event::new(K::AddMana, b)
                .with_seat(seat)
                .with_c(mana::word(key, n))
        });
    }
    /// `seat`'s cast codes from the priority listing, armed.
    fn casts(&mut self, seat: u8) -> Vec<u32> {
        let mut out = [0u32; 16];
        let armed = gx_alloc::check::arm();
        let n = self.with(|cx| {
            let mut sink = Sink::all(&mut out);
            cast::list(cx, seat, &mut sink);
            sink.count() as usize
        });
        assert_eq!(armed.disarm(), 0);
        out[..n.min(16)].to_vec()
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
    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        let posing = d.frame;
        (0..d.count)
            .map(|i| {
                self.with(|cx| {
                    let f = cx.frame(posing).unwrap();
                    gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
                })
            })
            .collect()
    }
    fn index_of(&mut self, d: &Decision, want: u32) -> Option<u16> {
        let codes = self.codes(d);
        codes.iter().position(|&c| c == want).map(|i| i as u16)
    }
    /// The first priority decision at which a cast is offered.
    fn until_cast(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority
                && self.codes(&d).iter().any(|&c| class_of(c) == class::CAST)
            {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("no cast offered");
    }
    /// Casts `want` at `d`, answering target decisions with their first
    /// candidate; the priority decision of the caster after 601.2i.
    fn cast(&mut self, d: &Decision, want: u32) -> Decision {
        let i = self.index_of(d, want).expect("listed");
        let armed = gx_alloc::check::arm();
        let mut p = decision(self.apply(d, i));
        while p.kind == DecisionKind::Choose {
            p = decision(self.apply(&p, 0));
        }
        assert_eq!(armed.disarm(), 0);
        assert_eq!(p.kind, DecisionKind::Priority, "601.2i");
        p
    }
    /// Every seat passes until the stack is empty again.
    fn resolve(&mut self, mut d: Decision) -> Decision {
        for _ in 0..40 {
            if self.stack_len() == 0 {
                return d;
            }
            let codes = self.codes(&d);
            let pass = codes
                .iter()
                .position(|&c| class_of(c) == class::PASS)
                .expect("pass is offered") as u16;
            d = decision(self.apply(&d, pass));
        }
        panic!("the stack never emptied");
    }
    fn stack_len(&mut self) -> usize {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::stack(4)).len()
    }
    fn zone_of(&self, slot: u32) -> u8 {
        self.g.slots[slot as usize].zone
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

/// CR 702.34a: a card with flashback is offered from its owner's
/// graveyard, as a cast of mode flashback, and no other seat's graveyard, no
/// card without flashback and no card in the hand under that mode.
#[test]
fn a_flashback_card_is_listed_from_its_owners_graveyard_only() {
    let mut w = World::new(false, false);
    let own = w.grave(1, 0, SNAP);
    let other = w.grave(2, 0, SNAP);
    w.grave(1, 1, PLAIN);
    w.pool(1, 3);
    assert_eq!(w.casts(1), [flash_code(own)], "its own, and no plain card");
    assert!(w.casts(2).is_empty(), "seat 2 has no mana");
    w.pool(2, 3);
    assert_eq!(w.casts(2), [flash_code(other)]);
    assert!(w.casts(3).is_empty(), "no graveyard of its own");
    let h = w.hand(1, 0, SNAP);
    assert_eq!(
        w.casts(1),
        [flash_code(own), hand_code(h)],
        "by slot: the graveyard's (400s) before the hand's (480s)"
    );
}

/// CR 601.2g, 118.9: the permission names its own cost, not the printed
/// one: with {2} in the pool the card is cast from the hand for {2} but not
/// from the graveyard for {3}; with {3} both.
#[test]
fn a_flashback_cast_is_payable_at_the_permissions_cost() {
    let mut w = World::new(false, false);
    let snap = w.grave(1, 0, SNAP);
    let hand = w.hand(1, 0, SNAP);
    w.pool(1, 2);
    assert_eq!(w.casts(1), [hand_code(hand)], "{{2}} pays the printed cost");
    w.pool(1, 1);
    assert_eq!(w.casts(1), [flash_code(snap), hand_code(hand)], "{{3}}");
}

/// CR 118.9: a permission at the card's own cost is the printed cost.
#[test]
fn a_permission_at_the_printed_cost_costs_the_printed_cost() {
    let mut w = World::new(false, false);
    let strike = w.grave(1, 0, STRIKE);
    w.board(1, &[BEAR]);
    w.pool(1, 1);
    assert!(w.casts(1).is_empty());
    w.pool(1, 1);
    assert_eq!(w.casts(1), [flash_code(strike)], "{{2}}");
}

/// CR 601.2f, 118.7: a cost reduction applies to the flashback cast as to
/// any spell (the listing with modifiers).
#[test]
fn a_cost_modifier_applies_to_the_flashback_listing() {
    let mut w = World::new(false, true);
    let snap = w.grave(1, 0, SNAP);
    w.pool(1, 2);
    assert!(w.casts(1).is_empty());
    w.board(1, &[PATRON]);
    assert_eq!(w.casts(1), [flash_code(snap)], "{{3}} less {{1}}");
}

/// CR 117.1a, 307.5: a sorcery with flashback is offered at sorcery timing
/// only: not before the first main phase, then from the active seat's
/// graveyard with its lands untapped.
#[test]
fn a_sorcery_flashback_is_offered_at_sorcery_timing() {
    let mut w = World::new(true, false);
    assert!(w.casts(0).is_empty());
    let mut graves = [0u32; 4];
    for s in 0..4u8 {
        w.board(s, &[STONE, STONE, STONE, STONE]);
        graves[usize::from(s)] = w.grave(s, 0, ECHO);
    }
    assert!(w.casts(0).is_empty(), "not in a main phase");
    let d = w.until_cast();
    let seat = usize::from(d.seat);
    let want = flash_code(graves[seat]);
    let codes = w.codes(&d);
    assert!(codes.contains(&want), "its own graveyard's echo");
    for (s, &g) in graves.iter().enumerate() {
        assert_eq!(codes.contains(&flash_code(g)), s == seat, "seat {s}");
    }
}

/// CR 702.34a, 608.2n: the spell cast with flashback is exiled as it leaves
/// the stack after resolving.
#[test]
fn a_flashback_spell_is_exiled_when_it_resolves() {
    let mut w = World::new(true, false);
    let mut graves = [0u32; 4];
    for s in 0..4u8 {
        w.board(s, &[STONE, STONE, STONE]);
        graves[usize::from(s)] = w.grave(s, 0, SNAP);
    }
    let d = w.until_cast();
    let seat = usize::from(d.seat);
    let slot = graves[seat];
    let p = w.cast(&d, flash_code(slot));
    assert_eq!(w.g.history[seat][3], 1, "cast committed");
    assert_eq!(w.g.slots[slot as usize].cast_as, FLASHBACK, "on the stack");
    w.resolve(p);
    assert_eq!(w.zone_of(slot), zone::exile(4), "exiled, not the graveyard");
}

/// CR 118.9, 601.2f: the cast locks and pays the permission's cost, {3}, not
/// the printed {2}. `cast/total.rs` locks `origin::base`.
#[test]
fn the_flashback_cast_pays_the_permissions_cost() {
    let mut w = World::new(true, false);
    let mut graves = [0u32; 4];
    let mut stones = Vec::new();
    for s in 0..4u8 {
        stones.push(w.board(s, &[STONE, STONE, STONE, STONE]));
        graves[usize::from(s)] = w.grave(s, 0, SNAP);
    }
    let d = w.until_cast();
    let seat = usize::from(d.seat);
    w.cast(&d, flash_code(graves[seat]));
    let tapped = stones[seat]
        .iter()
        .filter(|o| w.g.slots[usize::from(o.slot)].status & zone::status::TAPPED != 0)
        .count();
    assert_eq!(tapped, 3, "{{3}} paid");
}

/// CR 702.34a: the card cast from its hand, with no flashback paid, goes to
/// its owner's graveyard as any instant does.
#[test]
fn the_same_card_from_hand_goes_to_the_graveyard() {
    let mut w = World::new(true, false);
    let mut hands = [0u32; 4];
    for s in 0..4u8 {
        w.board(s, &[STONE, STONE]);
        hands[usize::from(s)] = w.hand(s, 0, SNAP);
    }
    let d = w.until_cast();
    let slot = hands[usize::from(d.seat)];
    let p = w.cast(&d, hand_code(slot));
    assert_eq!(w.g.slots[slot as usize].cast_as, 0);
    w.resolve(p);
    assert_eq!(w.zone_of(slot), zone::graveyard(usize::from(d.seat)));
}

/// CR 608.2b, 702.34a: a flashback spell whose only target is gone does not
/// resolve and is exiled too.
#[test]
fn a_flashback_spell_that_fizzles_is_exiled() {
    let mut w = World::new(true, false);
    let mut graves = [0u32; 4];
    let mut bears = Vec::new();
    for s in 0..4u8 {
        w.board(s, &[STONE, STONE]);
        graves[usize::from(s)] = w.grave(s, 0, STRIKE);
        bears.push(w.board(s, &[BEAR])[0]);
    }
    let d = w.until_cast();
    let seat = usize::from(d.seat);
    let slot = graves[seat];
    let p = w.cast(&d, flash_code(slot));
    let gone = pack_dest(zone::graveyard(seat), Pos::Top);
    w.em(|b| Event::zone_move(b, bears[seat].to_u32(), gone, Cause::Effect));
    w.resolve(p);
    assert_eq!(w.zone_of(slot), zone::exile(4));
}

/// CR 701.6a, 702.34a: a flashback spell countered by `COUNTER` is exiled,
/// not put into its owner's graveyard.
#[test]
fn a_flashback_spell_that_is_countered_is_exiled() {
    let mut w = World::new(true, false);
    let mut graves = [0u32; 4];
    for s in 0..4u8 {
        w.board(s, &[STONE, STONE, STONE]);
        graves[usize::from(s)] = w.grave(s, 0, SNAP);
    }
    let d = w.until_cast();
    let seat = usize::from(d.seat);
    let slot = graves[seat];
    w.cast(&d, flash_code(slot));
    assert_eq!(w.g.slots[slot as usize].cast_as, FLASHBACK, "on the stack");
    let obj = ObjRef {
        slot: slot as u16,
        incarnation: w.g.slots[slot as usize].incarnation,
    };
    let mut ops = [Op::ZERO; 3];
    assemble("COUNTER r0\nRET", &mut ops).unwrap();
    let mut rng = StoreRng;
    let mut env = Env::new(&mut rng, &w.book, &mut *w.x);
    let mut ex = gx_core::exec::Exec::new(
        gx_core::exec::Context::seats(d.seat, d.seat),
        gx_core::exec::Work::from_env(&mut env),
    );
    ex.regs.r[0] = obj.to_u32();
    let routine = gx_core::exec::Routine {
        ops: &ops,
        consts: &[],
    };
    let armed = gx_alloc::check::arm();
    ex.run::<J, (), St, _>(&mut *w.g, &mut *w.d, &mut (), &mut StoreRng, &routine, 64)
        .unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(
        w.zone_of(slot),
        zone::exile(4),
        "countered flashback exiled"
    );
}

/// D6, CR 734: a flashback cast under a caller's mark rolls back to a
/// byte-equal store.
#[test]
fn a_flashback_cast_rolls_back_byte_equal() {
    let mut w = World::new(true, false);
    let mut graves = [0u32; 4];
    for s in 0..4u8 {
        w.board(s, &[STONE, STONE, STONE]);
        graves[usize::from(s)] = w.grave(s, 0, SNAP);
    }
    let d = w.until_cast();
    let i = w
        .index_of(&d, flash_code(graves[usize::from(d.seat)]))
        .expect("listed");
    let snap = w.g.clone();
    let armed = gx_alloc::check::arm();
    let h = open_mark::<J, (), St>(&mut w.g, &()).unwrap();
    let p = decision(w.apply(&d, i));
    assert_eq!(p.kind, DecisionKind::Priority);
    let mut keeps = [];
    rollback::<J, (), St>(&mut w.g, &mut w.d, &mut (), h, &mut keeps, &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(*w.g == *snap, "store differs after rollback");
}

/// CR 601.2f, 118.7: "this spell costs {2} less" lowers the cost the listing
/// tests, with and without cost modifiers in the program.
#[test]
fn a_spells_own_reduction_applies_to_the_hand_listing() {
    for mods in [false, true] {
        let mut w = World::new(false, mods);
        let cheap = w.hand(1, 0, CHEAP);
        assert!(w.casts(1).is_empty(), "nothing in the pool");
        w.pool(1, 1);
        assert_eq!(w.casts(1), [hand_code(cheap)], "{{3}} less {{2}} is {{1}}");
    }
}

/// CR 601.2f: stage `TOTAL` locks the printed {3} less {2}: one source is
/// tapped, not three.
#[test]
fn a_spells_own_reduction_is_locked_into_the_total() {
    let mut w = World::new(true, false);
    let mut hands = [0u32; 4];
    let mut stones = Vec::new();
    for s in 0..4u8 {
        stones.push(w.board(s, &[STONE, STONE, STONE]));
        hands[usize::from(s)] = w.hand(s, 0, CHEAP);
    }
    let d = w.until_cast();
    let seat = usize::from(d.seat);
    w.cast(&d, hand_code(hands[seat]));
    let tapped = stones[seat]
        .iter()
        .filter(|o| w.g.slots[usize::from(o.slot)].status & zone::status::TAPPED != 0)
        .count();
    assert_eq!(tapped, 1, "{{1}} paid");
}

/// 04 "Decisions": the cast list is strictly ascending, so a flashback from
/// a graveyard slot below a hand slot comes before the hand's cast.
#[test]
fn flashback_and_hand_casts_merge_in_slot_order() {
    let mut w = World::new(false, false);
    let grave = w.grave(1, 0, SNAP);
    let hand = w.hand(1, 0, SNAP);
    w.pool(1, 4);
    let mut out = [0u32; 16];
    let (n, disorder) = w.with(|cx| {
        let mut sink = Sink::all(&mut out);
        cast::list(cx, 1, &mut sink);
        (sink.count() as usize, sink.disorder())
    });
    assert_eq!(out[..n], [flash_code(grave), hand_code(hand)]);
    assert_eq!(disorder, 0);
}
