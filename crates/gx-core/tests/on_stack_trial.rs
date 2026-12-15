//! A cast is judged with its card on the stack only when that can change a
//! candidate (CR 601.2a, 601.2c). Invented cards:
//!
//! - "Stub Tide": a creature whose power and toughness are the number of cards in
//!   its controller's hand (all zones, a characteristic-defining part).
//! - "Stub Smite": an instant that targets a creature.
//! - "Stub Heavy Smite": an instant that targets a creature with power at least
//!   the size its controller's hand has with the spell in it.
//!
//! - "Stub Bear": a 20/20 creature.
//!
//! The board reads a hand, so the listing asks whether the move to the stack can
//! change what a target reads. "Stub Smite" reads no power or toughness: its
//! cast is listed from the hand and the `chars` view is not walked again. "Stub
//! Heavy Smite" reads power: with the card on the stack the hand is one smaller,
//! so it is listed only when the hand is one larger than that, and each listing
//! answers for the hand it finds. Every engine call runs armed with zero
//! allocations.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::control::cast;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Env, StoreRng};
use gx_core::legal::Sink;
use gx_prog::filter::{Atom, Clause, Filter, atom, cmp, patch, sig};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{GENERIC, Pips, Spell, Target, Timing};
use gx_state::event::{EmitStore, Event, EventKind as K, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{
    COUNT_HAND, Face, Filter as CeFilter, Op as CeOp, Part, Program, Static, layer, zone_bit,
};
use gx_view::derive::{self, ViewId};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const FILL: u16 = 1;
const TIDE: u16 = 2;
const SMITE: u16 = 3;
const HEAVY: u16 = 4;
const BEAR: u16 = 5;
const SPELL_ROUTINE: u16 = 100;
const CDA_ROUTINE: u16 = 200;

const DECK: [u16; 20] = [FILL; 20];

/// A creature whose power is at least `n`.
fn power_at_least(n: i16) -> Filter {
    let mut f = Filter::ANY;
    let m = u128::from(CREATURE) << sig::TYPES;
    f.clauses[0] = Clause {
        mask: m,
        want: m,
        patch: patch::NONE,
    };
    f.n = 1;
    f.atoms[0] = Atom {
        kind: atom::POWER,
        cmp: cmp::GE,
        value: n,
        clauses: 1,
    };
    f.atoms_n = 1;
    f.with_reads()
}

struct Book {
    ret: [Op; 2],
    cda: [Static; 1],
    any: [Target; 1],
    big: [Target; 1],
}

impl Book {
    fn new(n: i16) -> Self {
        let mut ret = [Op::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        let on = Target::plain(1 << 2, CREATURE, false);
        Self {
            ret,
            cda: [Static {
                routine: CDA_ROUTINE,
                parts: 1,
                zones: zone_bit::ALL,
            }],
            any: [on],
            big: [Target {
                filter: power_at_least(n),
                ..on
            }],
        }
    }

    fn spell_of(&self, card: u16) -> Option<Spell<'_>> {
        let targets: &[Target] = match card {
            SMITE => &self.any,
            HEAVY => &self.big,
            _ => return None,
        };
        let mut cost: Pips = [0; 8];
        cost[GENERIC] = 1;
        Some(Spell {
            cost,
            targets,
            timing: Timing::Instant,
            ops: &self.ret,
            regs: 1,
            routine: SPELL_ROUTINE + card,
            ..Spell::EMPTY
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        Face {
            name: u32::from(card) + 1,
            types: if matches!(card, TIDE | BEAR) { CREATURE } else { 0 },
            power: if card == BEAR { 20 } else { 0 },
            toughness: if card == BEAR { 20 } else { 0 },
            ..Face::default()
        }
    }

    fn statics(&self, card: u16, _: u8) -> &[Static] {
        if card == TIDE { &self.cda } else { &[] }
    }

    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        (routine == CDA_ROUTINE && part == 0).then_some(Part {
            ext: 0,
            layer: layer::L7A,
            op: CeOp::SetPtCount,
            arg: COUNT_HAND,
            p: 1,
            t: 1,
            from_regs: false,
            cda: true,
            filter: CeFilter::SELF,
        })
    }

    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        self.spell_of(card)
    }

    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.spell_of(r.checked_sub(SPELL_ROUTINE)?)
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    next: u32,
}

impl World {
    fn new() -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(0),
            next: 480,
        };
        w.g.set_rng(&Xoshiro256::from_seed(5));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 40,
                format: 0,
            };
            game::start_with(cx, &setup, Options { autopay: true }).unwrap();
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

    fn put(&mut self, card: u16, seat: u8, z: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let to = pack_dest(z, Pos::Bottom);
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, slot, to, Cause::Create)
                .with_b(u32::from(card) | u32::from(seat) << 24);
            cx.emit_with(&ev, &[]).unwrap()
        });
        self.g.slots[usize::from(o.slot)].set_controller(seat);
        o
    }

    fn hand_len(&mut self, seat: u8) -> i16 {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::hand(usize::from(seat))).len() as i16
    }

    fn pool(&mut self, seat: u8, n: u8) {
        let key = mana::key(0, 3, mana::GENERIC);
        self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::new(K::AddMana, b)
                .with_seat(seat)
                .with_c(mana::word(key, n));
            cx.emit_with(&ev, &[]).unwrap();
        });
    }

    /// Whether the card in `slot` is listed, and whether the listing walked
    /// `chars` again (a view generation only goes up).
    fn listed(&mut self, seat: u8, slot: u16) -> (bool, bool) {
        self.with(|cx| cx.pull(ViewId::Chars).unwrap());
        let before = derive::view_generation(&*self.d, ViewId::Chars);
        let armed = gx_alloc::check::arm();
        let mut out = [0u32; 32];
        let n = self.with(|cx| {
            let mut sink = Sink::all(&mut out);
            cast::list(cx, seat, &mut sink);
            sink.count() as usize
        });
        assert_eq!(armed.disarm(), 0);
        let code = gx_core::legal::code(gx_core::legal::class::CAST, cast::operand(slot, 0, 0));
        let walked = derive::view_generation(&*self.d, ViewId::Chars) != before;
        (out[..n.min(32)].contains(&code), walked)
    }
}

