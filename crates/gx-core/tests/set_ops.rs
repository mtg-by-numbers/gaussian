//! Set registers through `step` and `apply` (02 "Set registers", 04
//! "Data"; CR 400.7, 400.7j, 608.2c, 614.1a): the set tail of the `Resolve`
//! frame, the stale-slot sweep and the set ops. Every run armed: zero
//! allocations.

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, step,
};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Target, Timing};
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::repl_index::stub;

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

const ROUTINE: u16 = 7;
/// A card with no spell (a land, CR 305.9).
const FIELD: u16 = 3;

/// Every card is the same spell: `{R}{1}` plus an additional `{1}`, with
/// eight registers and one set register (`regs` 0x18), and constants the
/// test fills with ObjRefs.
struct Book {
    ops: [Op; 32],
    n: usize,
    targets: &'static [Target],
    consts: [u32; 4],
    regs: u8,
    /// The targets of card 2 (routine `ROUTINE + 1`); card 1 has `targets`.
    other: &'static [Target],
}

impl Book {
    fn new(text: &str, targets: &'static [Target]) -> Self {
        let mut ops = [Op::ZERO; 32];
        let n = assemble(text, &mut ops).unwrap() + 1;
        Self {
            ops,
            n,
            targets,
            consts: [0; 4],
            regs: 0x18,
            other: &[],
        }
    }
    fn spell_of(&self, card: u16) -> Spell<'_> {
        let (targets, routine) = if card == 2 {
            (self.other, ROUTINE + 1)
        } else {
            (self.targets, ROUTINE)
        };
        Spell {
            cost: [0, 0, 0, 1, 0, 0, 0, 1],
            additional: [0, 0, 0, 0, 0, 0, 0, 1],
            targets,
            timing: Timing::Instant,
            ops: &self.ops[..self.n],
            consts: &self.consts,
            regs: self.regs,
            routine,
            ..Spell::EMPTY
        }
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
        (card != FIELD).then(|| self.spell_of(card))
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == ROUTINE || r == ROUTINE + 1).then(|| self.spell_of(if r == ROUTINE { 1 } else { 2 }))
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

/// The `Resolve` frame kind byte `gx-state`'s sweep looks for is
/// `FrameKind::Resolve` (04 frame table).
#[test]
fn the_sweep_finds_the_resolve_frame_kind() {
    assert_eq!(
        gx_state::event::emit::RESOLVE_KIND,
        gx_core::control::FrameKind::Resolve as u8
    );
}

/// A seat blob redacts a `Choose` frame by the kind tables of `gx-state`
/// (`CHOOSE_KIND`, `choose_pick`); they match gx-core's kinds: a kind's picks
/// are slots exactly when it is not an answer, and its candidate set exists
/// exactly when it is framed.
#[test]
fn the_seat_blob_redacts_choose_frames_by_the_kind_tables() {
    use gx_core::control::choose::{kind, pick_shape};
    use gx_core::control::FrameKind;
    use gx_state::event::emit::{
        ACTIVATE_KIND, CAST_KIND, CHOOSE_KIND, GAME_KIND, PRIORITY_KIND, REPLACE_KIND, STEP_KIND, TURN_KIND,
        choose_pick, frame,
    };
    assert_eq!(GAME_KIND, FrameKind::Game as u8);
    assert_eq!(TURN_KIND, FrameKind::Turn as u8);
    assert_eq!(STEP_KIND, FrameKind::Step as u8);
    assert_eq!(PRIORITY_KIND, FrameKind::Priority as u8);
    assert_eq!(CAST_KIND, FrameKind::Cast as u8);
    assert_eq!(ACTIVATE_KIND, FrameKind::Activate as u8);
    // The card of a cast is the first word after its header.
    let obj = core::mem::offset_of!(gx_state::store::d05_cast_resolve::CastFrame, obj);
    assert_eq!(obj, frame::HEADER);
    assert_eq!(REPLACE_KIND, gx_core::control::FrameKind::Replace as u8);
    assert_eq!(choose_pick::DRAWN_KIND, kind::MIRACLE);
    assert_eq!(choose_pick::OPENING_PC, gx_core::control::game::pc::OPENING);
    assert_eq!(choose_pick::TURNS_PC, gx_core::control::game::pc::PLAYING);
    assert_eq!(CHOOSE_KIND, gx_core::control::FrameKind::Choose as u8);
    // `PILE` is past the nibble: a frame of it is redacted as its host kind.
    assert_eq!(kind::host(kind::PILE), kind::SET);
    for k in 0..=kind::PLAYER {
        let (objects, framed) = pick_shape(k);
        assert_eq!(choose_pick::OBJECT_KINDS >> k & 1 != 0, objects, "kind {k}");
        assert_eq!(choose_pick::FRAMED_KINDS >> k & 1 != 0, framed, "kind {k}");
    }
}

