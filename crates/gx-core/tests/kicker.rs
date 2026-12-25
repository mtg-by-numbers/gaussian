//! Optional additional costs: kicker and multikicker (CR 702.33a-f, 601.2b,
//! 601.2f, 107.3a, 118.8b, 707.10; D6). Every run is armed: zero allocations.

gx_alloc::install!();

use gx_compile::layout::types;
use gx_core::control::cast::{self, Asked};
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, step,
};
use gx_core::legal::{arg_of, class, class_of};
use gx_prog::casting::{self, Casting};
use gx_prog::filter::prop;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Pips, Spell, Target, Timing};
use gx_state::event::{EmitStore, Event, EventKind as K, mana};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone;
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Full;

const ROUTINE: u16 = 7;
const COPY_ROUTINE: u16 = 8;
const STUB_BOLT: u16 = 1;
const STUB_COPY: u16 = 2;

const PLAYER: Target = Target {
    zones: 0,
    types: 0,
    players: true,
    filter: gx_prog::filter::Filter::ANY,
    gift_only: false,
    kicked_only: false,
    unkicked_only: false,
};
const ONE: [Target; 1] = [PLAYER];

struct Book {
    ops: [Op; 12],
    n: usize,
    copy_ops: [Op; 8],
    copy_n: usize,
    cost: Pips,
    targets: &'static [Target],
    modes: u8,
    mode_targets: &'static [u8],
    x: bool,
    castings: [Casting; 3],
    n_castings: usize,
    face_types: u16,
}

impl Book {
    fn new(text: &str, targets: &'static [Target]) -> Self {
        let mut ops = [Op::ZERO; 12];
        let n = assemble(text, &mut ops).unwrap() + 1;
        let mut copy_ops = [Op::ZERO; 8];
        let copy_n = assemble(
            "COPY_STACK_OBJECT r1, r0, ctx.controller\nRET",
            &mut copy_ops,
        )
        .unwrap()
            + 1;
        Self {
            ops,
            n,
            copy_ops,
            copy_n,
            cost: [0, 0, 0, 1, 0, 0, 0, 0],
            targets,
            modes: 0,
            mode_targets: &[],
            x: false,
            castings: [Casting::NONE; 3],
            n_castings: 0,
            face_types: types::INSTANT,
        }
    }

    fn with_kicker(mut self, pips: Pips) -> Self {
        self.castings[self.n_castings] = Casting {
            flags: casting::flag::KICK,
            pips,
            ..Default::default()
        };
        self.n_castings += 1;
        self
    }

    fn with_multikicker(mut self, pips: Pips) -> Self {
        self.castings[self.n_castings] = Casting {
            flags: casting::flag::MULTI,
            pips,
            ..Default::default()
        };
        self.n_castings += 1;
        self
    }

    fn with_entwine(mut self, pips: Pips, modes: u8, mode_targets: &'static [u8]) -> Self {
        self.modes = modes;
        self.mode_targets = mode_targets;
        self.castings[self.n_castings] = Casting {
            flags: casting::flag::KICK | casting::flag::ENTWINE,
            pips,
            ..Default::default()
        };
        self.n_castings += 1;
        self
    }

    fn permanent(mut self) -> Self {
        self.face_types = types::CREATURE;
        self
    }