/// A hand that reads power: the creature is one smaller with the card on the
/// stack, so the card is listed when the hand has one more than the filter asks.
fn board(card: u16, extra: usize) -> (World, ObjRef, u8) {
    let mut w = World::new();
    let seat = 0;
    w.put(TIDE, seat, zone::battlefield(4));
    let spell = w.put(card, seat, zone::hand(0));
    for _ in 0..extra {
        w.put(FILL, seat, zone::hand(0));
    }
    let n = w.hand_len(seat);
    // The creature is `n` with the spell in the hand, `n - 1` on the stack.
    w.book = Book::new(n);
    w.pool(seat, 2);
    (w, spell, seat)
}

/// CR 601.2c: a spell that reads power is judged with its card on the stack,
/// every time it is listed, for the hand it finds.
#[test]
fn a_target_that_reads_power_is_judged_on_the_stack_for_each_hand() {
    let (mut w, spell, seat) = board(HEAVY, 0);
    let (listed, walked) = w.listed(seat, spell.slot);
    assert!(!listed, "the creature is one smaller with the spell on the stack");
    assert!(walked, "the card was tried on the stack");
    let n = w.hand_len(seat);
    w.put(FILL, seat, zone::hand(0));
    w.book = Book::new(n);
    let (listed, walked) = w.listed(seat, spell.slot);
    assert!(listed, "a card more in the hand: the creature is {n} with the spell on the stack");
    assert!(walked);
}

