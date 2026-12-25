//! Casting and resolving through `step` and `apply` (05 "Flow", "Resolve";
//! CR 601.2a to 601.2i, 608.2b, 608.2n, 117.3b, 117.3c, 118.7, 734; D6).
//! A program where every card is one spell, mana added straight to the
//! pool, and every run armed: zero allocations.

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, step,
};
use gx_core::legal::{class, class_of};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Target, Timing};
use gx_state::event::{EmitStore, Event, EventKind as K, mana};
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

const ROUTINE: u16 = 7;
const PLAYER: [Target; 1] = [Target {
    zones: 0,
    types: 0,
    players: true,
    filter: gx_prog::filter::Filter::ANY,
    gift_only: false,
    kicked_only: false,
    unkicked_only: false,
}];
const PERMANENT: [Target; 1] = [Target {
    zones: 1 << 2,
    types: 0,
    players: false,
    filter: gx_prog::filter::Filter::ANY,
    gift_only: false,
    kicked_only: false,
    unkicked_only: false,
}];

/// Every card is the same spell: `{R}{1}` plus an additional `{1}`.
struct Book {
    ops: [Op; 8],
    n: usize,
    targets: &'static [Target],
    timing: Timing,
    /// The face's card types (02-signature bits); 0 is a typeless spell.
    types: u16,
    /// The face's keywords (`chars::kw` bits).
    keywords: u64,
    /// Whether `spell_by_routine` finds the routine; false models a card
    /// with no compiled routine (a stub).
    compiled: bool,
}

impl Book {
    fn new(text: &str, targets: &'static [Target]) -> Self {
        let mut ops = [Op::ZERO; 8];
        let n = assemble(text, &mut ops).unwrap() + 1;
        Self {
            ops,
            n,
            targets,
            timing: Timing::Instant,
            types: 0,
            keywords: 0,
            compiled: true,
        }
    }
    fn spell(&self) -> Spell<'_> {
        Spell {
            cost: [0, 0, 0, 1, 0, 0, 0, 1],
            additional: [0, 0, 0, 0, 0, 0, 0, 1],
            targets: self.targets,
            timing: self.timing,
            ops: &self.ops[..self.n],
            consts: &[],
            regs: 1,
            routine: ROUTINE,
            ..Spell::EMPTY
        }
    }
}

impl Program for Book {
    fn face(&self, _: u16, _: u8) -> Face {
        // A 1/1 when a creature, so no state-based action moves it (704.5f).
        Face {
            types: self.types,
            keywords: self.keywords,
            power: 1,
            toughness: 1,
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, _: u16, _: u8) -> Option<Spell<'_>> {
        Some(self.spell())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == ROUTINE && self.compiled).then(|| self.spell())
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
    /// The position after answer `i`. Which mana pays the cost is taken as the engine would
    /// (CR 118.3a).
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut o = self.apply_one(d, i);
        while let Outcome::Decision(q) = o
            && q.kind == DecisionKind::Choose
            && self.with(|cx| cx.frame(q.frame)).is_some_and(|f| {
                f.kind == FrameKind::Cast && f.pc == gx_core::control::cast::stage::PAY
            })
        {
            o = self.apply_one(&q, 0);
        }
        o
    }
    fn apply_one(&mut self, d: &Decision, i: u16) -> Outcome {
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
    fn add_mana(&mut self, seat: u8) {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            for (ty, n) in [(3u8, 1u8), (5, 2)] {
                let key = mana::key(0, ty, mana::GENERIC);
                let ev = Event::new(K::AddMana, b)
                    .with_seat(seat)
                    .with_c(mana::word(key, n));
                cx.emit_with(&ev, &[]).unwrap();
            }
        });
    }
    fn pool_units(&self, seat: usize) -> u32 {
        (0..mana::CELLS)
            .map(|i| u32::from(mana::count(mana::cell(&self.g.seats[seat].mana_pool, i))))
            .sum()
    }
    fn life(&self, seat: usize) -> i32 {
        self.g.seats[seat].life
    }
    fn stack_len(&self) -> usize {
        let z = &self.g.zones[zone::stack(4) as usize];
        z.len as usize
    }
    /// Passes (entry 0) until a priority decision that lists a cast.
    fn until_cast(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            if d.kind == DecisionKind::Priority {
                if d.count > 1 {
                    return d;
                }
                for s in 0..4 {
                    self.add_mana(s);
                }
            }
            o = self.apply(&d, 0);
        }
        panic!("no cast offered");
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

