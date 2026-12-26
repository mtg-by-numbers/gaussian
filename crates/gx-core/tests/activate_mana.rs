//! Activating abilities through `step` and `apply` (05 "Mana abilities",
//! "Flow"; CR 602.2, 605.1a, 605.3a, 605.3b, 601.2g, 117.3c; D17). Every
//! card in a library is one spell costing `{R}`; the tests put invented
//! permanents with one activated ability onto the battlefield. Every run is
//! armed: zero allocations.

gx_alloc::install!();

use gx_core::control::activate;
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Outcome, StepError, StoreRng, Topic, apply, step,
};
use gx_core::legal::{self, class, class_of};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, Spell, Timing, leg, mana_bit};
use gx_state::event::{EmitStore, Event, EventKind, mana, push_ability};
use gx_state::journal::{Capacity, FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static, layer};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

const SPELL: u16 = 7;
/// "Ember Stone": `{T}`: add `{R}`. A mana ability (605.1a).
const STONE: u16 = 2;
/// "Seeker Idol": `{T}`: add `{R}`, then draw a card. Its effect moves a
/// library card, so it is not a mana ability (605.1a since the pin).
const IDOL: u16 = 3;
/// "Ash Lens": `{R}`, `{T}`: add `{R}`, then draw a card. A stack ability
/// with a mana cost (602.2b).
const LENS: u16 = 4;
const LENS_ROUTINE: u16 = 22;
const STONE_ROUTINE: u16 = 20;
const IDOL_ROUTINE: u16 = 21;
const RED: u32 = mana::word(mana::key(0, 3, mana::GENERIC), 1);
const CONSTS: [u32; 1] = [RED];
/// "Ember Sieve": `{R}`: add `{G}`. A mana ability with a mana cost, no tap.
const SIEVE: u16 = 5;
/// "Moss Font": add `{G}`, no cost at all: always activatable.
const FONT: u16 = 6;
/// "Chime Bell": `{T}`: add `{R}`, activate only as an instant (CR 602.5e).
const BELL: u16 = 8;
const SIEVE_ROUTINE: u16 = 23;
const FONT_ROUTINE: u16 = 24;
const BELL_ROUTINE: u16 = 25;
const INSTANT_LEGS: [Leg; 1] = [Leg {
    kind: leg::INSTANT_ONLY,
    n: 0,
    filter: Filter::ANY,
}];
const GREEN: u32 = mana::word(mana::key(0, 4, mana::GENERIC), 1);
const GREEN_CONSTS: [u32; 1] = [GREEN];

struct Book {
    spell: [Op; 2],
    stone: [Op; 3],
    idol: [Op; 3],
}

impl Book {
    fn new() -> Self {
        let mut spell = [Op::ZERO; 2];
        assemble("RET", &mut spell).unwrap();
        let mut stone = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut stone).unwrap();
        let mut idol = [Op::ZERO; 3];
        assemble(
            "ADD_MANA ctx.controller, k0\nDRAW ctx.controller, #1\nRET",
            &mut idol,
        )
        .unwrap();
        Self { spell, stone, idol }
    }
    fn spell(&self) -> Spell<'_> {
        Spell {
            cost: [0, 0, 0, 1, 0, 0, 0, 0],
            additional: [0; 8],
            targets: &[],
            timing: Timing::Instant,
            ops: &self.spell,
            consts: &[],
            regs: 1,
            routine: SPELL,
            ..Spell::EMPTY
        }
    }
    fn ability_of(&self, card: u16) -> Option<Ability<'_>> {
        let (ops, routine, library): (&[Op], u16, bool) = match card {
            STONE => (&self.stone, STONE_ROUTINE, false),
            IDOL => (&self.idol, IDOL_ROUTINE, true),
            LENS => (&self.idol, LENS_ROUTINE, true),
            SIEVE => (&self.stone, SIEVE_ROUTINE, false),
            FONT => (&self.stone, FONT_ROUTINE, false),
            BELL => (&self.stone, BELL_ROUTINE, false),
            _ => return None,
        };
        let red = u8::from(card == LENS || card == SIEVE);
        let green = matches!(card, SIEVE | FONT);
        Some(Ability {
            any_player: false,
            cost: [0, 0, 0, red, 0, 0, 0, 0],
            tap: !green,
            mana: mana_bit(false, true, false, library),
            effect: Spell {
                ops,
                consts: if green { &GREEN_CONSTS } else { &CONSTS },
                routine,
                ..Spell::EMPTY
            },
            costs: if card == BELL { &INSTANT_LEGS } else { &[] },
            identity: 0,
            zone: 0,
        })
    }
}