/// "Destroy them; you lose 1 life for each put into a graveyard this way"
/// (CR 400.7, 400.7j, 608.2c, 614.1a; 02 "Set registers"). Three invented
/// permanents go into `s0`; one, "Stub Destroy Self To Exile", is exiled instead.
/// `MOVE_SET` destroys all three in one batch, and "this way" holds the two
/// in the graveyard. One of them then moves to a hand: it has left the set
/// (400.7), so a count says 1 and a later loop over the set exiles only the
/// other. Life: 20 - 2 - 1. Armed: zero allocations.
#[test]
fn set_this_way_tracks_moves_and_replacements() {
    let text = "\
LOAD r1, k0
SET_ADD s0, r1, #0
LOAD r1, k1
SET_ADD s0, r1, #0
LOAD r1, k2
SET_ADD s0, r1, #0
MOVE_SET s0, #3, #1
COUNT_SET r2, s0, #0
LOSE_LIFE ctx.controller, r2
FOR_EACH_IN r3, s0, #16
MOVE r3, #1, #0
COUNT_SET r4, s0, #0
LOSE_LIFE ctx.controller, r4
FOR_EACH_IN r5, s0, #16
MOVE r5, #5, #0
NEXT #13
IN_SET r6, s0, r5
LOSE_LIFE ctx.controller, r6
COUNT_SET r7, s0, #0
LOSE_LIFE ctx.controller, r7
RET";
    let mut w = World::new(Book::new(text, &[]));
    let armed = gx_alloc::check::arm();
    let a = put_card(&mut w, 300, 1, 0);
    let b = put_card(&mut w, 301, 1, 0);
    let c = put_card(&mut w, 302, stub::DESTROY_SELF_TO_EXILE, 0);
    w.book.consts = [a.to_u32(), b.to_u32(), c.to_u32(), 0];
    let d = w.until_cast();
    let caster = d.seat as usize;
    let life = w.life(caster);
    let p = decision(w.apply(&d, 1));
    assert_eq!((p.kind, w.stack_len()), (DecisionKind::Priority, 1));
    let _ = resolve_all(&mut w, p);
    let zone_of = |w: &World, o: ObjRef| w.g.slots[o.slot as usize].zone;
    assert_eq!(zone_of(&w, a), zone::hand(0), "moved out of the set");
    assert_eq!(zone_of(&w, b), zone::exile(4), "the loop acted on it");
    assert_eq!(zone_of(&w, c), zone::exile(4), "614.1a: exiled instead");
    assert_eq!(w.life(caster), life - 3, "2 this way, then 1 left");
    assert_eq!(armed.disarm(), 0);
}

/// `SET_OP` and `IN_SET` (02 "Set registers"): a union, then a difference,
/// read back by membership and count.
#[test]
fn set_union_and_difference() {
    let text = "\
LOAD r1, k0
SET_ADD s0, r1, #0
LOAD r2, k1
SET_ADD s1, r2, #0
SET_OP s1, s0, #2
COUNT_SET r3, s1, #0
LOSE_LIFE ctx.controller, r3
SET_OP s1, s0, #3
IN_SET r4, s1, r1
LOSE_LIFE ctx.controller, r4
IN_SET r4, s1, r2
LOSE_LIFE ctx.controller, r4
RET";
    let mut book = Book::new(text, &[]);
    book.regs = 0x28;
    let mut w = World::new(book);
    let armed = gx_alloc::check::arm();
    let a = put_card(&mut w, 300, 1, 0);
    let b = put_card(&mut w, 301, 1, 0);
    w.book.consts = [a.to_u32(), b.to_u32(), 0, 0];
    let d = w.until_cast();
    let caster = d.seat as usize;
    let life = w.life(caster);
    let p = decision(w.apply(&d, 1));
    let _ = resolve_all(&mut w, p);
    assert_eq!(w.life(caster), life - 3, "union of 2, then only b is left");
    assert_eq!(armed.disarm(), 0);
}