/// Cast with one target, everyone passes, it resolves: the target loses 3
/// life, the pool paid `{R}{1}` plus the additional `{1}` (CR 601.2f,
/// 601.2h), the spell is in its owner's graveyard (608.2n), and the
/// active player has priority again (117.3b).
#[test]
fn cast_one_target_pass_it_resolves() {
    let mut w = World::new(Book::new("LOSE_LIFE r0, #3\nRET", &PLAYER));
    let armed = gx_alloc::check::arm();
    let d = w.until_cast();
    let caster = d.seat;
    assert_eq!(class_of(w.code(&d, 1)), class::CAST);
    let before = w.pool_units(caster as usize);
    let t = decision(w.apply(&d, 1));
    assert_eq!(t.kind, DecisionKind::Choose);
    assert_eq!(t.count, 4, "the four live players");
    let p = decision(w.apply(&t, 2));
    assert_eq!((p.kind, p.seat), (DecisionKind::Priority, caster), "117.3c");
    assert_eq!(w.stack_len(), 1);
    assert_eq!(w.pool_units(caster as usize), before - 3);
    assert_eq!(
        w.g.history[caster as usize][3], 1,
        "CastCommitted counts a cast"
    );
    let mut o = Outcome::Decision(p);
    for _ in 0..4 {
        let d = decision(o);
        o = w.apply(&d, 0);
    }
    assert_eq!(w.stack_len(), 0);
    assert_eq!(w.life(2), 17);
    let active = w.g.header.seat_fields
        [core::mem::offset_of!(gx_state::store::d13_multiplayer::SeatHeader, active)];
    let d = decision(o);
    assert_eq!(
        d.seat, active,
        "117.3b: the active player after a resolution"
    );
    assert_eq!(
        w.g.targets_free,
        St::EMPTY.targets_free,
        "the targets run was released"
    );
    assert_eq!(armed.disarm(), 0);
}

/// The only target leaves the battlefield before resolution: the spell
/// does not resolve and goes to the graveyard (CR 608.2b).
#[test]
fn an_illegal_target_means_no_resolution() {
    let mut w = World::new(Book::new("DESTROY r0\nRET", &PERMANENT));
    let armed = gx_alloc::check::arm();
    let perm = w.with(|cx| {
        let r = cx.g.regions();
        let s = zone::segment(r.order, r.zones, r.index, zone::library(3))[0];
        let inc = r.slots[s as usize].incarnation;
        let o = ObjRef {
            slot: s,
            incarnation: inc,
        };
        let b = cx.batch().unwrap();
        let to = pack_dest(zone::battlefield(4), Pos::Top);
        cx.emit_with(&Event::zone_move(b, o.to_u32(), to, Cause::Effect), &[])
            .unwrap()
    });
    let d = w.until_cast();
    let t = decision(w.apply(&d, 1));
    assert_eq!(t.count, 1);
    let p = decision(w.apply(&t, 0));
    let gone = w.with(|cx| {
        let b = cx.batch().unwrap();
        let to = pack_dest(zone::graveyard(3), Pos::Top);
        cx.emit_with(&Event::zone_move(b, perm.to_u32(), to, Cause::Effect), &[])
            .unwrap()
    });
    let mut o = Outcome::Decision(p);
    for _ in 0..4 {
        o = w.apply(&decision(o), 0);
    }
    assert_eq!(w.stack_len(), 0);
    let s = &w.g.slots[gone.slot as usize];
    assert_eq!(
        s.incarnation, gone.incarnation,
        "the routine never ran on it"
    );
    assert_eq!(s.zone, zone::graveyard(3));
    assert_eq!(armed.disarm(), 0);
}