impl Program for Book {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card == 1).then(|| self.spell())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == SPELL).then(|| self.spell())
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.ability_of(card).filter(|_| i == 0)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        match r {
            STONE_ROUTINE => self.ability_of(STONE),
            IDOL_ROUTINE => self.ability_of(IDOL),
            LENS_ROUTINE => self.ability_of(LENS),
            SIEVE_ROUTINE => self.ability_of(SIEVE),
            FONT_ROUTINE => self.ability_of(FONT),
            BELL_ROUTINE => self.ability_of(BELL),
            _ => None,
        }
    }
}

struct NoLog;
impl FullLog for NoLog {
    fn append(&mut self, _: &Event) {}
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

const DECK: [u16; 20] = [1; 20];

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    fn new(book: Book) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
        };
        w.g.set_rng(&Xoshiro256::from_seed(3));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            game::start(
                cx,
                &Setup {
                    decks: &decks,
                    life: 20,
                    format: 0,
                },
            )
            .unwrap();
        });
        w
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = NoLog;
        let mut cx =
            Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }
    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut NoLog, &mut env).unwrap()
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut NoLog, &mut env, d.tag, i)
            .unwrap()
    }
    fn code(&mut self, d: &Decision, i: u16) -> u32 {
        let posing = d.frame;
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
        })
    }
    fn pool_units(&self, seat: usize) -> u32 {
        (0..mana::CELLS)
            .map(|i| u32::from(mana::count(mana::cell(&self.g.seats[seat].mana_pool, i))))
            .sum()
    }
    fn stack_len(&self) -> usize {
        let z = &self.g.zones[zone::stack(4) as usize];
        z.len as usize
    }
    /// Answers entry 0 until a priority decision with more than a pass.
    fn until_action(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority && d.count > 1 {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("no action offered");
    }
    /// The index of the first code of class `cls` in decision `d`.
    fn find(&mut self, d: &Decision, cls: u8) -> Option<u16> {
        (0..d.count).find(|&i| class_of(self.code(d, i)) == cls)
    }
    fn hand(&self, seat: u8) -> usize {
        self.g.zone_slots(zone::hand(seat as usize)).len()
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

/// Puts one `card` onto the battlefield under each seat, slots 300 to 303,
/// before the first decision is posed.
fn world_with(card: u16) -> (World, [ObjRef; 4]) {
    let mut w = World::new(Book::new());
    let mut out = [ObjRef::NONE; 4];
    for (s, o) in out.iter_mut().enumerate() {
        *o = w.with(|cx| {
            let b = cx.batch().unwrap();
            let to = pack_dest(zone::battlefield(4), Pos::Bottom);
            let ev = Event::zone_move(b, 300 + s as u32, to, Cause::Create).with_b(u32::from(card));
            cx.emit_with(&ev, &[]).unwrap()
        });
        w.g.slots[o.slot as usize].set_controller(s as u8);
    }
    (w, out)
}

fn tapped(w: &World, o: ObjRef) -> bool {
    w.g.slots[o.slot as usize].status & status::TAPPED != 0
}

/// The 605.1a bit: a mana ability has no target, could add mana, is not a
/// loyalty ability, and moves no card to or from a library.
#[test]
fn the_mana_ability_bit_has_four_criteria() {
    assert!(mana_bit(false, true, false, false));
    assert!(!mana_bit(true, true, false, false), "a target");
    assert!(!mana_bit(false, false, false, false), "no mana");
    assert!(!mana_bit(false, true, true, false), "loyalty (606)");
    assert!(!mana_bit(false, true, false, true), "a library move");
}

/// A mana ability during payment (CR 601.2g, 605.3a, 605.3b): with an
/// empty pool and an untapped Ember Stone, the `{R}` spell is offered; the
/// mana window lists the stone and no `DONE` until it is tapped; the stone
/// never uses the stack and the spell is paid with its mana.
#[test]
fn a_mana_ability_runs_during_payment() {
    let (mut w, stones) = world_with(STONE);
    let armed = gx_alloc::check::arm();
    let d = w.until_action();
    let seat = d.seat;
    let stone = stones[seat as usize];
    let mana_at = w
        .find(&d, class::MANA)
        .expect("the stone with priority (605.3a)");
    assert_eq!(mana_at, 1, "canonical order: pass, mana, cast");
    let cast = w
        .find(&d, class::CAST)
        .expect("castable through the stone (601.2g)");
    let win = decision(w.apply(&d, cast));
    assert_eq!(win.kind, DecisionKind::Choose, "the mana window");
    assert_eq!(win.count, 1, "the stone only: the pool cannot pay yet");
    assert_eq!(class_of(w.code(&win, 0)), class::MANA);
    let p = decision(w.apply(&win, 0));
    assert_eq!((p.kind, p.seat), (DecisionKind::Priority, seat), "117.3c");
    assert!(tapped(&w, stone));
    assert_eq!(w.stack_len(), 1, "the spell only: the stone used no stack");
    assert_eq!(
        w.pool_units(seat as usize),
        0,
        "the red mana paid the spell"
    );
    assert_eq!(w.g.history[seat as usize][3], 1, "cast committed");
    assert_eq!(armed.disarm(), 0);
}

/// A mana ability with priority (CR 605.3a, 605.3b; D17): it resolves at
/// once, the holder keeps priority, and the pool holds its mana.
#[test]
fn a_mana_ability_with_priority_skips_the_stack() {
    let (mut w, stones) = world_with(STONE);
    let armed = gx_alloc::check::arm();
    let d = w.until_action();
    let seat = d.seat;
    let p = decision(w.apply(&d, 1));
    assert_eq!((p.kind, p.seat), (DecisionKind::Priority, seat));
    assert!(tapped(&w, stones[seat as usize]));
    assert_eq!(w.stack_len(), 0);
    assert_eq!(w.pool_units(seat as usize), 1);
    assert!(w.find(&p, class::MANA).is_none(), "the stone is tapped");
    assert_eq!(armed.disarm(), 0);
}

/// An ability that draws (moves a library card) is not a mana ability
/// (CR 605.1a): it is never in the mana window or the cast listing's
/// potential, it is offered with priority as `ACTIVATE` (602.2), and it
/// uses the stack: the activator gets priority with it on the stack, and
/// its mana and its draw happen only when it resolves (608.2).
#[test]
fn an_ability_that_draws_uses_the_stack() {
    let (mut w, idols) = world_with(IDOL);
    let armed = gx_alloc::check::arm();
    let d = w.until_action();
    let seat = d.seat;
    assert_eq!(d.count, 2, "pass and the idol: no mana ability, no cast");
    assert!(w.find(&d, class::MANA).is_none());
    assert!(
        w.find(&d, class::CAST).is_none(),
        "the idol is not mana potential"
    );
    let at = w.find(&d, class::ACTIVATE).unwrap();
    let hand = w.hand(seat);
    let p = decision(w.apply(&d, at));
    assert_eq!(
        (p.kind, p.seat),
        (DecisionKind::Priority, seat),
        "602.2b, 601.2i, 117.3c"
    );
    assert!(
        tapped(&w, idols[seat as usize]),
        "the tap cost paid (602.2b)"
    );
    assert_eq!(w.stack_len(), 1, "the ability is on the stack");
    assert_eq!(w.pool_units(seat as usize), 0, "no mana before it resolves");
    let mut o = Outcome::Decision(p);
    for _ in 0..4 {
        assert!(w.stack_len() == 1);
        o = w.apply(&decision(o), 0);
    }
    let _ = decision(o);
    assert_eq!(w.stack_len(), 0, "resolved and gone (608.2n)");
    assert_eq!(w.hand(seat), hand + 1, "it drew");
    assert_eq!(armed.disarm(), 0);
}

/// Every slot, every ability index, through the public `activatable` test:
/// the reference `activate::list` must equal, code for code (CR 602.2,
/// 605.3a). `list` walks only the battlefield's segment; this walks all S.
fn naive(
    cx: &mut Ctx<'_, '_, J, dyn FullLog, St, StoreRng>,
    seat: u8,
    cls: u8,
    out: &mut [u32],
) -> usize {
    use gx_core::control::activate::{MAX_ABILITIES, activatable, operand};
    let mut n = 0;
    for slot in 0..n4::S as u16 {
        for i in 0..MAX_ABILITIES {
            let mana = activatable(cx, seat, slot, i, true);
            let any = activatable(cx, seat, slot, i, false);
            let take = if cls == class::MANA {
                mana
            } else {
                any && !mana
            };
            if take && n < out.len() {
                out[n] = gx_core::legal::code(cls, operand(slot, i));
                n += 1;
            }
        }
    }
    n
}

#[test]
fn the_activation_list_walks_the_battlefield_in_slot_order() {
    let (mut w, stones) = world_with(STONE);
    // Idols for every seat at higher slots, then one stone stolen and one
    // tapped, so the controller, zone and `{T}` tests all bite.
    for s in 0..4u32 {
        let o = w.with(|cx| {
            let b = cx.batch().unwrap();
            let to = pack_dest(zone::battlefield(4), Pos::Top);
            let ev = Event::zone_move(b, 310 + s, to, Cause::Create).with_b(u32::from(IDOL));
            cx.emit_with(&ev, &[]).unwrap()
        });
        w.g.slots[o.slot as usize].set_controller(3 - s as u8);
    }
    w.g.slots[stones[0].slot as usize].set_controller(2);
    w.g.slots[stones[1].slot as usize].status |= status::TAPPED;
    let armed = gx_alloc::check::arm();
    let mut o = w.step();
    let mut checked = 0;
    for step in 0..200u16 {
        let d = decision(o);
        if d.kind == DecisionKind::Priority {
            for seat in 0..4u8 {
                for cls in [class::MANA, class::ACTIVATE] {
                    let (mut a, mut b) = ([0u32; 16], [0u32; 16]);
                    let (na, nb) = w.with(|cx| {
                        let mut sink = gx_core::legal::Sink::all(&mut a);
                        gx_core::control::activate::list(cx, seat, cls, &mut sink);
                        (sink.count() as usize, naive(cx, seat, cls, &mut b))
                    });
                    assert_eq!(
                        a[..na],
                        b[..nb],
                        "seat {seat} class {cls:#x} at step {step}"
                    );
                    checked += na;
                }
            }
        }
        o = w.apply(&d, step % d.count);
    }
    assert_eq!(armed.disarm(), 0);
    assert!(checked > 0, "some activation was listed");
}

/// CR 702.26b: a phased-out permanent is treated as though
/// it does not exist, so its mana ability is neither listed nor
/// activatable; phased in again, it is.
#[test]
fn activate_refuses_a_phased_out_source() {
    let (mut w, stones) = world_with(STONE);
    let armed = gx_alloc::check::arm();
    let d = w.until_action();
    let seat = d.seat;
    let stone = stones[seat as usize];
    w.g.slots[stone.slot as usize].status |= status::PHASED_OUT;
    let out = w.with(|cx| gx_core::control::activate::activatable(cx, seat, stone.slot, 0, false));
    let listed = {
        let mut s = gx_core::legal::Sink::nth(0);
        w.with(|cx| gx_core::control::activate::list(cx, seat, class::MANA, &mut s));
        s.count()
    };
    w.g.slots[stone.slot as usize].status &= !status::PHASED_OUT;
    let back = w.with(|cx| gx_core::control::activate::activatable(cx, seat, stone.slot, 0, false));
    assert_eq!(armed.disarm(), 0);
    assert_eq!((out, listed, back), (false, 0, true));
}

/// The first priority decision, every earlier decision answered with 0.
fn first_priority(w: &mut World) -> Decision {
    let mut o = w.step();
    for _ in 0..2000 {
        let d = decision(o);
        if d.kind == DecisionKind::Priority {
            return d;
        }
        o = w.apply(&d, 0);
    }
    panic!("no priority decision");
}

/// Answers priority decision `d` by activating `seat`'s lens with `{R}` in
/// its pool, as the priority frame's resume does, up to the mark (602.2a);
/// `tweak` then changes the store before the frame runs.
fn begin_lens(
    w: &mut World,
    d: &Decision,
    lens: ObjRef,
    tweak: impl FnOnce(&mut World),
) -> Outcome {
    let seat = d.seat;
    w.with(|cx| {
        let b = cx.batch().unwrap();
        let ev = Event::new(EventKind::AddMana, b)
            .with_seat(seat)
            .with_c(RED);
        cx.emit_with(&ev, &[]).unwrap();
        cx.answer(d.frame, 0).unwrap();
        activate::begin(cx, seat, lens.slot, 0).unwrap();
    });
    tweak(w);
    w.step()
}

fn open_marks(w: &mut World) -> usize {
    EmitStore::regions(&mut *w.g).mb.open_marks()
}

/// An activation found illegal after it began is rolled back by its own mark
/// (CR 602.2, 734.1; D6): the ability left the stack again (the 602.2a move
/// is undone), the frame is gone, no mark stays open, the cost was not paid
/// and the same seat gets the priority decision back. The pool loses its
/// mana after the mark opened (a store write the mark does not hold), so the
/// payment stage finds the cost unpayable.
#[test]
fn an_illegal_activation_rolls_back_to_its_mark() {
    let (mut w, lenses) = world_with(LENS);
    let armed = gx_alloc::check::arm();
    let d = first_priority(&mut w);
    let seat = d.seat;
    let lens = lenses[seat as usize];
    let o = begin_lens(&mut w, &d, lens, |w| {
        w.g.seats[seat as usize].mana_pool = [0; 64];
    });
    let p = decision(o);
    assert_eq!((p.kind, p.seat), (DecisionKind::Priority, seat));
    assert_eq!(
        w.stack_len(),
        0,
        "the ability left the stack (602.2a undone)"
    );
    assert!(!tapped(&w, lens), "the tap cost was not paid");
    assert_eq!(open_marks(&mut w), 0, "the activation's mark closed");
    assert_eq!(armed.disarm(), 0);
}

/// Gives `lens` a type it chose as it entered, and a copy effect that gives it
/// its abilities now, so the choice is unlinked (CR 607.5a).
fn unlink(w: &mut World, lens: ObjRef) {
    w.with(|cx| {
        let b = cx.batch().unwrap();
        let ev = Event::new(EventKind::LinkSet, b)
            .with_a(lens.to_u32())
            .with_b(u32::from(gx_core::marks::link::CHOSEN_TYPE) | 1 << 16);
        cx.emit_with(&ev, &[]).unwrap();
    });
    w.g.ce[0] = CeRecord {
        src: lens.to_u32(),
        scope: lens.to_u32(),
        layer: layer::L1A,
        routine: 0x7000,
        ..CeRecord::ZERO
    };
    w.g.ce_free[0] &= !1;
}

/// How many live link rows say an ability was made with no choice.
fn unlinked_marks(w: &World) -> usize {
    gx_core::marks::used_rows(&w.g.links_free, w.g.links.len())
        .filter(|&i| w.g.links[i].link == gx_core::marks::link::MADE_UNLINKED)
        .count()
}

/// The mark on an ability made with no choice (CR 607.5a) is written with the
/// ability and undone with it: an activation that completes leaves one, on the
/// stack object, and one rolled back to its mark (CR 602.2, 734.1) leaves none.
/// A source that is no copy writes none.
#[test]
fn the_mark_of_an_ability_with_no_choice_is_undone_with_it() {
    for (copy, legal, want) in [(true, true, 1), (true, false, 0), (false, true, 0)] {
        let (mut w, lenses) = world_with(LENS);
        let d = first_priority(&mut w);
        let seat = d.seat as usize;
        let lens = lenses[seat];
        unlink(&mut w, lens);
        if !copy {
            w.g.ce_free[0] |= 1;
        }
        let used = gx_core::marks::used_rows(&w.g.links_free, w.g.links.len()).count();
        begin_lens(&mut w, &d, lens, |w| {
            if !legal {
                w.g.seats[seat].mana_pool = [0; 64];
            }
        });
        assert_eq!(w.stack_len(), usize::from(legal), "copy {copy}");
        assert_eq!(unlinked_marks(&w), want, "copy {copy}, legal {legal}");
        let now = gx_core::marks::used_rows(&w.g.links_free, w.g.links.len()).count();
        assert_eq!(now, used + want, "no other row is left");
        if want == 1 {
            let top = *w.g.zone_slots(zone::stack(4)).first().expect("the ability");
            let rec =
                w.g.links
                    .iter()
                    .find(|r| r.link == gx_core::marks::link::MADE_UNLINKED);
            assert_eq!(ObjRef::from_u32(rec.expect("the mark").owner).slot, top);
        }
    }
}

/// A links pool with no free row does not lose that mark without a word: the
/// activation stops at a counted stall that names the pool.
#[test]
fn a_full_links_pool_stalls_an_ability_with_no_choice() {
    let (mut w, lenses) = world_with(LENS);
    let d = first_priority(&mut w);
    let lens = lenses[d.seat as usize];
    unlink(&mut w, lens);
    for i in 1..w.g.links.len() {
        let mut row = w.g.links[0];
        row.link = 0x100 + i as u16;
        w.g.links[i] = row;
    }
    w.g.links_free.fill(0);
    let seat = d.seat;
    w.with(|cx| {
        let b = cx.batch().unwrap();
        let ev = Event::new(EventKind::AddMana, b)
            .with_seat(seat)
            .with_c(RED);
        cx.emit_with(&ev, &[]).unwrap();
        cx.answer(d.frame, 0).unwrap();
        activate::begin(cx, seat, lens.slot, 0).unwrap();
    });
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &w.book, &mut *w.x);
    let r = step::<J, dyn FullLog, St, StoreRng>(&mut w.g, &mut w.d, &mut NoLog, &mut env);
    let Err(StepError::Stall(c)) = r else {
        panic!("not a stall: {r:?}");
    };
    assert_eq!(c.what, Capacity::Links);
}

/// The same activation with nothing changed pays `{R}` and `{T}` and puts an
/// object on the stack whose `cast_flags` say it is an activated ability
/// (CR 602.2, 603.3), so its resolution skips the
/// triggered-only intervening-"if" recheck: it resolves and draws.
#[test]
fn an_activated_ability_is_flagged_on_the_stack() {
    let (mut w, lenses) = world_with(LENS);
    let armed = gx_alloc::check::arm();
    let d = first_priority(&mut w);
    let seat = d.seat;
    let lens = lenses[seat as usize];
    let hand = w.hand(seat);
    let p = decision(begin_lens(&mut w, &d, lens, |_| {}));
    assert_eq!((p.kind, p.seat), (DecisionKind::Priority, seat), "601.2i");
    assert!(tapped(&w, lens), "602.2b: the tap paid");
    assert_eq!(w.pool_units(seat as usize), 0, "602.2b: the red paid");
    assert_eq!(open_marks(&mut w), 0, "601.2i: the mark closed");
    let top = *w.g.zone_slots(zone::stack(4)).first().expect("the ability");
    let flags = w.g.slots[top as usize].cast_flags;
    assert_ne!(flags & push_ability::ACTIVATED, 0, "an activated ability");
    let mut o = Outcome::Decision(p);
    for _ in 0..4 {
        o = w.apply(&decision(o), 0);
    }
    let _ = decision(o);
    assert_eq!(w.stack_len(), 0, "resolved (608.2n)");
    assert_eq!(
        w.hand(seat),
        hand + 1,
        "it drew: no trigger recheck stopped it"
    );
    assert_eq!(armed.disarm(), 0);
}

/// A posed decision names its choice and hands back the list `step` filled
/// (04 "Decisions"): the cast's mana window is `Topic::Mana`, priority is
/// `Topic::Plain`, and `legal::posed` returns, without listing, the codes
/// `legal::nth` lists one by one; once answered, the list is no longer the
/// pending decision's and `posed` refuses it.
#[test]
fn a_posed_decision_names_its_topic_and_lends_its_list() {
    let (mut w, _) = world_with(STONE);
    let armed = gx_alloc::check::arm();
    let d = w.until_action();
    assert_eq!(d.topic, Topic::Plain);
    let mut listed = [0u32; 16];
    for i in 0..d.count {
        listed[i as usize] = w.code(&d, i);
    }
    assert_eq!(
        legal::posed(&*w.x, &*w.g, &d),
        Some(&listed[..d.count as usize])
    );
    let cast = w.find(&d, class::CAST).unwrap();
    let win = decision(w.apply(&d, cast));
    assert_eq!((win.kind, win.topic), (DecisionKind::Choose, Topic::Mana));
    let code = w.code(&win, 0);
    assert_eq!(legal::posed(&*w.x, &*w.g, &win), Some(&[code][..]));
    let _ = w.apply(&win, 0);
    assert_eq!(legal::posed(&*w.x, &*w.g, &win), None, "answered: stale");
    assert_eq!(armed.disarm(), 0);
}

/// The window's code for `slot`'s mana ability, if listed.
fn mana_code(w: &mut World, d: &Decision, slot: u16) -> Option<u16> {
    (0..d.count).find(|&i| {
        let c = w.code(d, i);
        class_of(c) == class::MANA && activate::split(legal::arg_of(c)).0 == slot
    })
}

/// No dead end in the mana window (CR 601.2g, 601.2h, 734.1; 05 "no dead
/// end"): the stone's `{R}` would be lost to the sieve, so the window does not
/// list that. The stone is tapped by something else in the middle of the
/// payment: only a cost-free font that makes `{G}` is left, so the pool can never
/// pay the `{R}` spell. The window offers `DONE` `ABANDON`, which abandons the cast:
/// the stone untaps, the spell is back in hand and the caster has priority.
#[test]
fn a_mana_window_that_cannot_pay_offers_to_abandon() {
    let (mut w, stones) = world_with(STONE);
    let mut extra = [ObjRef::NONE; 2];
    for (k, card) in [SIEVE, FONT].into_iter().enumerate() {
        for s in 0..4u8 {
            let o = w.with(|cx| {
                let b = cx.batch().unwrap();
                let to = pack_dest(zone::battlefield(4), Pos::Bottom);
                let slot = 310 + 4 * k as u32 + u32::from(s);
                let ev = Event::zone_move(b, slot, to, Cause::Create).with_b(u32::from(card));
                cx.emit_with(&ev, &[]).unwrap()
            });
            w.g.slots[o.slot as usize].set_controller(s);
            if s == 0 {
                extra[k] = o;
            }
        }
    }
    let armed = gx_alloc::check::arm();
    let mut d = w.until_action();
    while d.seat != 0 {
        d = decision(w.apply(&d, 0));
        while d.kind != DecisionKind::Priority || d.count < 2 {
            d = decision(w.apply(&d, 0));
        }
    }
    let hand = w.hand(0);
    let cast = w.find(&d, class::CAST).expect("castable through the stone");
    let win = decision(w.apply(&d, cast));
    assert!(mana_code(&mut w, &win, stones[0].slot).is_some(), "the stone");
    assert!(
        mana_code(&mut w, &win, extra[0].slot).is_none(),
        "the sieve takes the {{R}} that is due"
    );
    w.with(|cx| {
        let b = cx.batch().unwrap();
        cx.emit_with(&Event::tap(b, stones[0].to_u32()), &[])
            .unwrap();
    });
    w.g.control.flags &= !gx_state::event::emit::DECISION_PENDING;
    legal::clear_tag(&mut w.x.legal_tag);
    let win = decision(w.step());
    assert_eq!(win.kind, DecisionKind::Choose, "the window again");
    let pass = (0..win.count)
        .find(|&i| w.code(&win, i) == legal::code(class::DONE, gx_core::control::cast::ABANDON))
        .expect("a way out of the window");
    let p = decision(w.apply(&win, pass));
    assert_eq!((p.kind, p.seat), (DecisionKind::Priority, 0));
    assert_eq!(w.stack_len(), 0);
    assert_eq!(w.hand(0), hand);
    assert!(!tapped(&w, stones[0]), "the cast rolled back");
    assert_eq!(armed.disarm(), 0);
}

/// An instant-only mana ability (`leg::INSTANT_ONLY`, CR 602.5e) is offered
/// at priority and resolves without the stack, but is excluded from payment
/// windows (CR 605.3a) and from potential mana while paying.
#[test]
fn an_instant_only_mana_ability_skips_the_payment_window() {
    let (mut w, stones) = world_with(STONE);
    let mut bells = [ObjRef::NONE; 4];
    for s in 0..4u8 {
        let o = w.with(|cx| {
            let b = cx.batch().unwrap();
            let to = pack_dest(zone::battlefield(4), Pos::Bottom);
            let ev =
                Event::zone_move(b, 320 + u32::from(s), to, Cause::Create).with_b(u32::from(BELL));
            cx.emit_with(&ev, &[]).unwrap()
        });
        w.g.slots[o.slot as usize].set_controller(s);
        bells[usize::from(s)] = o;
    }
    let armed = gx_alloc::check::arm();
    let d = w.until_action();
    let seat = usize::from(d.seat);
    assert!(mana_code(&mut w, &d, bells[seat].slot).is_some());
    let cast = w.find(&d, class::CAST).expect("castable via stone");
    let win = decision(w.apply(&d, cast));
    assert_eq!((win.kind, win.topic), (DecisionKind::Choose, Topic::Mana));
    assert!(mana_code(&mut w, &win, bells[seat].slot).is_none());
    let pay_stone = mana_code(&mut w, &win, stones[seat].slot).expect("plain stone");
    let p = decision(w.apply(&win, pay_stone));
    assert_eq!((p.kind, p.seat), (DecisionKind::Priority, d.seat));
    assert_eq!(w.stack_len(), 1);
    assert!(!tapped(&w, bells[seat]));
    let act_bell = mana_code(&mut w, &p, bells[seat].slot).expect("bell at priority");
    let p2 = decision(w.apply(&p, act_bell));
    assert_eq!((p2.kind, p2.seat), (DecisionKind::Priority, d.seat));
    assert!(tapped(&w, bells[seat]));
    assert_eq!(w.stack_len(), 1, "mana ability skips the stack");
    assert_eq!(armed.disarm(), 0);
}
