//! Edge-case tests for target LKI, kicked multi-target spells with illegal
//! targets, countered stack abilities, self-exiling spells, and reused stack
//! copy slots (#1425 items 1, 2, 3; CR 608.2b, 608.2h, 701.6a, 113.7, 400.7).
//!
//! Every engine run is armed: zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT, INSTANT};
use gx_core::act;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::exec::zone_code;
use gx_core::legal::{
    arg_of, class, class_of,
    operand::{Action, OBJECT_BASE, decode},
};
use gx_log::log::FullRing;
use gx_prog::casting::{self, Casting};
use gx_prog::filter::prop;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Spell, Target, Timing};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d01_store_identity_zones::Lki;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

const SPELL_A: u16 = 1;
const SPELL_B: u16 = 2;
const BEAR: u16 = 3;
const ACTIVATOR: u16 = 4;

const RT_A: u16 = 11;
const RT_B: u16 = 12;
const RT_ACT: u16 = 13;

const ONE_OBJECT: [Target; 1] = [Target::plain(1 << zone_code::BATTLEFIELD, 0, false)];
const ONE_STACK: [Target; 1] = [Target::plain(1 << zone_code::STACK, 0, false)];
const OBJECT_AND_PLAYER: [Target; 2] = [
    Target::plain(1 << zone_code::BATTLEFIELD, 0, false),
    Target::plain(0, 0, true),
];

const DECK: [u16; 20] = [SPELL_A; 20];

struct Book {
    ops_a: [Op; 32],
    n_a: usize,
    targets_a: &'static [Target],
    kicker_a: bool,
    ops_b: [Op; 32],
    n_b: usize,
    targets_b: &'static [Target],
    act_ops: [Op; 8],
    n_act: usize,
}

impl Book {
    fn new(text_a: &str, targets_a: &'static [Target], kicker_a: bool) -> Self {
        let mut ops_a = [Op::ZERO; 32];
        let n_a = assemble(text_a, &mut ops_a).expect("spell A assembles") + 1;
        let mut ops_b = [Op::ZERO; 32];
        let n_b = assemble("RET", &mut ops_b).expect("spell B assembles") + 1;
        let mut act_ops = [Op::ZERO; 8];
        let n_act = assemble("GAIN_LIFE ctx.controller, #5\nRET", &mut act_ops)
            .expect("activator assembles")
            + 1;
        Self {
            ops_a,
            n_a,
            targets_a,
            kicker_a,
            ops_b,
            n_b,
            targets_b: &ONE_OBJECT,
            act_ops,
            n_act,
        }
    }

    fn with_spell_b(mut self, text_b: &str, targets_b: &'static [Target]) -> Self {
        let mut ops_b = [Op::ZERO; 32];
        let n_b = assemble(text_b, &mut ops_b).expect("spell B assembles") + 1;
        self.ops_b = ops_b;
        self.n_b = n_b;
        self.targets_b = targets_b;
        self
    }

    fn spell_a(&self) -> Spell<'_> {
        Spell {
            cost: [0; 8],
            targets: self.targets_a,
            timing: Timing::Instant,
            ops: &self.ops_a[..self.n_a],
            regs: 6,
            routine: RT_A,
            ..Spell::EMPTY
        }
    }

    fn spell_b(&self) -> Spell<'_> {
        Spell {
            cost: [0; 8],
            targets: self.targets_b,
            timing: Timing::Instant,
            ops: &self.ops_b[..self.n_b],
            regs: 6,
            routine: RT_B,
            ..Spell::EMPTY
        }
    }
}

const FREE_KICKER: [Casting; 1] = [Casting {
    flags: casting::flag::KICK,
    pips: [0; 8],
    ..Casting::NONE
}];

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        match card {
            SPELL_A | SPELL_B => Face {
                types: INSTANT,
                ..Face::default()
            },
            BEAR => Face {
                types: CREATURE,
                power: 3,
                toughness: 3,
                ..Face::default()
            },
            ACTIVATOR => Face {
                types: ENCHANTMENT,
                ..Face::default()
            },
            _ => Face::default(),
        }
    }

    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }

    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }

    fn has_casting(&self) -> bool {
        self.kicker_a
    }

    fn casting(&self, card: u16, _: u8) -> &[Casting] {
        if card == SPELL_A && self.kicker_a {
            &FREE_KICKER
        } else {
            &[]
        }
    }

    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        match card {
            SPELL_A => Some(self.spell_a()),
            SPELL_B => Some(self.spell_b()),
            _ => None,
        }
    }

    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        match r {
            RT_A => Some(self.spell_a()),
            RT_B => Some(self.spell_b()),
            _ => None,
        }
    }

    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        (card == ACTIVATOR && i == 0).then(|| Ability {
            cost: [0; 8],
            tap: false,
            mana: false,
            effect: Spell {
                cost: [0; 8],
                timing: Timing::Instant,
                ops: &self.act_ops[..self.n_act],
                regs: 1,
                routine: RT_ACT,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        })
    }

    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        (r == RT_ACT)
            .then(|| self.ability(ACTIVATOR, 0, 0))
            .flatten()
    }
}