    fn spell(&self) -> Spell<'_> {
        Spell {
            cost: self.cost,
            additional: [0; 8],
            targets: self.targets,
            timing: Timing::Instant,
            ops: &self.ops[..self.n],
            consts: &[],
            regs: 4,
            routine: ROUTINE,
            modes: self.modes,
            x: u8::from(self.x),
            divide: 0,
            gift: false,
        }
    }

    fn copy_spell(&self) -> Spell<'_> {
        static STACK_TGT: [Target; 1] = [Target {
            zones: gx_view::ce::part::zone_bit::STACK,
            types: 0,
            players: false,
            filter: gx_prog::filter::Filter::ANY,
            gift_only: false,
            kicked_only: false,
            unkicked_only: false,
        }];
        Spell {
            cost: [0, 0, 0, 1, 0, 0, 0, 0],
            additional: [0; 8],
            targets: &STACK_TGT,
            timing: Timing::Instant,
            ops: &self.copy_ops[..self.copy_n],
            consts: &[],
            regs: 3,
            routine: COPY_ROUTINE,
            modes: 0,
            x: 0,
            divide: 0,
            gift: false,
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        if card == STUB_COPY {
            Face {
                types: types::INSTANT,
                ..Face::default()
            }
        } else {
            Face {
                types: self.face_types,
                power: 2,
                toughness: 2,
                ..Face::default()
            }
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn has_casting(&self) -> bool {
        self.n_castings > 0
    }
    fn casting(&self, card: u16, _: u8) -> &[Casting] {
        if card == STUB_COPY {
            &[]
        } else {
            &self.castings[..self.n_castings]
        }
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        if card == STUB_COPY {
            Some(self.copy_spell())
        } else {
            Some(self.spell())
        }
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        match r {
            ROUTINE => Some(self.spell()),
            COPY_ROUTINE => Some(self.copy_spell()),
            _ => None,
        }
    }
    fn mode_targets(&self, r: u16) -> &[u8] {
        if r == ROUTINE { self.mode_targets } else { &[] }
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

const DECK: [u16; 20] = [STUB_BOLT; 20];

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    fn new(book: Book) -> Self {
        Self::with_deck(book, &DECK)
    }

    fn with_deck(book: Book, deck: &[u16]) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
        };
        w.g.set_rng(&Xoshiro256::from_seed(3));
        let decks: [&[u16]; 4] = [deck; 4];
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

    fn asked(&mut self, d: &Decision) -> Option<Asked> {
        cast::asked(&mut *self.g, &self.book, d.frame)
    }

    fn add_mana(&mut self, seat: u8, entries: &[(u8, u8)]) {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            for &(ty, n) in entries {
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

    /// Passes until a priority decision lists a cast, seeding `mana` per seat.
    fn until_cast(&mut self, mana_entries: &[(u8, u8)]) -> Decision {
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
                    self.add_mana(s, mana_entries);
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

fn top_stack(w: &mut World) -> ObjRef {
    w.with(|cx| {
        let r = cx.g.regions();
        let s = zone::segment(r.order, r.zones, r.index, zone::stack(4))[0];
        ObjRef {
            slot: s,
            incarnation: r.slots[s as usize].incarnation,
        }
    })
}

fn pass_round(w: &mut World, p: Decision) -> Decision {
    let mut o = Outcome::Decision(p);
    for _ in 0..4 {
        o = w.apply(&decision(o), 0);
    }
    decision(o)
}

fn find_cast(w: &mut World, d: &Decision, want_card: u16) -> u16 {
    for i in 0..d.count {
        let c = w.code(d, i);
        if class_of(c) == class::CAST {
            let (slot, _, _) = cast::split(arg_of(c));
            if w.g.slots[slot as usize].card == want_card {
                return i;
            }
        }
    }
    panic!("card {want_card} not castable");
}

/// CR 601.2b, 702.33a: kicker is asked before modes and targets.
#[test]
fn a_kicker_cost_is_asked_before_modes_and_targets() {
    let kick_cost = [0, 0, 0, 0, 0, 0, 0, 2];
    let mut book = Book::new("LOSE_LIFE r0, #1\nRET", &ONE).with_kicker(kick_cost);
    book.modes = 2;
    let mut w = World::new(book);
    let prio = w.until_cast(&[(3, 1), (5, 2)]);
    let armed = gx_alloc::check::arm();
    // 1. Cast -> kick ask first.
    let d_kick = decision(w.apply(&prio, 1));
    assert_eq!(d_kick.kind, DecisionKind::Choose);
    assert_eq!(d_kick.count, 2);
    assert_eq!(w.asked(&d_kick), Some(Asked::Kick(kick_cost, false)));
    assert_eq!(arg_of(w.code(&d_kick, 0)), 0);
    assert_eq!(arg_of(w.code(&d_kick, 1)), 1);
    // 2. Pay kicker -> mode ask second.
    let d_mode = decision(w.apply(&d_kick, 1));
    assert_eq!(w.asked(&d_mode), Some(Asked::Mode));
    // 3. Pick mode 1 -> target ask third.
    let d_tgt = decision(w.apply(&d_mode, 1));
    assert_eq!(w.asked(&d_tgt), Some(Asked::Other));
    let _p = decision(w.apply(&d_tgt, 0));
    assert_eq!(armed.disarm(), 0);
}

/// CR 601.2f, 702.33a: declining kicker locks only the plain base total.
#[test]
fn declining_kicker_locks_the_plain_total() {
    let book = Book::new("RET", &[]).with_kicker([0, 0, 0, 0, 0, 0, 0, 2]);
    let mut w = World::new(book);
    let prio = w.until_cast(&[(3, 1), (5, 2)]);
    let seat = prio.seat as usize;
    let armed = gx_alloc::check::arm();
    let d_kick = decision(w.apply(&prio, 1));
    let p = decision(w.apply(&d_kick, 0));
    assert_eq!(p.kind, DecisionKind::Priority);
    assert_eq!(w.pool_units(seat), 2);
    let o = top_stack(&mut w);
    assert_eq!(
        w.g.slots[o.slot as usize].cast_flags & casting::kick::MASK,
        0
    );
    assert_eq!(armed.disarm(), 0);
}

/// CR 601.2f, 702.33a: paying kicker locks base plus kicker cost.
#[test]
fn paying_kicker_locks_the_total_plus_the_kicker_cost() {
    let book = Book::new("RET", &[]).with_kicker([0, 0, 0, 0, 0, 0, 0, 2]);
    let mut w = World::new(book);
    let prio = w.until_cast(&[(3, 1), (5, 2)]);
    let seat = prio.seat as usize;
    let armed = gx_alloc::check::arm();
    let d_kick = decision(w.apply(&prio, 1));
    let p = decision(w.apply(&d_kick, 1));
    assert_eq!(p.kind, DecisionKind::Priority);
    assert_eq!(w.pool_units(seat), 0);
    let o = top_stack(&mut w);
    assert_eq!(
        w.g.slots[o.slot as usize].cast_flags & casting::kick::MASK,
        1
    );
    assert_eq!(armed.disarm(), 0);
}

/// CR 601.2f: an unaffordable kicker is not offered.
#[test]
fn an_unaffordable_kicker_is_not_offered() {
    let book = Book::new("RET", &[]).with_kicker([0, 0, 0, 0, 0, 0, 0, 2]);
    let mut w = World::new(book);
    // Only {R}: pays base {R}, cannot pay kicker {2}.
    let prio = w.until_cast(&[(3, 1)]);
    let seat = prio.seat as usize;
    let armed = gx_alloc::check::arm();
    let p = decision(w.apply(&prio, 1));
    assert_eq!(p.kind, DecisionKind::Priority);
    assert_eq!(w.pool_units(seat), 0);
    let o = top_stack(&mut w);
    assert_eq!(
        w.g.slots[o.slot as usize].cast_flags & casting::kick::MASK,
        0
    );
    assert_eq!(armed.disarm(), 0);
}

/// CR 702.33b, 702.33f: two kicker costs are asked in card order and each
/// paid flag is recorded independently in bits 0 and 1.
#[test]
fn two_kicker_costs_are_asked_in_card_order_and_each_paid_flag_is_kept() {
    let k0 = [0, 0, 0, 0, 0, 0, 0, 1];
    let k1 = [0, 0, 0, 0, 1, 0, 0, 0];
    let text = format!(
        "GET r1, ctx.self, #{}\nGET r2, ctx.self, #{}\nADD r2, r2, r2\nADD r1, r1, r2\nLOSE_LIFE r0, r1\nRET",
        prop::KICK_0,
        prop::KICK_1,
    );
    let book = Book::new(&text, &ONE).with_kicker(k0).with_kicker(k1);
    let mut w = World::new(book);
    // {R}{G}{C} pays base {R} + k0 {1} + k1 {G}.
    let prio = w.until_cast(&[(3, 1), (4, 1), (5, 1)]);
    let seat = prio.seat as usize;
    let armed = gx_alloc::check::arm();
    let d_k0 = decision(w.apply(&prio, 1));
    assert_eq!(w.asked(&d_k0), Some(Asked::Kick(k0, false)));
    // Decline k0 (0), accept k1 (1).
    let d_k1 = decision(w.apply(&d_k0, 0));
    assert_eq!(w.asked(&d_k1), Some(Asked::Kick(k1, false)));
    let d_tgt = decision(w.apply(&d_k1, 1));
    let target = (seat + 1) % 4;
    let p = decision(w.apply(&d_tgt, target as u16));
    assert_eq!(w.pool_units(seat), 1);
    let o = top_stack(&mut w);
    assert_eq!(
        w.g.slots[o.slot as usize].cast_flags & casting::kick::MASK,
        0b10
    );
    let _after = pass_round(&mut w, p);
    assert_eq!(w.life(target), 18);
    assert_eq!(armed.disarm(), 0);
}

/// CR 702.33c: multikicker offers 0..=max payable and stores the count in bits 2..=9.
#[test]
fn multikicker_offers_zero_to_the_most_payable_and_keeps_the_count() {
    let mk = [0, 0, 0, 0, 0, 0, 0, 1];
    let book = Book::new("RET", &[]).with_multikicker(mk);
    let mut w = World::new(book);
    // {R} + 3 generic -> base {R} + up to 3 kicks of {1}.
    let prio = w.until_cast(&[(3, 1), (5, 3)]);
    let seat = prio.seat as usize;
    let armed = gx_alloc::check::arm();
    let d_mk = decision(w.apply(&prio, 1));
    assert_eq!(w.asked(&d_mk), Some(Asked::Kick(mk, true)));
    assert_eq!(d_mk.count, 4);
    for i in 0..4u16 {
        assert_eq!(arg_of(w.code(&d_mk, i)), u32::from(i));
    }
    let p = decision(w.apply(&d_mk, 3));
    assert_eq!(p.kind, DecisionKind::Priority);
    assert_eq!(w.pool_units(seat), 0);
    let o = top_stack(&mut w);
    let fl = w.g.slots[o.slot as usize].cast_flags;
    assert_eq!(casting::kick::multi_count(fl), 3);
    assert_eq!(casting::kick::total(fl), 3);
    assert_eq!(armed.disarm(), 0);
}

/// CR 601.2f, 107.3a: X announced after a kick is bounded by the kicked total.
#[test]
fn x_after_a_kick_is_bounded_by_the_kicked_total() {
    let mut book = Book::new("RET", &[]).with_kicker([0, 0, 0, 0, 0, 0, 0, 2]);
    book.x = true;
    let mut w = World::new(book);
    // {R} + 4 generic -> base {R} + kick {2} leaves 2 for X (0..=2).
    let prio = w.until_cast(&[(3, 1), (5, 4)]);
    let seat = prio.seat as usize;
    let armed = gx_alloc::check::arm();
    let d_kick = decision(w.apply(&prio, 1));
    let d_x = decision(w.apply(&d_kick, 1));
    assert_eq!(w.asked(&d_x), Some(Asked::X));
    assert_eq!(d_x.count, 3);
    assert_eq!(arg_of(w.code(&d_x, 2)), 2);
    let p = decision(w.apply(&d_x, 2));
    assert_eq!(p.kind, DecisionKind::Priority);
    assert_eq!(w.pool_units(seat), 0);
    assert_eq!(armed.disarm(), 0);
}

/// CR 702.33e: a kicked permanent spell keeps its kick flags on the battlefield.
#[test]
fn a_kicked_permanent_keeps_its_flags_after_it_resolves() {
    let book = Book::new("RET", &[])
        .permanent()
        .with_kicker([0, 0, 0, 0, 0, 0, 0, 1]);
    let mut w = World::new(book);
    let prio = w.until_cast(&[(3, 1), (5, 1)]);
    let armed = gx_alloc::check::arm();
    let d_kick = decision(w.apply(&prio, 1));
    let p = decision(w.apply(&d_kick, 1));
    let o = top_stack(&mut w);
    let _after = pass_round(&mut w, p);
    let sl = &w.g.slots[o.slot as usize];
    assert_eq!(sl.zone, zone::battlefield(4));
    assert_eq!(casting::kick::total(sl.cast_flags), 1);
    assert_eq!(armed.disarm(), 0);
}

/// CR 707.10: a copy of a kicked spell is also kicked and reads the same kick count.
#[test]
fn a_copy_of_a_kicked_spell_is_kicked() {
    let text = format!("GET r1, ctx.self, #{}\nLOSE_LIFE r0, r1\nRET", prop::KICKS);
    let book = Book::new(&text, &ONE).with_multikicker([0, 0, 0, 0, 0, 0, 0, 1]);
    let mut deck = [STUB_BOLT; 20];
    for c in deck.iter_mut().step_by(2) {
        *c = STUB_COPY;
    }
    let mut w = World::with_deck(book, &deck);
    // {R}{R} + 2 generic: cast STUB_BOLT with kick 2 ({2}{R}), then STUB_COPY ({R}).
    let prio = w.until_cast(&[(3, 2), (5, 2)]);
    let seat = prio.seat as usize;
    let target = (seat + 1) % 4;
    let armed = gx_alloc::check::arm();
    let i_bolt = find_cast(&mut w, &prio, STUB_BOLT);
    let d_mk = decision(w.apply(&prio, i_bolt));
    let d_tgt = decision(w.apply(&d_mk, 2));
    let p1 = decision(w.apply(&d_tgt, target as u16));
    let i_copy = find_cast(&mut w, &p1, STUB_COPY);
    let d_ctgt = decision(w.apply(&p1, i_copy));
    let p2 = decision(w.apply(&d_ctgt, 0));
    // Resolve copy spell -> puts copy of kicked STUB_BOLT on stack.
    let mut p3 = pass_round(&mut w, p2);
    if p3.kind == DecisionKind::Choose {
        // Keep the original target (0 = no new targets, CR 707.10c).
        p3 = decision(w.apply(&p3, 0));
    }
    let copy = top_stack(&mut w);
    assert_eq!(
        casting::kick::multi_count(w.g.slots[copy.slot as usize].cast_flags),
        2
    );
    // Resolve copy of kicked STUB_BOLT -> target loses 2 life.
    let p4 = pass_round(&mut w, p3);
    assert_eq!(w.life(target), 18);
    // Resolve original kicked STUB_BOLT -> target loses 2 more life.
    let _p5 = pass_round(&mut w, p4);
    assert_eq!(w.life(target), 16);
    assert_eq!(armed.disarm(), 0);
}

/// CR 702.33d, 702.33e: `GET r1, ctx.self, #<KICKS>` reads the kicked status at resolution.
#[test]
fn get_kicks_reads_the_status_at_resolution() {
    let text = format!("GET r1, ctx.self, #{}\nLOSE_LIFE r0, r1\nRET", prop::KICKS);
    let book = Book::new(&text, &ONE).with_multikicker([0, 0, 0, 0, 0, 0, 0, 1]);
    let mut w = World::new(book);
    let prio = w.until_cast(&[(3, 1), (5, 3)]);
    let target = (prio.seat as usize + 1) % 4;
    let armed = gx_alloc::check::arm();
    let d_mk = decision(w.apply(&prio, 1));
    let d_tgt = decision(w.apply(&d_mk, 3));
    let p = decision(w.apply(&d_tgt, target as u16));
    let _after = pass_round(&mut w, p);
    assert_eq!(w.life(target), 17);
    assert_eq!(armed.disarm(), 0);
}

/// D6: rolling back a cast after choosing kicker restores the store byte-for-byte
/// with no kick bits left behind.
#[test]
fn a_rolled_back_cast_leaves_no_kick_bits() {
    use gx_state::event::{open_mark, rollback};
    let book = Book::new("RET", &ONE).with_kicker([0, 0, 0, 0, 0, 0, 0, 1]);
    let mut w = World::new(book);
    let prio = w.until_cast(&[(3, 1), (5, 1)]);
    let snap = w.g.clone();
    let armed = gx_alloc::check::arm();
    let h = open_mark::<J, dyn FullLog, St>(&mut w.g, &NoLog).unwrap();
    let d_kick = decision(w.apply(&prio, 1));
    let d_tgt = decision(w.apply(&d_kick, 1));
    let o = top_stack(&mut w);
    assert_eq!(
        w.g.slots[o.slot as usize].cast_flags & casting::kick::MASK,
        1
    );
    // First abandon the cast frame itself: kick bits vanish and card returns to hand.
    let frame = d_tgt.frame;
    w.with(|cx| {
        let f = cx.frame(frame).unwrap();
        cast::abandon(cx, f).unwrap();
    });
    assert_eq!(w.g.slots[o.slot as usize].cast_flags, 0);
    // Roll back the outer mark (which also undoes Priority's ChoiceMade): byte-equal store.
    let mut keeps = [];
    rollback::<J, dyn FullLog, St>(&mut w.g, &mut w.d, &mut NoLog, h, &mut keeps, &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(
        *w.g == *snap,
        "rolling back a kicked cast must leave the store byte-equal"
    );
}

/// CR 702.42a, 702.42b, 702.33d: paying entwine selects all modes without
/// setting kick bits, skips mode selection, walks every mode's targets, and is
/// not offered when a mode lacks a legal target or the entwine cost is unpayable.
#[test]
fn entwine_selects_all_modes_and_gates_on_targets_and_cost() {
    const BF_CREATURE: Target = Target {
        zones: gx_view::ce::part::zone_bit::BATTLEFIELD,
        types: types::CREATURE,
        players: false,
        filter: gx_prog::filter::Filter::ANY,
        gift_only: false,
        kicked_only: false,
        unkicked_only: false,
    };
    static TWO: [Target; 2] = [PLAYER, PLAYER];
    static MIXED: [Target; 2] = [PLAYER, BF_CREATURE];
    static OFFSETS: [u8; 3] = [0, 1, 2];
    let ops = "MODE r2\nDIV r3, r2, #2\nMUL r3, r3, #2\nNE r3, r2, r3\nJUMP_IF_NOT r3, #6\nLOSE_LIFE r0, #1\nDIV r2, r2, #2\nJUMP_IF_NOT r2, #9\nLOSE_LIFE r1, #2\nRET";

    // Paid entwine: skips mode choice, asks both targets, sets mode mask 0b11, not kicked.
    let mut w =
        World::new(Book::new(ops, &TWO).with_entwine([0, 0, 0, 0, 0, 0, 0, 2], 2, &OFFSETS));
    let prio = w.until_cast(&[(3, 1), (5, 2)]);
    let tgt = (prio.seat as usize + 1) % 4;
    let armed = gx_alloc::check::arm();
    let d_ent = decision(w.apply(&prio, 1));
    assert_eq!(
        w.asked(&d_ent),
        Some(Asked::Kick([0, 0, 0, 0, 0, 0, 0, 2], false))
    );
    let d_t0 = decision(w.apply(&d_ent, 1));
    let o = top_stack(&mut w);
    assert_eq!(cast::mode_of(&mut *w.g, o), 0b11);
    assert_eq!(
        w.g.slots[o.slot as usize].cast_flags & casting::kick::MASK,
        0
    );
    let d_t1 = decision(w.apply(&d_t0, tgt as u16));
    let p = decision(w.apply(&d_t1, tgt as u16));
    let _after = pass_round(&mut w, p);
    assert_eq!(w.life(tgt), 17);
    assert_eq!(armed.disarm(), 0);

    // Declined entwine: asks mode, picks mode 1 only, charges base cost only.
    let mut w =
        World::new(Book::new(ops, &TWO).with_entwine([0, 0, 0, 0, 0, 0, 0, 2], 2, &OFFSETS));
    let prio = w.until_cast(&[(3, 1), (5, 2)]);
    let tgt = (prio.seat as usize + 1) % 4;
    let d_ent = decision(w.apply(&prio, 1));
    let d_mode = decision(w.apply(&d_ent, 0));
    assert_eq!(w.asked(&d_mode), Some(Asked::Mode));
    let d_t1 = decision(w.apply(&d_mode, 1));
    let p = decision(w.apply(&d_t1, tgt as u16));
    let _after = pass_round(&mut w, p);
    assert_eq!(w.life(tgt), 18);

    // Missing target for mode 1: entwine is not offered; goes straight to mode choice.
    let mut w =
        World::new(Book::new(ops, &MIXED).with_entwine([0, 0, 0, 0, 0, 0, 0, 2], 2, &OFFSETS));
    let prio = w.until_cast(&[(3, 1), (5, 2)]);
    let d_next = decision(w.apply(&prio, 1));
    assert_eq!(w.asked(&d_next), Some(Asked::Mode));

    // Insufficient mana for entwine: entwine is not offered; goes straight to mode choice.
    let mut w =
        World::new(Book::new(ops, &TWO).with_entwine([0, 0, 0, 0, 0, 0, 0, 2], 2, &OFFSETS));
    let prio = w.until_cast(&[(3, 1)]);
    let d_next = decision(w.apply(&prio, 1));
    assert_eq!(w.asked(&d_next), Some(Asked::Mode));
}
