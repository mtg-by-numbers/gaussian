//! `MOVE_SET` with `Cause::Destroy` (CR 702.12b, 701.8a, 400.7j): an
//! indestructible permanent is spared and excluded from the "this way" set
//! register; a non-battlefield member is skipped; `Cause::Exile` still exiles
//! an indestructible permanent. Every run armed: zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, SORCERY};
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_prog::filter::{Clause, Filter, sig};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Timing};
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::chars::kw;

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

const ROUTINE: u16 = 7;
const VERDICT: u16 = 1;
const BEAR: u16 = 2;
const POST: u16 = 3;

/// 02-signature's zone bit of the battlefield (library 0, hand 1, battlefield 2).
const BATTLEFIELD: u128 = 1 << 2;

/// Filter matching every creature on the battlefield.
fn any_creature() -> Filter {
    let lit = u128::from(CREATURE) << sig::TYPES | BATTLEFIELD << sig::ZONE;
    let mut f = Filter::ANY;
    f.clauses[0] = Clause {
        mask: lit,
        want: lit,
        patch: 0,
    };
    f.n = 1;
    f.with_reads()
}

struct Book {
    ops: [Op; 32],
    n: usize,
    consts: [u32; 16],
}

impl Book {
    fn new(text: &str) -> Self {
        let mut ops = [Op::ZERO; 32];
        let n = assemble(text, &mut ops).unwrap() + 1;
        let f = any_creature();
        let mut consts = [0u32; 16];
        assert!(f.words() <= 12);
        f.encode(&mut consts[..f.words()]);
        Self { ops, n, consts }
    }

    fn spell_of(&self) -> Spell<'_> {
        Spell {
            cost: [0, 0, 1, 0, 0, 0, 0, 0],
            additional: [0; 8],
            targets: &[],
            timing: Timing::Instant,
            ops: &self.ops[..self.n],
            consts: &self.consts,
            regs: 0x18,
            routine: ROUTINE,
            ..Spell::EMPTY
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        match card {
            VERDICT => Face {
                types: SORCERY,
                name: u32::from(card),
                ..Face::default()
            },
            BEAR => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                name: u32::from(card),
                ..Face::default()
            },
            POST => Face {
                types: CREATURE,
                power: 1,
                toughness: 2,
                keywords: kw::INDESTRUCTIBLE,
                name: u32::from(card),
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

    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card == VERDICT).then(|| self.spell_of())
    }

    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == ROUTINE).then(|| self.spell_of())
    }
}

/// The log this file's tests read: how many `ZoneMove` rows named the watched
/// slot, so "not moved" is checked against the batch's rows, not only its end
/// state.
#[derive(Default)]
struct Log {
    /// `ZoneMove` rows naming [`Self::watch`].
    named: u32,
    /// The slot watched; 0 watches nothing.
    watch: u16,
}

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if self.watch != 0
            && ev.event_kind() == Some(K::ZoneMove)
            && (ev.a & 0xffff) as u16 == self.watch
        {
            self.named += 1;
        }
    }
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

const DECK: [u16; 20] = [VERDICT; 20];

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    log: Log,
}