/// `SET_OP` code 0x80 (CR 111.3, 707.2): the members whose card is the one the nearest creation before the op names;
/// with no creation before it, none of them, never all.
#[test]
fn the_tokens_made_are_those_of_the_creation_before_the_op() {
    let text = "\
LOAD r1, k0
SET_ADD s0, r1, #0
LOAD r2, k1
SET_ADD s0, r2, #0
SET_OP s1, s0, #128
COUNT_SET r3, s1, #0
LOSE_LIFE ctx.controller, r3
CREATE_TOKEN r5, #1, ctx.controller
CREATE_TOKEN r5, #2, ctx.controller
SET_OP s1, s0, #128
COUNT_SET r3, s1, #0
LOSE_LIFE ctx.controller, r3
IN_SET r4, s1, r2
LOSE_LIFE ctx.controller, r4
RET";
    let mut book = Book::new(text, &[]);
    book.regs = 0x28;
    let mut w = World::new(book);
    let armed = gx_alloc::check::arm();
    let a = put_card(&mut w, 300, 1, 0);
    let b = put_card(&mut w, 301, 2, 0);
    w.book.consts = [a.to_u32(), b.to_u32(), 0, 0];
    let d = w.until_cast();
    let caster = d.seat as usize;
    let life = w.life(caster);
    let p = decision(w.apply(&d, 1));
    let _ = resolve_all(&mut w, p);
    assert_eq!(
        w.life(caster),
        life - 2,
        "none before a creation, then b alone"
    );
    assert_eq!(armed.disarm(), 0);
}

/// `verify`'s mark check exempts swept tail words (04 "Writes to frames",
/// 02 "Set registers"): a changed set byte of a `Resolve` tail passes, a
/// changed register byte of the same frame fails.
#[test]
fn verify_exempts_swept_tail_words() {
    use gx_core::verify::frames_below_mark;
    use gx_state::event::emit::{RESOLVE_KIND, set_tail};
    use gx_state::store::d04_control_stack::FrameResolve;
    let armed = gx_alloc::check::arm();
    let size = FrameResolve::SIZE + gx_state::event::emit::set_tail::SETS + 80;
    let mut before = [0u8; 256];
    before[0] = RESOLVE_KIND;
    before[2..4].copy_from_slice(&(size as u16).to_le_bytes());
    let mut after = before;
    after[FrameResolve::SIZE + set_tail::SETS + 3] = 0x10;
    assert_eq!(frames_below_mark(&before, &after, size), Ok(()));
    after[16] = 1;
    assert_eq!(frames_below_mark(&before, &after, size), Err(16));
    assert_eq!(armed.disarm(), 0);
}

