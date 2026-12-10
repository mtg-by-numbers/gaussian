//! A spell with no mana cost has an unpayable cost, unlike `{0}`, and is
//! castable only through an alternative cost (CR 118.6, 118.6a, 202.1b, 734.1).
//!
//! Invented cards:
//! - "Stub Unpayable": an instant with no mana cost.
//! - "Stub Zero": an instant costing `{0}`.
//! - "Stub Taxed": an instant with no mana cost and an additional cost of `{1}`.
//! - "Stub Flash": an instant with no mana cost and flashback `{2}`.
//! - "Stub Printed Flash": an instant with no mana cost and flashback equal to
//!   its mana cost.
//! - "Stub Reducer": spells you cast cost `{1}` less.
//! - "Stub Increaser": spells you cast cost `{1}` more.
//!
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::control::cast;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{Sink, class, code, operand::OBJECT_BASE};
use gx_prog::casting::{Casting, flag};
use gx_prog::costmod::{CostMod, flag as mflag};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{GENERIC, Pips, Spell, Target, Timing};
use gx_state::event::{EmitStore, Event, EventKind as K, designation, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::repl_index::ReplDef;

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const FILL: u16 = 1;
const UNPAYABLE: u16 = 2;
const ZERO: u16 = 3;
const TAXED: u16 = 4;
const FLASH: u16 = 5;
const PRINTED_FLASH: u16 = 6;
const REDUCER: u16 = 7;
const INCREASER: u16 = 8;
const BEAST: u16 = 9;
const MAD_AIM: u16 = 10;
const DISCARD_OP: u16 = 11;
const FREE_MAY: u16 = 12;
const PAID_MAY: u16 = 13;
const AIM_FREE: u16 = 14;
const ONE_CREATURE: [Target; 1] = [Target::plain(1 << 2, CREATURE, false)];

const FLASHBACK: u8 = 8;

struct Book {
    ret: [Op; 2],
    ops: [[Op; 6]; 3],
    consts: [u32; 1],
    mad_repl: [ReplDef; 1],
    flash: [Casting; 1],
    printed_flash: [Casting; 1],
    reducer: [CostMod; 1],
    increaser: [CostMod; 1],
    mods: bool,
}

impl Book {
    fn new(mods: bool) -> Self {
        let mut ret = [Op::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        let mut one: Pips = [0; 8];
        one[GENERIC] = 1;
        let mut two: Pips = [0; 8];
        two[GENERIC] = 2;
        let mut ops = [[Op::ZERO; 6]; 3];
        assemble("LOAD r1, k0\nMOVE r1, #3, #4\nRET", &mut ops[0]).unwrap();
        assemble(
            "LOAD r1, k0\nSET_ADD s0, r1, #0\nCAST s0, #3, #65535\nRET",
            &mut ops[1],
        )
        .unwrap();
        assemble(
            "LOAD r1, k0\nSET_ADD s0, r1, #0\nCAST s0, #2, #65535\nRET",
            &mut ops[2],
        )
        .unwrap();
        let d = gx_compile::cycling::madness::def();
        let mad_repl = ReplDef {
            kind: K::ZoneMove,
            zq: d.zq,
            qualifier: d.qualifier,
            class: d.class,
            flags: d.flags,
            routine: d.routine,
            affected: d.affected,
            source: d.source,
        };
        Self {
            ret,
            ops,
            consts: [0],
            mad_repl: [mad_repl],
            flash: [Casting {
                flags: flag::FLASHBACK,
                pips: two,
                ..Default::default()
            }],
            printed_flash: [Casting {
                flags: flag::FLASHBACK | flag::PRINTED,
                pips: [0; 8],
                ..Default::default()
            }],
            reducer: [CostMod {
                flags: mflag::YOU,
                pips: one,
                filter: Filter::ANY,
                ..CostMod::NONE
            }],
            increaser: [CostMod {
                flags: mflag::YOU | mflag::INCREASE,
                pips: one,
                filter: Filter::ANY,
                ..CostMod::NONE
            }],
            mods,
        }
    }

    fn spell_of(&self, card: u16) -> Option<Spell<'_>> {
        let (ops, cost, additional, targets): (&[Op], Pips, Pips, &[Target]) = match card {
            UNPAYABLE | ZERO | FLASH | PRINTED_FLASH => (&self.ret, [0; 8], [0; 8], &[]),
            TAXED => (&self.ret, [0; 8], [0, 0, 0, 0, 0, 0, 0, 1], &[]),
            MAD_AIM => (&self.ret, [0, 0, 0, 1, 0, 0, 0, 4], [0; 8], &ONE_CREATURE),
            DISCARD_OP => (&self.ops[0][..3], [0; 8], [0; 8], &[]),
            FREE_MAY => (&self.ops[1][..4], [0; 8], [0; 8], &[]),
            PAID_MAY => (&self.ops[2][..4], [0; 8], [0; 8], &[]),
            AIM_FREE => (&self.ret, [0; 8], [0; 8], &ONE_CREATURE),
            _ => return None,
        };
        Some(Spell {
            cost,
            additional,
            targets,
            timing: Timing::Instant,
            ops,
            consts: &self.consts,
            regs: 0x18,
            routine: 100 + card,
            ..Spell::EMPTY
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let pt = if card == BEAST { 2 } else { 0 };
        Face {
            name: u32::from(card) + 1,
            types: if card == BEAST { CREATURE } else { 0 },
            power: pt,
            toughness: pt,
            no_cost: matches!(card, UNPAYABLE | TAXED | FLASH | PRINTED_FLASH),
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
    fn has_casting(&self) -> bool {
        true
    }
    fn casting(&self, card: u16, _: u8) -> &[Casting] {
        match card {
            FLASH => &self.flash,
            PRINTED_FLASH => &self.printed_flash,
            _ => &[],
        }
    }
    fn has_cost_mods(&self) -> bool {
        self.mods
    }
    fn cost_mods(&self, card: u16, _: u8) -> &[CostMod] {
        match card {
            REDUCER => &self.reducer,
            INCREASER => &self.increaser,
            _ => &[],
        }
    }
    fn has_madness(&self) -> bool {
        true
    }
    fn madness_cost(&self, card: u16, face: u8) -> Option<Pips> {
        (face == 0 && card == MAD_AIM).then_some([0, 0, 0, 1, 0, 0, 0, 2])
    }
    fn has_repl_defs(&self) -> bool {
        true
    }
    fn repl_defs(&self, card: u16, face: u8) -> &[ReplDef] {
        if face == 0 && card == MAD_AIM {
            &self.mad_repl
        } else {
            &[]
        }
    }
}

const DECK: [u16; 20] = [FILL; 20];

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

fn hand_code(slot: u16) -> u32 {
    code(class::CAST, cast::operand(slot, 0, 0))
}

fn flash_code(slot: u16) -> u32 {
    code(class::CAST, cast::operand(slot, 0, FLASHBACK))
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("expected decision, got {other:?}"),
    }
}

impl World {
    fn new(mods: bool) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(mods),
        };
        w.g.set_rng(&Xoshiro256::from_seed(11));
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

    fn pool(&mut self, seat: u8, n: u8) {
        let key = mana::key(0, 3, mana::GENERIC);
        self.em(|b| {
            Event::new(K::AddMana, b)
                .with_seat(seat)
                .with_c(mana::word(key, n))
        });
    }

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

    fn castable(&mut self, seat: u8, slot: u16) -> bool {
        let armed = gx_alloc::check::arm();
        let ok = self.with(|cx| cast::castable(cx, seat, slot).unwrap());
        assert_eq!(armed.disarm(), 0);
        ok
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

    fn until_priority(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("no priority reached");
    }

    fn clear_decision(&mut self) {
        self.with(|cx| {
            let pass = code(class::PASS, 0);
            let keep = cx.read(0, 4) as u32;
            let ev = Event::new(K::ChoiceMade, 0).with_a(pass).with_b(keep);
            cx.emit_with(&ev, &[]).unwrap();
        });
    }

    fn index_of(&mut self, d: &Decision, want: u32) -> Option<u16> {
        let posing = d.frame;
        (0..d.count).find(|&i| {
            let c = self.with(|cx| {
                let f = cx.frame(posing).unwrap();
                gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
            });
            c == want
        })
    }
}

/// CR 118.6, 202.1b: a spell with no mana cost cannot be cast for its mana
/// cost even with mana in pool, while a `{0}` spell is castable.
#[test]
fn no_mana_cost_is_not_castable_unlike_zero() {
    let mut w = World::new(false);
    let d = w.until_priority();
    let s = d.seat;
    w.pool(s, 4);
    let no_cost = w.put(480, UNPAYABLE, s, zone::hand(usize::from(s)));
    let zero = w.put(481, ZERO, s, zone::hand(usize::from(s)));

    assert!(
        !w.castable(s, no_cost.slot),
        "CR 118.6: no mana cost is unpayable"
    );
    assert!(w.castable(s, zero.slot), "{{0}} is payable");
    assert_eq!(w.casts(s), vec![hand_code(zero.slot)]);
}

/// CR 118.6a: cost increases, cost reductions, additional costs, and commander
/// tax do not make an unpayable mana cost payable.
#[test]
fn modifiers_additional_costs_and_commander_tax_keep_no_cost_unpayable() {
    let mut w = World::new(true);
    let d = w.until_priority();
    let s = d.seat;
    w.pool(s, 6);
    let bf = zone::battlefield(4);
    w.put(300, REDUCER, s, bf);
    w.put(301, INCREASER, s, bf);

    let plain = w.put(480, UNPAYABLE, s, zone::hand(usize::from(s)));
    let taxed = w.put(481, TAXED, s, zone::hand(usize::from(s)));
    let cmdr = w.put(482, UNPAYABLE, s, zone::command(4));
    w.em(|b| {
        Event::new(K::Designate, b)
            .with_a(cmdr.to_u32())
            .with_c(u32::from(designation::COMMANDER) | 1 << 8)
    });

    assert!(!w.castable(s, plain.slot));
    assert!(!w.castable(s, taxed.slot));
    assert!(!w.castable(s, cmdr.slot));
    assert!(w.casts(s).is_empty());
}

/// CR 118.6, 734.1: directly entering the Cast frame for a spell with no mana
/// cost and no alternative cost rolls back cleanly to the undo mark.
#[test]
fn direct_cast_of_no_mana_cost_rolls_back() {
    let mut w = World::new(false);
    let d = w.until_priority();
    let s = d.seat;
    w.pool(s, 4);
    let card = w.put(480, UNPAYABLE, s, zone::hand(usize::from(s)));
    w.clear_decision();
    let before = *w.g;

    let armed = gx_alloc::check::arm();
    w.with(|cx| cast::begin(cx, s, cast::operand(card.slot, 0, 0)).unwrap());
    let out = w.step();
    assert_eq!(armed.disarm(), 0);
    let d2 = decision(out);
    assert_eq!(d2.kind, DecisionKind::Priority);
    assert_eq!(
        w.g.slots[usize::from(card.slot)].zone,
        zone::hand(usize::from(s)),
        "unpayable cast rolls back to hand"
    );
    assert_eq!(
        w.g.slots[usize::from(card.slot)].incarnation,
        before.slots[usize::from(card.slot)].incarnation,
        "rollback restores incarnation"
    );
    let r = w.g.regions();
    assert!(
        gx_state::zone::segment(r.order, r.zones, r.index, zone::stack(4)).is_empty(),
        "nothing remains on the stack"
    );
}

/// CR 118.6a, 118.6: flashback with an explicit mana cost may be paid for a
/// card with no mana cost; flashback at the card's own mana cost is unpayable.
#[test]
fn flashback_explicit_cost_pays_while_printed_cost_refuses() {
    let mut w = World::new(false);
    let d0 = w.until_priority();
    let s = d0.seat;
    w.pool(s, 2);
    let gy = zone::graveyard(usize::from(s));
    let explicit = w.put(400, FLASH, s, gy);
    let printed = w.put(401, PRINTED_FLASH, s, gy);
    w.clear_decision();
    let d = decision(w.step());

    assert_eq!(
        w.casts(s),
        vec![flash_code(explicit.slot)],
        "explicit flashback is offered; printed-cost flashback on no-cost card is not"
    );
    assert!(w.index_of(&d, flash_code(printed.slot)).is_none());

    let idx = w.index_of(&d, flash_code(explicit.slot)).expect("offered");
    let armed = gx_alloc::check::arm();
    let mut o = w.apply(&d, idx);
    for _ in 0..4 {
        let p = decision(o);
        assert_eq!(p.kind, DecisionKind::Priority);
        o = w.apply(&p, 0);
    }
    assert_eq!(armed.disarm(), 0);
    assert_eq!(
        w.g.slots[usize::from(explicit.slot)].zone,
        zone::exile(4),
        "flashback resolves and exiles"
    );
}

/// CR 118.6a, 118.9: casting without paying its mana cost succeeds for a card
/// with no mana cost, whereas a non-free resolving cast does not cast it.
#[test]
fn cast_without_paying_mana_cost_succeeds_for_no_cost_spell() {
    let mut w = World::new(false);
    let d = w.until_priority();
    let s = d.seat;
    let hand = zone::hand(usize::from(s));
    let card = w.put(480, UNPAYABLE, s, hand);

    // Non-free resolving cast cannot pay an unpayable cost.
    w.clear_decision();
    let armed = gx_alloc::check::arm();
    w.with(|cx| cast::begin_resolving(cx, s, card, false).unwrap());
    let _ = w.step();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(
        w.g.slots[usize::from(card.slot)].zone,
        hand,
        "non-free cast leaves the no-cost card in hand"
    );

    // Cast without paying its mana cost (CR 118.6a, 118.9) succeeds.
    w.clear_decision();
    let armed = gx_alloc::check::arm();
    w.with(|cx| cast::begin_resolving(cx, s, card, true).unwrap());
    let o = w.step();
    assert_eq!(armed.disarm(), 0);
    let p = decision(o);
    assert_eq!(p.kind, DecisionKind::Priority);
    assert_eq!(
        w.g.slots[usize::from(card.slot)].zone,
        zone::stack(4),
        "free alternative cost puts the no-cost spell on the stack"
    );
}

fn pass_round(w: &mut World, mut d: Decision) -> Decision {
    for _ in 0..4 {
        assert_eq!(d.kind, DecisionKind::Priority);
        d = decision(w.apply(&d, 0));
    }
    d
}

fn pick_code(w: &mut World, d: &Decision, want: u32) -> Decision {
    let i = w.index_of(d, want).expect("legal action missing");
    decision(w.apply(d, i))
}

fn pool_total(w: &World, seat: u8) -> u32 {
    let p = &w.g.seats[usize::from(seat)].mana_pool;
    (0..mana::CELLS)
        .map(|i| u32::from(mana::count(mana::cell(p, i))))
        .sum()
}

fn begin_free(w: &mut World, s: u8, card: ObjRef) -> Decision {
    w.clear_decision();
    w.with(|cx| cast::begin_resolving(cx, s, card, true).unwrap());
    decision(w.step())
}

/// CR 702.35a, 608.2g, 601.2c: unpayable or untargetable Madness skips `YES`/`NO`
/// and bins the card; payable + targeted asks, casts on `YES`, and bins on `NO`.
#[test]
fn may_madness_gates_choice_on_affordability_and_targets() {
    for (mana_n, with_beast, accept) in [
        (0u8, true, false),
        (3, false, false),
        (3, true, true),
        (3, true, false),
    ] {
        let mut w = World::new(false);
        let s = w.until_priority().seat;
        let hand = zone::hand(usize::from(s));
        let mad = w.put(450, MAD_AIM, s, hand);
        let disc = w.put(451, DISCARD_OP, s, hand);
        let beast = with_beast.then(|| w.put(452, BEAST, s, zone::battlefield(4)));
        w.book.consts[0] = mad.to_u32();
        if mana_n > 0 {
            w.pool(s, mana_n);
        }
        let d = begin_free(&mut w, s, disc);
        let after = pass_round(&mut w, d);
        assert_eq!(w.g.slots[usize::from(mad.slot)].zone, zone::exile(4));
        let armed = gx_alloc::check::arm();
        let mut res = pass_round(&mut w, after);
        assert_eq!(armed.disarm(), 0);
        let grave = zone::graveyard(usize::from(s));
        if mana_n > 0 && with_beast {
            assert_eq!(res.kind, DecisionKind::Choose);
            res = pick_code(&mut w, &res, code(class::CHOOSE, u32::from(accept)));
            if accept {
                let tgt = code(class::CHOOSE, OBJECT_BASE + u32::from(beast.unwrap().slot));
                res = pick_code(&mut w, &res, tgt);
            }
        }
        let want_z = if mana_n > 0 && with_beast && accept {
            zone::stack(4)
        } else {
            grave
        };
        let want_p = if accept { 0 } else { u32::from(mana_n) };
        let got_z = w.g.slots[usize::from(mad.slot)].zone;
        assert_eq!(
            (res.kind, got_z, pool_total(&w, s)),
            (DecisionKind::Priority, want_z, want_p)
        );
    }
}

/// CR 608.2g, 601.2c, 118.9d, 118.6a: `FREE | MAY` (targeted or taxed) and paid
/// `MAY` skip `YES`/`NO` when uncastable, and ask and cast cleanly when playable.
#[test]
fn may_free_and_paid_casts_gate_choice_on_targets_tax_and_cost() {
    for (tax, caster_id, exiled_id, mana_n, with_beast, ask) in [
        (false, FREE_MAY, AIM_FREE, 0u8, false, false),
        (false, FREE_MAY, AIM_FREE, 0, true, true),
        (true, FREE_MAY, ZERO, 0, false, false),
        (true, FREE_MAY, ZERO, 1, false, true),
        (false, PAID_MAY, UNPAYABLE, 4, false, false),
        (false, PAID_MAY, TAXED, 1, false, false),
        (false, FREE_MAY, TAXED, 0, false, false),
        (false, FREE_MAY, TAXED, 1, false, true),
    ] {
        let mut w = World::new(tax);
        let s = w.until_priority().seat;
        let exiled = w.put(450, exiled_id, s, zone::exile(4));
        let caster = w.put(451, caster_id, s, zone::hand(usize::from(s)));
        let beast = with_beast.then(|| w.put(452, BEAST, s, zone::battlefield(4)));
        w.book.consts[0] = exiled.to_u32();
        let d = begin_free(&mut w, s, caster);
        if tax {
            w.put(453, INCREASER, s, zone::battlefield(4));
        }
        if mana_n > 0 {
            w.pool(s, mana_n);
        }
        let armed = gx_alloc::check::arm();
        let mut res = pass_round(&mut w, d);
        assert_eq!(armed.disarm(), 0);
        if ask {
            assert_eq!(res.kind, DecisionKind::Choose);
            res = pick_code(&mut w, &res, code(class::CHOOSE, 1));
            if let Some(b) = beast {
                let tgt = code(class::CHOOSE, OBJECT_BASE + u32::from(b.slot));
                res = pick_code(&mut w, &res, tgt);
            }
        }
        let want_z = if ask { zone::stack(4) } else { zone::exile(4) };
        let want_p = if ask { 0 } else { u32::from(mana_n) };
        let got_z = w.g.slots[usize::from(exiled.slot)].zone;
        assert_eq!(
            (res.kind, got_z, pool_total(&w, s)),
            (DecisionKind::Priority, want_z, want_p)
        );
    }
}