impl World {
    fn new(book: Book) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
            log: Log::default(),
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
        let mut cx =
            Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut self.log, &mut env);
        f(&mut cx)
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env, d.tag, i)
            .unwrap()
    }

    fn add_black(&mut self, seat: u8) {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            let key = mana::key(0, 2, mana::GENERIC);
            let ev = Event::new(K::AddMana, b)
                .with_seat(seat)
                .with_c(mana::word(key, 1));
            cx.emit_with(&ev, &[]).unwrap();
        });
    }

    fn life(&self, seat: usize) -> i32 {
        self.g.seats[seat].life
    }

    fn stack_len(&self) -> usize {
        self.g.zones[zone::stack(4) as usize].len as usize
    }

    fn zone_of(&self, o: ObjRef) -> u8 {
        self.g.slots[o.slot as usize].zone
    }

    fn until_cast(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}");
            };
            if d.kind == DecisionKind::Priority {
                if d.count > 1 {
                    return d;
                }
                for s in 0..4 {
                    self.add_black(s);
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

fn put_in_zone(w: &mut World, slot: u32, card: u16, owner: u8, to_zone: u8) -> ObjRef {
    let o = w.with(|cx| {
        let b = cx.batch().unwrap();
        let to = pack_dest(to_zone, Pos::Bottom);
        let ev = Event::zone_move(b, slot, to, Cause::Create)
            .with_b(u32::from(card) | u32::from(owner) << 24);
        cx.emit_with(&ev, &[]).unwrap()
    });
    w.g.slots[o.slot as usize].set_controller(owner);
    o
}

fn resolve_all(w: &mut World, p: Decision) -> Decision {
    let mut d = p;
    for _ in 0..64 {
        d = decision(w.apply(&d, 0));
        if d.kind == DecisionKind::Priority && w.stack_len() == 0 {
            return d;
        }
    }
    panic!("the resolution never ended");
}

/// `MOVE_SET s0, #3, #1` (cause destroy) spares an indestructible permanent,
/// leaves its bit clear in `s0`, and counts only the two destroyed creatures
/// (CR 702.12b, 701.8a, 400.7j).
#[test]
fn move_set_destroy_spares_indestructible_and_clears_its_bit() {
    let text = "\
FOR_EACH_OBJ r0, #0, #3
SET_ADD s0, r0, #0
NEXT #0
MOVE_SET s0, #3, #1
COUNT_SET r1, s0, #0
LOSE_LIFE ctx.controller, r1
LOAD r2, k12
IN_SET r3, s0, r2
LOAD r4, k13
LOSE_LIFE r4, r3
RET";
    let mut w = World::new(Book::new(text));
    let armed = gx_alloc::check::arm();
    let a = put_in_zone(&mut w, 300, BEAR, 1, zone::battlefield(4));
    let b = put_in_zone(&mut w, 301, BEAR, 2, zone::battlefield(4));
    let post = put_in_zone(&mut w, 302, POST, 3, zone::battlefield(4));
    let d = w.until_cast();
    let caster = d.seat as usize;
    let other = (caster + 1) % 4;
    let life = w.life(caster);
    let other_life = w.life(other);
    w.book.consts[12] = post.to_u32();
    w.book.consts[13] = other as u32;
    let p = decision(w.apply(&d, 1));
    assert_eq!((p.kind, w.stack_len()), (DecisionKind::Priority, 1));
    let _ = resolve_all(&mut w, p);
    assert_eq!(w.zone_of(a), zone::graveyard(1), "ordinary bear destroyed");
    assert_eq!(w.zone_of(b), zone::graveyard(2), "ordinary bear destroyed");
    assert_eq!(
        w.zone_of(post),
        zone::battlefield(4),
        "702.12b: indestructible member stays"
    );
    assert_eq!(w.life(caster), life - 2, "400.7j: two destroyed this way");
    assert_eq!(
        w.life(other),
        other_life,
        "indestructible member's bit is clear in s0"
    );
    assert_eq!(armed.disarm(), 0);
}

/// `MOVE_SET s0, #5, #3` (cause exile) still exiles an indestructible permanent
/// and keeps it in `s0`: CR 702.12b applies to destroy only.
#[test]
fn move_set_exile_moves_indestructible() {
    let text = "\
FOR_EACH_OBJ r0, #0, #3
SET_ADD s0, r0, #0
NEXT #0
MOVE_SET s0, #5, #3
COUNT_SET r1, s0, #0
LOSE_LIFE ctx.controller, r1
RET";
    let mut w = World::new(Book::new(text));
    let armed = gx_alloc::check::arm();
    let a = put_in_zone(&mut w, 300, BEAR, 1, zone::battlefield(4));
    let b = put_in_zone(&mut w, 301, BEAR, 2, zone::battlefield(4));
    let post = put_in_zone(&mut w, 302, POST, 3, zone::battlefield(4));
    let d = w.until_cast();
    let caster = d.seat as usize;
    let life = w.life(caster);
    let p = decision(w.apply(&d, 1));
    assert_eq!((p.kind, w.stack_len()), (DecisionKind::Priority, 1));
    let _ = resolve_all(&mut w, p);
    assert_eq!(w.zone_of(a), zone::exile(4));
    assert_eq!(w.zone_of(b), zone::exile(4));
    assert_eq!(
        w.zone_of(post),
        zone::exile(4),
        "702.12b: exile still moves an indestructible permanent"
    );
    assert_eq!(w.life(caster), life - 3, "all three exiled this way");
    assert_eq!(armed.disarm(), 0);
}

/// `MOVE_SET s0, #3, #1` (cause destroy) skips a member not on the battlefield
/// and leaves its bit clear in `s0` (CR 701.8a).
#[test]
fn move_set_destroy_skips_non_battlefield_member() {
    let text = "\
LOAD r0, k12
SET_ADD s0, r0, #0
LOAD r0, k13
SET_ADD s0, r0, #0
MOVE_SET s0, #3, #1
COUNT_SET r1, s0, #0
LOSE_LIFE ctx.controller, r1
LOAD r2, k13
IN_SET r3, s0, r2
LOAD r4, k14
LOSE_LIFE r4, r3
RET";
    let mut w = World::new(Book::new(text));
    let armed = gx_alloc::check::arm();
    let on_bf = put_in_zone(&mut w, 300, BEAR, 1, zone::battlefield(4));
    let in_hand = put_in_zone(&mut w, 301, BEAR, 2, zone::hand(2));
    let d = w.until_cast();
    let caster = d.seat as usize;
    let other = (caster + 1) % 4;
    let life = w.life(caster);
    let other_life = w.life(other);
    w.book.consts[12] = on_bf.to_u32();
    w.book.consts[13] = in_hand.to_u32();
    w.book.consts[14] = other as u32;
    let p = decision(w.apply(&d, 1));
    assert_eq!((p.kind, w.stack_len()), (DecisionKind::Priority, 1));
    let _ = resolve_all(&mut w, p);
    assert_eq!(w.zone_of(on_bf), zone::graveyard(1));
    assert_eq!(
        w.zone_of(in_hand),
        zone::hand(2),
        "701.8a: card in hand is not a permanent and is not destroyed"
    );
    assert_eq!(w.life(caster), life - 1, "only the permanent was destroyed");
    assert_eq!(w.life(other), other_life, "hand card's bit is clear in s0");
    assert_eq!(armed.disarm(), 0);
}

/// `MOVE_SET s0, #3, #1` (cause destroy) skips a phased-out member: a
/// phased-out permanent is treated as though it does not exist and cannot be
/// destroyed by any cause (CR 702.26b, 701.8a); its bit stays clear in `s0`
/// and no `ZoneMove` row names it.
#[test]
fn move_set_skips_a_phased_out_member() {
    let text = "\
LOAD r0, k12
SET_ADD s0, r0, #0
LOAD r0, k13
SET_ADD s0, r0, #0
LOAD r0, k14
SET_ADD s0, r0, #0
MOVE_SET s0, #3, #1
COUNT_SET r1, s0, #0
LOSE_LIFE ctx.controller, r1
RET";
    let mut w = World::new(Book::new(text));
    let armed = gx_alloc::check::arm();
    let a = put_in_zone(&mut w, 300, BEAR, 1, zone::battlefield(4));
    let b = put_in_zone(&mut w, 301, BEAR, 2, zone::battlefield(4));
    let post = put_in_zone(&mut w, 302, BEAR, 3, zone::battlefield(4));
    w.g.slots[usize::from(post.slot)].status |= status::PHASED_OUT;
    w.log.watch = post.slot;
    let d = w.until_cast();
    let caster = d.seat as usize;
    let life = w.life(caster);
    w.book.consts[12] = a.to_u32();
    w.book.consts[13] = b.to_u32();
    w.book.consts[14] = post.to_u32();
    let p = decision(w.apply(&d, 1));
    assert_eq!((p.kind, w.stack_len()), (DecisionKind::Priority, 1));
    let _ = resolve_all(&mut w, p);
    assert_eq!(w.zone_of(a), zone::graveyard(1), "ordinary bear destroyed");
    assert_eq!(w.zone_of(b), zone::graveyard(2), "ordinary bear destroyed");
    assert_eq!(
        w.zone_of(post),
        zone::battlefield(4),
        "702.26b: a phased-out permanent is not destroyed"
    );
    assert_eq!(w.log.named, 0, "702.26b: no ZoneMove row names it");
    assert_eq!(w.life(caster), life - 2, "400.7j: two destroyed this way");
    assert_eq!(armed.disarm(), 0);
}

/// `MOVE_SET s0, #5, #3` (cause exile) skips a phased-out member too: the
/// cause does not matter, a phased-out permanent cannot be affected at all
/// (CR 702.26b).
#[test]
fn move_set_exile_skips_a_phased_out_member() {
    let text = "\
LOAD r0, k12
SET_ADD s0, r0, #0
LOAD r0, k13
SET_ADD s0, r0, #0
LOAD r0, k14
SET_ADD s0, r0, #0
MOVE_SET s0, #5, #3
COUNT_SET r1, s0, #0
LOSE_LIFE ctx.controller, r1
RET";
    let mut w = World::new(Book::new(text));
    let armed = gx_alloc::check::arm();
    let a = put_in_zone(&mut w, 300, BEAR, 1, zone::battlefield(4));
    let b = put_in_zone(&mut w, 301, BEAR, 2, zone::battlefield(4));
    let post = put_in_zone(&mut w, 302, BEAR, 3, zone::battlefield(4));
    w.g.slots[usize::from(post.slot)].status |= status::PHASED_OUT;
    w.log.watch = post.slot;
    let d = w.until_cast();
    let caster = d.seat as usize;
    let life = w.life(caster);
    w.book.consts[12] = a.to_u32();
    w.book.consts[13] = b.to_u32();
    w.book.consts[14] = post.to_u32();
    let p = decision(w.apply(&d, 1));
    assert_eq!((p.kind, w.stack_len()), (DecisionKind::Priority, 1));
    let _ = resolve_all(&mut w, p);
    assert_eq!(w.zone_of(a), zone::exile(4));
    assert_eq!(w.zone_of(b), zone::exile(4));
    assert_eq!(
        w.zone_of(post),
        zone::battlefield(4),
        "702.26b: a phased-out permanent is not exiled"
    );
    assert_eq!(w.log.named, 0, "702.26b: no ZoneMove row names it");
    assert_eq!(w.life(caster), life - 2, "only the two live bears exiled");
    assert_eq!(armed.disarm(), 0);
}