/// `CAST` during a resolution (CR 608.2g, 118.9; 05 "Cast during
/// resolution"): the routine casts a card from exile without paying its mana
/// cost, then goes on. The `Cast` frame skips the timing test, pays only the
/// additional `{1}` (118.9a),
/// and returns to the `Resolve` frame with no priority; the routine's next
/// op makes its controller lose 1. When the first spell is done, the cast
/// one is on the stack and the active player has priority (117.3b); it then
/// resolves too (its own `CAST` finds its constant stale, 400.7).
#[test]
fn cast_from_exile_free_during_resolution() {
    let text = "\
LOAD r1, k0
SET_ADD s0, r1, #0
CAST s0, #1, #65535
LOSE_LIFE ctx.controller, #1
RET";
    let mut w = World::new(Book::new(text, &[]));
    let armed = gx_alloc::check::arm();
    let e = w.with(|cx| {
        let b = cx.batch().unwrap();
        let to = pack_dest(zone::exile(4), Pos::Top);
        let ev = Event::zone_move(b, 300, to, Cause::Create).with_b(1);
        cx.emit_with(&ev, &[]).unwrap()
    });
    w.book.consts = [e.to_u32(), 0, 0, 0];
    let d = w.until_cast();
    let caster = d.seat as usize;
    let life = w.life(caster);
    let p = decision(w.apply(&d, 1));
    assert_eq!((p.kind, w.stack_len()), (DecisionKind::Priority, 1));
    // The free cast still pays the additional {1} (118.9a, 601.2f).
    w.add_mana(caster as u8);
    let pool = w.pool_units(caster);
    // Everyone passes: the first spell resolves and casts the exiled card.
    let mut o = Outcome::Decision(p);
    for _ in 0..4 {
        o = w.apply(&decision(o), 0);
    }
    let q = decision(o);
    assert_eq!(w.stack_len(), 1, "the free spell is on the stack");
    assert_eq!(w.g.slots[e.slot as usize].zone, zone::stack(4));
    assert_eq!(
        w.pool_units(caster),
        pool - 1,
        "118.9: only the additional {{1}}"
    );
    assert_eq!(w.life(caster), life - 1, "the routine went on");
    assert_eq!(q.kind, DecisionKind::Priority);
    let active = w.g.header.seat_fields
        [core::mem::offset_of!(gx_state::store::d13_multiplayer::SeatHeader, active)];
    assert_eq!(q.seat, active, "117.3b after the resolution, not 117.3c");
    let _ = resolve_all(&mut w, q);
    assert_eq!(w.life(caster), life - 2);
    assert_eq!(armed.disarm(), 0);
}

/// A permanent target that no object can be (a planeswalker; the book's
/// faces have no types).
const NO_SUCH: [Target; 1] = [Target::plain(1 << 2, 1 << 11, false)];

/// `CAST` during a resolution of a spell with a target nothing can be (CR
/// 601.2c): the card is not cast, no `Cast` frame
/// is left waiting on an empty target list, and the routine goes on.
#[test]
fn a_cast_during_resolution_with_no_legal_target_is_not_made() {
    let text = "\
LOAD r1, k0
SET_ADD s0, r1, #0
CAST s0, #1, #65535
LOSE_LIFE ctx.controller, #1
RET";
    let mut book = Book::new(text, &[]);
    book.other = &NO_SUCH;
    let mut w = World::new(book);
    let e = w.with(|cx| {
        let b = cx.batch().unwrap();
        let to = pack_dest(zone::exile(4), Pos::Top);
        let ev = Event::zone_move(b, 300, to, Cause::Create).with_b(2);
        cx.emit_with(&ev, &[]).unwrap()
    });
    w.book.consts = [e.to_u32(), 0, 0, 0];
    let d = w.until_cast();
    let caster = d.seat as usize;
    let life = w.life(caster);
    let p = decision(w.apply(&d, 1));
    assert_eq!((p.kind, w.stack_len()), (DecisionKind::Priority, 1));
    let armed = gx_alloc::check::arm();
    let mut o = Outcome::Decision(p);
    for _ in 0..4 {
        o = w.apply(&decision(o), 0);
    }
    let q = decision(o);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(q.kind, DecisionKind::Priority, "no target decision");
    assert_eq!(w.stack_len(), 0);
    assert_eq!(w.g.slots[e.slot as usize].zone, zone::exile(4), "not cast");
    assert_eq!(w.life(caster), life - 1, "the routine went on");
}

/// `CAST` over a set holding a land and no cap (CR 305.9, 608.2g): a card with no spell is
/// never cast; it stays in exile
/// and in the set, and the routine goes on: its controller loses one for
/// the cast check and one per member left. Failed before: the land was
/// taken as the candidate and left the set.
#[test]
fn cast_during_resolution_skips_a_land() {
    let text = "\
LOAD r1, k0
SET_ADD s0, r1, #0
CAST s0, #1, #65535
COUNT_SET r2, s0, #0
LOSE_LIFE ctx.controller, r2
LOSE_LIFE ctx.controller, #1
RET";
    let mut w = World::new(Book::new(text, &[]));
    let e = w.with(|cx| {
        let b = cx.batch().unwrap();
        let to = pack_dest(zone::exile(4), Pos::Top);
        let ev = Event::zone_move(b, 300, to, Cause::Create).with_b(u32::from(FIELD));
        cx.emit_with(&ev, &[]).unwrap()
    });
    w.book.consts = [e.to_u32(), 0, 0, 0];
    let d = w.until_cast();
    let caster = d.seat as usize;
    let life = w.life(caster);
    let p = decision(w.apply(&d, 1));
    let armed = gx_alloc::check::arm();
    let (q, _) = resolve_all(&mut w, p);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(q.kind, DecisionKind::Priority);
    assert_eq!(w.g.slots[e.slot as usize].zone, zone::exile(4), "not cast");
    assert_eq!(w.life(caster), life - 2, "the land stayed in the set");
}