/// CR 601.2c: a spell whose target reads no power or toughness has the same
/// candidates on the stack, so its card is not tried there: `chars` is not
/// walked, and the answer is the one the hand gives, for every hand.
#[test]
fn a_target_that_reads_no_power_is_not_tried_on_the_stack() {
    let (mut w, smite, seat) = board(SMITE, 2);
    let (listed, walked) = w.listed(seat, smite.slot);
    assert!(listed);
    assert!(!walked, "no power or toughness is read: the card stays in the hand");
    w.put(FILL, seat, zone::hand(0));
    let (listed, walked) = w.listed(seat, smite.slot);
    assert!(listed && !walked, "a hand of another size");
}

/// CR 601.2c: a counted power of a creature that is not on the battlefield can
/// change no candidate there, so a spell that reads power is not tried on the
/// stack either, and a candidate that is there decides the listing.
#[test]
fn a_counted_creature_outside_the_target_zones_is_not_tried() {
    let mut w = World::new();
    let seat = 0;
    w.put(TIDE, seat, zone::graveyard(0));
    w.put(BEAR, seat, zone::battlefield(4));
    let spell = w.put(HEAVY, seat, zone::hand(0));
    let n = w.hand_len(seat);
    w.book = Book::new(n);
    w.pool(seat, 2);
    let (listed, walked) = w.listed(seat, spell.slot);
    assert!(listed, "the 20/20 is a candidate on the stack as in the hand");
    assert!(!walked, "the creature that counts the hand is in a graveyard");
}

/// CR 601.2e, 734.1: the trial of a cast on the stack is taken back whole, so
/// listing a posed decision again leaves its tag: `apply` with the tag `step`
/// returned works (#5564).
#[test]
fn listing_a_posed_decision_again_keeps_its_tag() {
    use gx_core::control::{DecisionKind, Outcome, apply, step};
    use gx_core::legal::{clear_tag, enumerate};
    let mut w = World::new();
    let seat = 0;
    let mut src = StoreRng;
    let mut log = ();
    let mut dec: Option<gx_core::control::Decision> = None;
    for _ in 0..64 {
        let mut env = Env::new(&mut src, &w.book, &mut *w.x);
        let r = match dec {
            None => step::<J, (), St, _>(&mut *w.g, &mut *w.d, &mut log, &mut env),
            Some(d) => apply::<J, (), St, _>(&mut *w.g, &mut *w.d, &mut log, &mut env, d.tag, 0),
        };
        match r {
            Ok(Outcome::Decision(d)) if d.kind == DecisionKind::Priority && d.seat == seat => {
                dec = Some(d);
                break;
            }
            Ok(Outcome::Decision(d)) => dec = Some(d),
            other => panic!("expected a decision, got {other:?}"),
        }
        let _ = env;
    }
    let dec = dec.expect("seat 0 has priority");
    assert_eq!(dec.kind, DecisionKind::Priority);
    w.put(TIDE, seat, zone::battlefield(4));
    let spell = w.put(HEAVY, seat, zone::hand(0));
    // A card more in the hand: the creature is as big with the spell on the stack.
    let n = w.hand_len(seat);
    w.put(FILL, seat, zone::hand(0));
    w.book = Book::new(n);
    w.pool(seat, 2);
    assert!(w.listed(seat, spell.slot).0, "the trial runs for this hand");
    clear_tag(&mut w.x.legal_tag);
    let tag = w.with(|cx| {
        let posing = cx.frame(dec.frame).unwrap();
        let mut out = [0u32; 64];
        let mut sink = Sink::all(&mut out);
        enumerate(cx, posing, dec.kind, &mut sink);
        cx.decision().unwrap().unwrap().tag
    });
    assert_eq!(tag, dec.tag, "listing moved the decision's tag");
    let mut env = Env::new(&mut src, &w.book, &mut *w.x);
    let r = apply::<J, (), St, _>(&mut *w.g, &mut *w.d, &mut log, &mut env, dec.tag, 0);
    assert!(r.is_ok(), "{r:?}");
}