#[derive(Default)]
struct Log {
    ring: FullRing,
    pop_counter_count: usize,
}

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if ev.event_kind() == Some(K::PopStack) && ev.cause == Cause::Counter as u8 {
            self.pop_counter_count += 1;
        }
        self.ring.append(ev);
    }
    fn mark(&self) -> FullMark {
        self.ring.mark()
    }
    fn check(&self, mark: FullMark) -> Result<(), FullLogError> {
        self.ring.check(mark)
    }
    fn restore(&mut self, mark: FullMark) -> Result<(), FullLogError> {
        self.ring.restore(mark)
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    log: Log,
}

impl World {
    fn new(book: Book, life: u32) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
            log: Log::default(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(7));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            game::start(
                cx,
                &Setup {
                    decks: &decks,
                    life,
                    format: 0,
                },
            )
            .unwrap();
        });
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Full, Log, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx = Ctx::<Full, Log, St, StoreRng>::new(
            &mut *self.g,
            &mut *self.d,
            &mut self.log,
            &mut env,
        );
        f(&mut cx)
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<Full, Log, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<Full, Log, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut env,
            d.tag,
            i,
        )
        .unwrap()
    }

    fn code(&mut self, d: &Decision, i: u16) -> u32 {
        let posing = d.frame;
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
        })
    }

    fn life(&self, seat: usize) -> i32 {
        self.g.seats[seat].life
    }

    fn stack_len(&self) -> usize {
        self.g.zones[zone::stack(4) as usize].len as usize
    }

    fn stack_top(&self) -> ObjRef {
        let seg = zone::segment(
            &self.g.order,
            &self.g.zones,
            &n4::ZONE_HEADER_IDX,
            zone::stack(4),
        );
        let slot = *seg.first().expect("non-empty stack");
        ObjRef {
            slot,
            incarnation: self.g.slots[usize::from(slot)].incarnation,
        }
    }

    fn zone_of(&self, o: ObjRef) -> u8 {
        self.g.slots[usize::from(o.slot)].zone
    }

    fn put_in(&mut self, card: u16, seat: u8, zn: u8) -> ObjRef {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .expect("free slot");
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, slot as u32, pack_dest(zn, Pos::Bottom), Cause::Create)
                .with_b(u32::from(card) | (u32::from(seat) << 24));
            cx.emit_with(&ev, &[]).unwrap()
        });
        let s = &mut self.g.slots[usize::from(o.slot)];
        s.set_owner(seat);
        s.set_controller(seat);
        o
    }

    fn put_bf(&mut self, card: u16, seat: u8) -> ObjRef {
        self.put_in(card, seat, zone::battlefield(4))
    }

    fn exile_now(&mut self, o: ObjRef) {
        let owner = self.g.slots[usize::from(o.slot)].owner() as usize;
        self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(
                b,
                o.to_u32(),
                pack_dest(zone::exile(owner), Pos::Top),
                Cause::Effect,
            );
            cx.emit_with(&ev, &[]).unwrap()
        });
    }

    fn until_priority(&mut self, seat: u8) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority && d.seat == seat {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("priority for seat {seat} never arrived");
    }

    fn pass_until_priority(&mut self, mut d: Decision, seat: u8) -> Decision {
        for _ in 0..64 {
            if d.kind == DecisionKind::Priority && d.seat == seat {
                return d;
            }
            d = decision(self.apply(&d, 0));
        }
        panic!("priority for seat {seat} never arrived");
    }

    fn find_cast(&mut self, d: &Decision, card_obj: ObjRef) -> u16 {
        for i in 0..d.count {
            let code = self.code(d, i);
            if class_of(code) == class::CAST
                && let Action::Cast { slot, .. } = decode(code)
                && slot == card_obj.slot
            {
                return i;
            }
        }
        panic!("no cast action for slot {}", card_obj.slot);
    }

    fn find_cast_any(&mut self, d: &Decision) -> u16 {
        for i in 0..d.count {
            if class_of(self.code(d, i)) == class::CAST {
                return i;
            }
        }
        panic!("no cast action");
    }

    fn find_activate(&mut self, d: &Decision, perm: ObjRef) -> u16 {
        for i in 0..d.count {
            let code = self.code(d, i);
            if class_of(code) == class::ACTIVATE
                && let Action::Activate { slot, .. } = decode(code)
                && slot == perm.slot
            {
                return i;
            }
        }
        panic!("no activate action for slot {}", perm.slot);
    }

    fn choose(&mut self, t: &Decision, want: u32) -> u16 {
        (0..t.count)
            .find(|&i| arg_of(self.code(t, i)) == want)
            .unwrap_or_else(|| panic!("no candidate {want}"))
    }

    fn resolve(&mut self, mut d: Decision) -> Decision {
        for _ in 0..64 {
            if d.kind == DecisionKind::Priority && self.stack_len() == 0 {
                return d;
            }
            d = decision(self.apply(&d, 0));
        }
        panic!("resolution never ended");
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

/// #1425 item 1 (CR 608.2b): a kicked multi-target spell whose target 0 became
/// illegal before resolution keeps copied register `r2` dead instead of
/// fabricating `ChEntry::ZERO` (`Seat(0)` / `0`) from free `r.lki[0]`.
#[test]
fn kicked_spell_with_illegal_target_keeps_copied_register_dead() {
    // Part A: GET #CONTROLLER on copied dead register must not hit Seat(0).
    let text_ctl = format!(
        "LOAD r2, r0\nDESTROY r0\nGET r3, r2, #{}\nLOSE_LIFE r3, #3\nGAIN_LIFE r1, #2\nRET",
        prop::CONTROLLER
    );
    let mut w = World::new(Book::new(&text_ctl, &OBJECT_AND_PLAYER, true), 40);
    let armed = gx_alloc::check::arm();
    let bear = w.put_bf(BEAR, 2);
    let d = w.until_priority(1);
    let cast_i = w.find_cast_any(&d);
    let d_kick = decision(w.apply(&d, cast_i));
    assert_eq!(d_kick.kind, DecisionKind::Choose);
    let t0 = decision(w.apply(&d_kick, 1)); // kick!
    let i0 = w.choose(&t0, OBJECT_BASE + u32::from(bear.slot));
    let t1 = decision(w.apply(&t0, i0));
    let i1 = w.choose(&t1, 1); // Seat 1
    let p = decision(w.apply(&t1, i1));
    let top = w.stack_top();
    assert_eq!(w.g.slots[usize::from(top.slot)].stack_source, 0);
    assert_eq!(w.g.slots[usize::from(top.slot)].cast_flags & 1, 1);

    // Target 0 leaves before resolution so r0 is dead while target 1 stays legal.
    w.exile_now(bear);
    let _ = w.resolve(p);
    assert_eq!(w.life(1), 42, "Seat 1 gains 2 from legal target 1");
    assert_eq!(
        w.life(0),
        40,
        "Seat 0 must not lose 3 life from fabricated ChEntry::ZERO controller"
    );
    assert_eq!(armed.disarm(), 0);

    // Part B: GET #POWER on copied dead register must leave r3 dead, not live 0.
    let text_pow = format!(
        "LOAD r2, r0\nDESTROY r0\nGET r3, r2, #{}\nADD r4, r3, #1\nLOSE_LIFE r1, r4\nGAIN_LIFE r1, #2\nRET",
        prop::POWER
    );
    let mut w2 = World::new(Book::new(&text_pow, &OBJECT_AND_PLAYER, true), 40);
    let armed2 = gx_alloc::check::arm();
    let bear2 = w2.put_bf(BEAR, 2);
    let d = w2.until_priority(1);
    let cast_i = w2.find_cast_any(&d);
    let d_kick = decision(w2.apply(&d, cast_i));
    let t0 = decision(w2.apply(&d_kick, 1));
    let i0 = w2.choose(&t0, OBJECT_BASE + u32::from(bear2.slot));
    let t1 = decision(w2.apply(&t0, i0));
    let i1 = w2.choose(&t1, 1);
    let p = decision(w2.apply(&t1, i1));
    w2.exile_now(bear2);
    let _ = w2.resolve(p);
    assert_eq!(
        w2.life(1),
        42,
        "Seat 1 gains 2 and loses 0 (GET #POWER on dead r2 stays dead, not live 0)"
    );
    assert_eq!(armed2.disarm(), 0);
}

/// #1425 item 2 (CR 608.2h, 701.6a, 113.7): countering a stack ability target
/// (`EventKind::PopStack`) captures `TargetLki`, so a follow-up `GET #CONTROLLER`
/// reads the countered ability's controller.
#[test]
fn countering_stack_ability_target_captures_target_lki() {
    let text = format!(
        "LOAD r1, r0\nCOUNTER r0\nGET r2, r1, #{}\nLOSE_LIFE r2, #3\nRET",
        prop::CONTROLLER
    );
    let mut w = World::new(Book::new(&text, &ONE_STACK, false), 40);
    let armed = gx_alloc::check::arm();
    let act_perm = w.put_bf(ACTIVATOR, 1);
    let counter_card = w.put_in(SPELL_A, 0, zone::hand(0));

    // Seat 1 activates the ability.
    let d1 = w.until_priority(1);
    let act_i = w.find_activate(&d1, act_perm);
    let after_act = decision(w.apply(&d1, act_i));
    let ab = w.stack_top();
    assert_ne!(w.g.slots[usize::from(ab.slot)].stack_source, 0);

    // Seat 0 responds by casting the counterspell targeting the stack ability.
    let d0 = w.pass_until_priority(after_act, 0);
    let cast_i = w.find_cast(&d0, counter_card);
    let t0 = decision(w.apply(&d0, cast_i));
    let i0 = w.choose(&t0, OBJECT_BASE + u32::from(ab.slot));
    let p = decision(w.apply(&t0, i0));
    let _ = w.resolve(p);

    assert_eq!(w.log.pop_counter_count, 1, "ability countered via PopStack");
    assert_eq!(
        w.life(1),
        37,
        "Seat 1 loses 3 life (ability did not resolve and TargetLki captured controller 1)"
    );
    assert_eq!(armed.disarm(), 0);
}

/// #1425 item 3a (CR 608.2h, 400.7): a resolving spell that exiles `ctx.self`
/// first still captures `TargetLki` when it subsequently destroys target 0.
#[test]
fn self_exiling_resolving_spell_still_captures_target_lki() {
    let text = format!(
        "LOAD r1, r0\nEXILE ctx.self\nDESTROY r0\nGET r2, r1, #{}\nLOSE_LIFE r2, #2\nRET",
        prop::CONTROLLER
    );
    let mut w = World::new(Book::new(&text, &ONE_OBJECT, false), 40);
    let armed = gx_alloc::check::arm();
    let bear = w.put_bf(BEAR, 1);
    let spell_card = w.put_in(SPELL_A, 0, zone::hand(0));

    let d0 = w.until_priority(0);
    let cast_i = w.find_cast(&d0, spell_card);
    let t0 = decision(w.apply(&d0, cast_i));
    let i0 = w.choose(&t0, OBJECT_BASE + u32::from(bear.slot));
    let p = decision(w.apply(&t0, i0));
    let _ = w.resolve(p);

    assert_eq!(w.zone_of(bear), zone::graveyard(1), "target destroyed");
    assert_eq!(w.zone_of(spell_card), zone::exile(4), "spell exiled itself");
    assert_eq!(
        w.life(1),
        38,
        "Seat 1 loses 2 life via TargetLki even after the resolving spell exiled itself"
    );
    assert_eq!(armed.disarm(), 0);
}

/// #1425 item 3b (CR 608.2h, 400.7): when a resolving stack copy leaves the
/// stack and frees its slot while its `Resolve` frame remains active, a second
/// targeted spell reusing that exact slot index must never leak its target into
/// the outer `Resolve` frame's LKI tail.
#[test]
fn reused_stack_copy_slot_does_not_leak_new_spell_targets_into_outer_tail() {
    // Spell A suspends immediately on CHOOSE_MAY so its Resolve frame stays live.
    let book = Book::new("CHOOSE_MAY r1, ctx.controller\nRET", &ONE_OBJECT, false)
        .with_spell_b("RET", &ONE_OBJECT);
    let mut w = World::new(book, 40);
    let armed = gx_alloc::check::arm();
    let bear_outer = w.put_bf(BEAR, 1);
    let bear_other = w.put_bf(BEAR, 2);
    let card_b = w.put_in(SPELL_B, 0, zone::hand(0));
    let card_a = w.put_in(SPELL_A, 0, zone::hand(0));

    // Cast Spell B targeting bear_other (stays on stack).
    let d0 = w.until_priority(0);
    let cast_b = w.find_cast(&d0, card_b);
    let tb = decision(w.apply(&d0, cast_b));
    let ib = w.choose(&tb, OBJECT_BASE + u32::from(bear_other.slot));
    let after_b = decision(w.apply(&tb, ib));
    let spell_b_stack = w.stack_top();

    // Cast Spell A targeting bear_outer on top of Spell B.
    let cast_a = w.find_cast(&after_b, card_a);
    let ta = decision(w.apply(&after_b, cast_a));
    let ia = w.choose(&ta, OBJECT_BASE + u32::from(bear_outer.slot));
    let after_a = decision(w.apply(&ta, ia));
    let spell_a_stack = w.stack_top();

    // Create a stack copy of Spell A at a free slot, above Spell A.
    let copy_slot = (0..w.g.slots.len())
        .find(|&i| zone::bit(&w.g.free, i))
        .expect("free slot") as u16;
    let copy_outer = w.with(|cx| {
        let b = cx.batch().unwrap();
        let ev = Event::new(K::CopyStack, b)
            .with_seat(0)
            .with_a(u32::from(copy_slot))
            .with_b(spell_a_stack.to_u32());
        cx.emit_with(&ev, &[]).unwrap()
    });
    assert_eq!(copy_outer.slot, copy_slot);

    // Pass all 4 seats so copy_outer starts resolving and suspends at CHOOSE_MAY.
    let mut d = after_a;
    for _ in 0..8 {
        if d.kind == DecisionKind::Choose {
            break;
        }
        d = decision(w.apply(&d, 0));
    }
    assert_eq!(
        d.kind,
        DecisionKind::Choose,
        "outer Resolve frame suspended"
    );

    let tail =
        w.g.regions()
            .target_lki_tail()
            .expect("outer Resolve frame has target LKI tail");
    assert_eq!(tail.obj, copy_outer.to_u32());
    assert_eq!(tail.n, 1);

    // Outer stack copy leaves the stack (Cause::Cease frees `copy_slot`).
    w.with(|cx| {
        let b = cx.batch().unwrap();
        let ev = Event::zone_move(
            b,
            copy_outer.to_u32(),
            pack_dest(zone::NONE, Pos::Top),
            Cause::Cease,
        );
        cx.emit_with(&ev, &[]).unwrap();
    });
    assert!(zone::bit(&w.g.free, usize::from(copy_slot)));

    // A second targeted spell copy (of Spell B, targeting bear_other) reuses `copy_slot`.
    let copy_new = w.with(|cx| {
        let b = cx.batch().unwrap();
        let ev = Event::new(K::CopyStack, b)
            .with_seat(0)
            .with_a(u32::from(copy_slot))
            .with_b(spell_b_stack.to_u32());
        cx.emit_with(&ev, &[]).unwrap()
    });
    assert_eq!(copy_new.slot, copy_slot);
    assert_ne!(copy_new.incarnation, copy_outer.incarnation);

    // Now move bear_other (the new spell's target, NOT the outer frame's target).
    let move_ev = Event::zone_move(
        0,
        bear_other.to_u32(),
        pack_dest(zone::exile(2), Pos::Top),
        Cause::Effect,
    );
    let mut pcx = PullCx::new(&w.book, &mut *w.x);
    act::act::<Full, Log, St>(
        &mut *w.g,
        &mut *w.d,
        &mut w.log,
        &mut pcx,
        &[move_ev],
        &[],
        &[],
    )
    .expect("exile bear_other");

    // Outer Resolve frame's LKI tail must stay all-zero (must not capture bear_other).
    let entry = &w.g.frames[tail.at..tail.at + Lki::SIZE];
    assert!(
        entry.iter().all(|&b| b == 0),
        "outer LKI tail leaked new spell's target: old={}",
        u32::from_le_bytes(entry[..4].try_into().unwrap())
    );
    assert_eq!(armed.disarm(), 0);
}