/// The slots of seat `s`'s library, top first.
fn library(w: &World, s: usize) -> Vec<u16> {
    zone::segment(
        &w.g.order,
        &w.g.zones,
        &n4::ZONE_HEADER_IDX,
        zone::library(s),
    )
    .to_vec()
}

/// Casts the one spell and resolves it; returns the caster and its library
/// as it stood before the cast.
fn cast_and_resolve(w: &mut World) -> (usize, Vec<u16>) {
    let d = w.until_cast();
    let caster = d.seat as usize;
    let before = library(w, caster);
    let p = decision(w.apply(&d, 1));
    let _ = resolve_all(w, p);
    (caster, before)
}

/// `TAKE_TOP` (02 "Set registers"): a count of 3 names the top three cards of
/// the caster's library, and a loop over the set exiles exactly them.
#[test]
fn take_top_names_the_top_cards() {
    let text = "\
TAKE_TOP s0, ctx.controller, #3
FOR_EACH_IN r3, s0, #4
EXILE r3
NEXT #1
RET";
    let mut w = World::new(Book::new(text, &[]));
    let (caster, before) = cast_and_resolve(&mut w);
    let after = library(&w, caster);
    assert_eq!(after, before[3..], "the three on top left, none below");
    for &si in &before[..3] {
        assert_eq!(w.g.slots[si as usize].zone, zone::exile(4), "slot {si}");
    }
}

/// The slots of seat `s`'s graveyard, in order.
fn graveyard(w: &World, s: usize) -> Vec<u16> {
    zone::segment(
        &w.g.order,
        &w.g.zones,
        &n4::ZONE_HEADER_IDX,
        zone::graveyard(s),
    )
    .to_vec()
}

/// `MOVE_SET` with the in-library-order position (CR 701.17a, 400.7j): the
/// top cards go to the graveyard in the order `MILL` puts them there, and the
/// register holds the cards that arrived there.
#[test]
fn move_set_in_library_order_mills_in_order() {
    let mill = "MILL ctx.controller, #3\nRET";
    let set = "\
TAKE_TOP s0, ctx.controller, #3
MOVE_SET s0, #4099, #5
COUNT_SET r2, s0, #0
LOSE_LIFE ctx.controller, r2
RET";
    let mut a = World::new(Book::new(mill, &[]));
    let (caster, _) = cast_and_resolve(&mut a);
    let mut b = World::new(Book::new(set, &[]));
    let d = b.until_cast();
    let life = b.life(d.seat as usize);
    let p = decision(b.apply(&d, 1));
    let _ = resolve_all(&mut b, p);
    assert_eq!(graveyard(&b, caster).len(), 4, "three milled and the spell");
    assert_eq!(graveyard(&b, caster), graveyard(&a, caster), "same order");
    assert_eq!(b.life(caster), life - 3, "the register holds the three");
}

/// Bit 15 of the count takes from the bottom of the library.
#[test]
fn take_top_from_the_bottom() {
    let text = "\
TAKE_TOP s0, ctx.controller, #32770
FOR_EACH_IN r3, s0, #4
EXILE r3
NEXT #1
RET";
    let mut w = World::new(Book::new(text, &[]));
    let (caster, before) = cast_and_resolve(&mut w);
    let n = before.len();
    assert_eq!(library(&w, caster), before[..n - 2], "two left the bottom");
    for &si in &before[n - 2..] {
        assert_eq!(w.g.slots[si as usize].zone, zone::exile(4), "slot {si}");
    }
}