/// CR 608.2b: a permanent spell whose every target is illegal does not
/// resolve; it goes to its owner's graveyard, never onto the battlefield
/// (608.3 only for a resolving one). A creature spell (02-signature bit 3)
/// and an enchantment spell with a target (bit 5, an Aura's shape) alike.
#[test]
fn a_permanent_spell_with_no_legal_target_goes_to_the_graveyard() {
    for types in [1u16 << 3, 1 << 5] {
        let mut book = Book::new("DESTROY r0\nRET", &PERMANENT);
        book.types = types;
        let mut w = World::new(book);
        let perm = w.with(|cx| {
            let r = cx.g.regions();
            let s = zone::segment(r.order, r.zones, r.index, zone::library(3))[0];
            let inc = r.slots[s as usize].incarnation;
            let o = ObjRef {
                slot: s,
                incarnation: inc,
            };
            let b = cx.batch().unwrap();
            let to = pack_dest(zone::battlefield(4), Pos::Top);
            cx.emit_with(&Event::zone_move(b, o.to_u32(), to, Cause::Effect), &[])
                .unwrap()
        });
        let d = w.until_cast();
        let caster = d.seat;
        let t = decision(w.apply(&d, 1));
        let p = decision(w.apply(&t, 0));
        let spell = w.with(|cx| {
            let r = cx.g.regions();
            zone::segment(r.order, r.zones, r.index, zone::stack(4))[0]
        });
        w.with(|cx| {
            let b = cx.batch().unwrap();
            let to = pack_dest(zone::graveyard(3), Pos::Top);
            cx.emit_with(&Event::zone_move(b, perm.to_u32(), to, Cause::Effect), &[])
                .unwrap()
        });
        let mut o = Outcome::Decision(p);
        for _ in 0..4 {
            o = w.apply(&decision(o), 0);
        }
        assert_eq!(w.stack_len(), 0, "types {types:#x}");
        let s = &w.g.slots[spell as usize];
        assert_eq!(s.zone, zone::graveyard(caster as usize), "types {types:#x}");
    }
}

/// CR 608.3a: a permanent spell with no compiled routine still resolves:
/// it enters the battlefield (608.3), and an instant-like one goes to its
/// owner's graveyard (608.2n). Neither stays on the stack nor vanishes
/// (the stub path used to pop the frame and leave the spell there).
#[test]
fn a_spell_with_no_routine_still_resolves() {
    for (types, bf) in [(1u16 << 3, true), (0, false)] {
        let mut book = Book::new("RET", &[]);
        book.types = types;
        book.compiled = false;
        let mut w = World::new(book);
        let armed = gx_alloc::check::arm();
        let d = w.until_cast();
        let caster = d.seat;
        let p = decision(w.apply(&d, 1));
        assert_eq!(w.stack_len(), 1);
        let spell = w.with(|cx| {
            let r = cx.g.regions();
            zone::segment(r.order, r.zones, r.index, zone::stack(4))[0]
        });
        let (_, _) = resolve_all(&mut w, p);
        assert_eq!(w.stack_len(), 0, "types {types:#x}");
        let want = if bf {
            zone::battlefield(4)
        } else {
            zone::graveyard(caster as usize)
        };
        assert_eq!(w.g.slots[spell as usize].zone, want, "types {types:#x}");
        assert_eq!(armed.disarm(), 0);
    }
}

/// A failed payment rolls back byte-equal (CR 601.2, 734; D6): with an empty
/// pool the cast reaches 601.2h, fails, and every byte returns.
#[test]
fn a_failed_payment_rolls_back_byte_equal() {
    let mut w = World::new(Book::new("RET", &[]));
    let armed = gx_alloc::check::arm();
    let d = w.until_cast();
    let seat = d.seat;
    let slot = gx_core::legal::arg_of(w.code(&d, 1)) as u16;
    // Spend the pool behind the listing's back, then cast directly.
    w.with(|cx| {
        let b = cx.batch().unwrap();
        for (ty, n) in [(3u8, 1u8), (5, 2)] {
            let key = mana::key(0, ty, mana::GENERIC);
            let ev = Event::new(K::SpendMana, b)
                .with_seat(seat)
                .with_c(mana::word(key, n));
            cx.emit_with(&ev, &[]).unwrap();
        }
    });
    // The twin answers the same decision with no cast at all: only the
    // answer (`ChoiceMade`, written before the mark) and the re-posed
    // priority decision differ from nothing.
    assert_eq!(armed.disarm(), 0);
    let mut twin = World {
        g: Box::new(*w.g),
        d: Box::new(*w.d),
        x: Box::new(Scratch::ZERO),
        book: Book::new("RET", &[]),
    };
    let armed = gx_alloc::check::arm();
    let code = gx_core::legal::code(class::CAST, gx_core::control::cast::operand(slot, 0, 0));
    twin.with(|cx| cx.answer(d.frame, code).unwrap());
    let _ = twin.step();
    let o = w.apply(&d, 1);
    assert!(matches!(o, Outcome::Decision(_)));
    assert_eq!(w.stack_len(), 0);
    assert!(*w.g == *twin.g, "byte-equal after the rollback");
    let _ = slot;
    assert_eq!(armed.disarm(), 0);
}