/// A count past the library takes the whole library; a count of 0 takes
/// nothing and clears the register's old members.
#[test]
fn take_top_is_clamped_and_replaces_the_set() {
    let text = "\
TAKE_TOP s0, ctx.controller, #30000
COUNT_SET r2, s0, #0
LOSE_LIFE ctx.controller, r2
TAKE_TOP s0, ctx.controller, #0
COUNT_SET r3, s0, #0
LOSE_LIFE ctx.controller, r3
RET";
    let mut w = World::new(Book::new(text, &[]));
    let d = w.until_cast();
    let caster = d.seat as usize;
    let (life, n) = (w.life(caster), library(&w, caster).len() as i32);
    let p = decision(w.apply(&d, 1));
    let _ = resolve_all(&mut w, p);
    assert_eq!(w.life(caster), life - n, "all of it, then none");
}

/// `POOL_COUNT` (CR 106.4): the units of one type, of every type, and of
/// another seat's pool. Two red and three green are added to a pool the cast
/// has just emptied.
#[test]
fn pool_count_reads_one_type_or_all() {
    let text = "\
LOAD r1, k0
ADD_MANA ctx.controller, r1
LOAD r1, k1
ADD_MANA ctx.controller, r1
POOL_COUNT r2, ctx.controller, #3
LOSE_LIFE ctx.controller, r2
POOL_COUNT r3, ctx.controller, #4
LOSE_LIFE ctx.controller, r3
POOL_COUNT r4, ctx.controller, #6
LOSE_LIFE ctx.controller, r4
POOL_COUNT r5, ctx.controller, #0
LOSE_LIFE ctx.controller, r5
RET";
    let mut b = Book::new(text, &[]);
    b.consts = [
        mana::word(mana::key(0, 3, mana::GENERIC), 2),
        mana::word(mana::key(0, 4, mana::GENERIC), 3),
        0,
        0,
    ];
    let mut w = World::new(b);
    let d = w.until_cast();
    let caster = d.seat as usize;
    let life = w.life(caster);
    let p = decision(w.apply(&d, 1));
    let _ = resolve_all(&mut w, p);
    assert_eq!(
        w.life(caster),
        life - (2 + 3 + 5),
        "red 2, green 3, all 5, white 0"
    );
}

/// `MOVE_SET` to the bottom in a random order (CR 701.20d, 400.7): the
/// reordered cards become new objects, so every set register that held them
/// forgets them, not only the register that was moved.
#[test]
fn random_bottom_sweeps_every_register_holding_the_cards() {
    // The bit that keeps a member found in a public zone says nothing of a library.
    for cause in [0, gx_prog::op::FOUND_IN_PUBLIC] {
        random_bottom_sweeps(cause);
    }
}

fn random_bottom_sweeps(cause: u16) {
    let text = &format!("\
TAKE_TOP s0, ctx.controller, #3
TAKE_TOP s1, ctx.controller, #3
MOVE_SET s1, #1024, #{cause}
COUNT_SET r2, s0, #0
LOSE_LIFE ctx.controller, r2
COUNT_SET r3, s1, #0
LOSE_LIFE ctx.controller, r3
RET");
    let mut book = Book::new(text, &[]);
    book.regs = 0x28;
    let mut w = World::new(book);
    let d = w.until_cast();
    let caster = d.seat as usize;
    let life = w.life(caster);
    let p = decision(w.apply(&d, 1));
    let _ = resolve_all(&mut w, p);
    assert_eq!(w.life(caster), life, "both registers lost the new objects");
}

/// `gx-view`'s seat view reads an APNAP round's picks by the `ckind` bit
/// `gx-core` sets (`APNAP`): the two must agree, so the view shows the picks
/// of a round and not of a single chooser (CR 101.4b).
#[test]
fn the_seat_view_reads_the_apnap_bit() {
    assert_eq!(
        gx_view::seat_view::APNAP,
        gx_core::control::choose::APNAP,
        "the seat view's APNAP bit"
    );
    assert_eq!(
        gx_view::seat_view::OPTION_KIND,
        gx_core::control::choose::kind::OPTION,
        "the kind of a vote for a word"
    );
    assert_eq!(
        gx_view::seat_view::MAY_KIND,
        gx_core::control::choose::kind::FLOW,
        "the kind of a \"you may\""
    );
}