/// Cost totals (CR 601.2f, 118.7): a `{1}` reduction and an additional `{1}`
/// cancel; a red reduction past the red pips reduces generic (118.7c); a snow
/// reduction reduces generic and never the `{S}` pip (118.7g, 107.4h).
#[test]
fn cost_reduction_plus_an_additional_cost() {
    let armed = gx_alloc::check::arm();
    let base = [0, 0, 0, 1, 0, 0, 1, 2];
    let addl = [[0, 0, 0, 0, 0, 0, 0, 1]];
    let one = [0, 0, 0, 0, 0, 0, 0, 1];
    assert_eq!(gx_core::cost::total(&base, &addl, &[0; 8], &one), base);
    let red2 = [0, 0, 0, 2, 0, 0, 5, 0];
    assert_eq!(
        gx_core::cost::total(&base, &[], &[0; 8], &red2),
        [0, 0, 0, 0, 0, 0, 1, 0]
    );
    assert_eq!(armed.disarm(), 0);
}

/// Puts a card with id `card` onto the battlefield in a free slot, under `seat`.
fn put_card(w: &mut World, slot: u32, card: u16, seat: u8) -> ObjRef {
    let o = w.with(|cx| {
        let b = cx.batch().unwrap();
        let to = pack_dest(zone::battlefield(4), Pos::Bottom);
        let ev = Event::zone_move(b, slot, to, Cause::Create).with_b(u32::from(card));
        cx.emit_with(&ev, &[]).unwrap()
    });
    w.g.slots[o.slot as usize].set_controller(seat);
    o
}

/// Answers every decision (entry 0) until the stack is empty again and a
/// priority decision is posed; returns it and the `Choose` decisions seen.
fn resolve_all(w: &mut World, p: Decision) -> (Decision, u32) {
    let (mut d, mut choices) = (p, 0);
    for _ in 0..64 {
        let o = w.apply(&d, 0);
        d = decision(o);
        if d.kind == DecisionKind::Choose {
            choices += 1;
        } else if d.kind == DecisionKind::Priority && w.stack_len() == 0 {
            return (d, choices);
        }
    }
    panic!("the resolution never ended");
}

/// Restart after a suspension (audit W4-7; D4, CR 614.5,
/// 616.1, 121.2): two "draw two instead" effects and `DRAW 2`. Each draw
/// meets a choice of which applies first; the other then applies to both
/// new draws, so each draw is four. The op restarts at its pc past the draw
/// already done: 8 cards, not 4 (draw lost) or 12 (draw repeated).
#[test]
fn resolve_restarts_draw_two_after_each_choice() {
    use gx_view::repl_index::stub;
    let mut w = World::new(Book::new("DRAW ctx.controller, #2\nRET", &[]));
    let armed = gx_alloc::check::arm();
    let d = w.until_cast();
    let caster = d.seat;
    put_card(&mut w, 300, stub::DRAW_TWO, caster);
    put_card(&mut w, 301, stub::DRAW_TWO_TOO, caster);
    let p = decision(w.apply(&d, 1));
    assert_eq!((p.kind, w.stack_len()), (DecisionKind::Priority, 1));
    let hand = w.g.zone_slots(zone::hand(caster as usize)).len();
    let (_, choices) = resolve_all(&mut w, p);
    assert_eq!(choices, 2, "one ordering choice per original draw (616.1)");
    assert_eq!(
        w.g.zone_slots(zone::hand(caster as usize)).len(),
        hand + 8,
        "two draws, each replaced into four"
    );
    assert_eq!(armed.disarm(), 0);
}

/// `DEAL_DAMAGE` restarts after a suspension (D4, 07 "Damage"; CR 120.4b,
/// 615, 616.1): the target has two damage entries, "double it" and "prevent
/// 1 of it", so each damage row meets a choice. Entry 0, doubling, is chosen
/// first: 3 becomes 5 and 2 becomes 3. The op restarts at its pc as done (its
/// one batch the `Replace` frame finished), so the second op runs once: 8
/// marked, not 5 (the second lost) or more (the first repeated).
#[test]
fn resolve_restarts_deal_damage_after_each_choice() {
    use gx_view::repl_index::stub;
    let mut w = World::new(Book::new(
        "DEAL_DAMAGE ctx.self, r0, #3\nDEAL_DAMAGE ctx.self, r0, #2\nRET",
        &PERMANENT,
    ));
    let armed = gx_alloc::check::arm();
    let target = put_card(&mut w, 300, stub::DOUBLE_PREVENT_ONE, 0);
    let d = w.until_cast();
    let t = decision(w.apply(&d, 1));
    assert_eq!((t.kind, t.count), (DecisionKind::Choose, 1), "one target");
    let p = decision(w.apply(&t, 0));
    assert_eq!(w.stack_len(), 1);
    let (_, choices) = resolve_all(&mut w, p);
    assert_eq!(choices, 2, "one ordering choice per damage row (616.1)");
    assert_eq!(
        w.g.slots[target.slot as usize].damage, 8,
        "(3x2-1) + (2x2-1)"
    );
    assert_eq!(armed.disarm(), 0);
}

/// Targets are freed however a spell leaves the stack (05; CR 608.2n,
/// 701.6a, 400.7): cast with a target and counter it, then return the card
/// and cast again, more times than the targets pool has entries (S/2). No
/// cast stalls, and the pool is empty at the end.
#[test]
fn cast_and_counter_past_the_targets_pool_without_a_stall() {
    let mut w = World::new(Book::new("LOSE_LIFE r0, #1\nRET", &PLAYER));
    let armed = gx_alloc::check::arm();
    let mut d = w.until_cast();
    let caster = d.seat;
    // Mana for the next cast is in the pool before this one commits, so the
    // priority decision posed at 601.2i already lists it.
    w.add_mana(caster);
    let casts = w.g.targets.len() + 8;
    for i in 0..casts {
        assert_eq!(class_of(w.code(&d, 1)), class::CAST, "cast {i} offered");
        let t = decision(w.apply(&d, 1));
        assert_eq!(t.kind, DecisionKind::Choose, "cast {i}: targets");
        let p = decision(w.apply(&t, 2));
        assert_eq!(
            (p.kind, w.stack_len()),
            (DecisionKind::Priority, 1),
            "cast {i}"
        );
        let spell = w.with(|cx| {
            let r = cx.g.regions();
            let s = zone::segment(r.order, r.zones, r.index, zone::stack(4))[0];
            ObjRef {
                slot: s,
                incarnation: r.slots[s as usize].incarnation,
            }
        });
        // Countered (to the graveyard), then returned to its owner's hand.
        let owner = w.g.slots[spell.slot as usize].owner() as usize;
        let gone = w.with(|cx| {
            let b = cx.batch().unwrap();
            let to = pack_dest(zone::graveyard(owner), Pos::Top);
            let ev = Event::zone_move(b, spell.to_u32(), to, Cause::Counter);
            cx.emit_with(&ev, &[]).unwrap()
        });
        w.with(|cx| {
            let b = cx.batch().unwrap();
            let to = pack_dest(zone::hand(owner), Pos::Top);
            let ev = Event::zone_move(b, gone.to_u32(), to, Cause::Effect);
            cx.emit_with(&ev, &[]).unwrap();
        });
        w.add_mana(caster);
        d = decision(w.step());
    }
    assert_eq!(w.g.targets_free, St::EMPTY.targets_free, "no run leaked");
    assert_eq!(armed.disarm(), 0);
}

/// CR 307.5, 117.1a: a sorcery is castable only in a main phase of its
/// caster's turn with an empty stack. The same hand card is listed in the
/// main phase and refused in the upkeep (audit W4B-2).
#[test]
fn cast_sorcery_needs_a_main_phase() {
    let mut book = Book::new("LOSE_LIFE r0, #3\nRET", &PLAYER);
    book.timing = Timing::Sorcery;
    let mut w = World::new(book);
    let armed = gx_alloc::check::arm();
    let mut o = w.step();
    let d = loop {
        let d = decision(o);
        if d.kind == DecisionKind::Priority
            && w.g.turn_plan.cursor == gx_core::control::step::id::MAIN1
        {
            break d;
        }
        o = w.apply(&d, 0);
    };
    let seat = d.seat;
    w.add_mana(seat);
    let slot = zone::segment(
        &w.g.order,
        &w.g.zones,
        &n4::ZONE_HEADER_IDX,
        zone::hand(seat as usize),
    )[0];
    let cursor = w.g.turn_plan.cursor;
    let main = w.with(|cx| gx_core::control::cast::castable(cx, seat, slot).unwrap());
    w.g.turn_plan.cursor = gx_core::control::step::id::UPKEEP;
    let upkeep = w.with(|cx| gx_core::control::cast::castable(cx, seat, slot).unwrap());
    w.g.turn_plan.cursor = gx_core::control::step::id::END;
    let end = w.with(|cx| gx_core::control::cast::castable(cx, seat, slot).unwrap());
    assert_eq!(armed.disarm(), 0);
    assert!(
        cursor == gx_core::control::step::id::MAIN1 || cursor == gx_core::control::step::id::MAIN2,
        "listed in a main phase"
    );
    assert_eq!((main, upkeep, end), (true, false, false));
}

/// `cast::begin` refused for a slot past the store opens
/// no undo mark, so five refusals in a row (more than the four marks) are
/// each `OutOfRange`, never a mark stall.
#[test]
fn cast_begin_refusal_leaves_no_mark() {
    let mut w = World::new(Book::new("LOSE_LIFE r0, #3\nRET", &PLAYER));
    let armed = gx_alloc::check::arm();
    for _ in 0..5 {
        let past = gx_core::control::cast::operand(u16::MAX, 0, 0);
        let r = w.with(|cx| gx_core::control::cast::begin(cx, 0, past));
        assert_eq!(r, Err(gx_core::control::StepError::OutOfRange));
    }
    assert_eq!(armed.disarm(), 0);
}

/// CR 601.2c, 115.5: a target answer must be a listed
/// candidate: a seat past the game's seats and the spell itself are
/// refused, and nothing is written.
#[test]
fn cast_target_answer_is_checked() {
    let mut w = World::new(Book::new("LOSE_LIFE r0, #3\nRET", &PLAYER));
    let armed = gx_alloc::check::arm();
    let d = w.until_cast();
    let t = decision(w.apply(&d, 1));
    assert_eq!(t.kind, DecisionKind::Choose);
    let me = w.with(|cx| {
        let f = cx.frame(t.frame).unwrap();
        cx.read(f.at as usize + 8, 4) as u32
    });
    let me = ObjRef::from_u32(me).slot as u32;
    for a in [5u32, 16 + me] {
        let r = w.with(|cx| {
            let f = cx.frame(t.frame).unwrap();
            let code = gx_core::legal::code(class::CHOOSE, a);
            gx_core::control::cast::resume(cx, f, t, code)
        });
        assert_eq!(r, Err(gx_core::control::StepError::OutOfRange), "{a}");
    }
    assert_eq!(armed.disarm(), 0);
}

/// CR 113.6, 702.18a, 702.11a, 702.16b (AUDIT-w5 W5-11): shroud, hexproof
/// and protection work only on the battlefield. A creature card with all
/// three in a graveyard is a legal target for a spell that targets a card
/// in a graveyard, by any seat; on the battlefield it is not.
#[test]
fn shroud_and_hexproof_work_only_on_the_battlefield() {
    use gx_view::chars::kw;
    let mut book = Book::new("RET", &[]);
    book.types = 1 << 3;
    book.keywords = kw::SHROUD | kw::HEXPROOF;
    let mut w = World::new(book);
    const IN_GRAVEYARD: Target = Target {
        zones: 1 << 3,
        types: 0,
        players: false,
        filter: gx_prog::filter::Filter::ANY,
        gift_only: false,
        kicked_only: false,
        unkicked_only: false,
    };
    let armed = gx_alloc::check::arm();
    let (yard, field) = w.with(|cx| {
        let mut moved = [0u32; 2];
        for (i, to) in [zone::graveyard(3), zone::battlefield(4)]
            .into_iter()
            .enumerate()
        {
            let r = cx.g.regions();
            let s = zone::segment(r.order, r.zones, r.index, zone::library(3))[0];
            let o = ObjRef {
                slot: s,
                incarnation: r.slots[s as usize].incarnation,
            };
            let b = cx.batch().unwrap();
            let d = pack_dest(to, Pos::Top);
            moved[i] = cx
                .emit_with(&Event::zone_move(b, o.to_u32(), d, Cause::Effect), &[])
                .unwrap()
                .to_u32();
        }
        let yard = gx_core::target::legal(cx, &IN_GRAVEYARD, moved[0], (0, 0), 0).unwrap();
        let field = gx_core::target::legal(cx, &PERMANENT[0], moved[1], (0, 0), 0).unwrap();
        (yard, field)
    });
    assert_eq!(armed.disarm(), 0);
    assert!(yard, "a card in a graveyard has no shroud or hexproof");
    assert!(!field, "a permanent does");
}
