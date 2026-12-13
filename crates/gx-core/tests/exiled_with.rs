//! `LINKED_SET` (CR 607.1, 607.2a) through `step` and `apply`: the cards one
//! source object's ability exiled, read back out of the linked-ability pool,
//! with a row of another source under the same link left alone and a row
//! whose card left exile freed. Every run armed: zero allocations.

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Timing};
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

const ROUTINE: u16 = 7;
/// A card with no spell (a land, CR 305.9).
const FIELD: u16 = 3;
/// Ops one generated routine holds: 40 cycles need more than one screen.
const MAX_OPS: usize = 512;

/// Every card is the same spell: free, with eight registers and one set
/// register (`regs` 0x18), and constants the test fills with ObjRefs.
struct Book {
    ops: [Op; MAX_OPS],
    n: usize,
    consts: [u32; 4],
    regs: u8,
}

impl Book {
    fn new(text: &str) -> Self {
        let mut ops = [Op::ZERO; MAX_OPS];
        let n = assemble(text, &mut ops).unwrap() + 1;
        Self {
            ops,
            n,
            consts: [0; 4],
            regs: 0x18,
        }
    }
    fn spell_of(&self) -> Spell<'_> {
        Spell {
            cost: [0; 8],
            additional: [0; 8],
            targets: &[],
            timing: Timing::Instant,
            ops: &self.ops[..self.n],
            consts: &self.consts,
            regs: self.regs,
            routine: ROUTINE,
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
        (card != FIELD).then(|| self.spell_of())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == ROUTINE).then(|| self.spell_of())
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
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, NoLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = NoLog;
        let mut cx =
            Ctx::<J, NoLog, St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }
    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, NoLog, St, StoreRng>(&mut self.g, &mut self.d, &mut NoLog, &mut env).unwrap()
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, NoLog, St, StoreRng>(&mut self.g, &mut self.d, &mut NoLog, &mut env, d.tag, i)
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
    /// The used rows of the links pool, with the row a card is linked in.
    fn used_rows(&self) -> Vec<LinkedAbilityRecord> {
        gx_core::marks::used_rows(&self.g.links_free, self.g.links.len())
            .filter_map(|i| self.g.links.get(i).copied())
            .collect()
    }
    /// Writes a link row of `owner` under `link` with `value`, on the lowest
    /// free row.
    fn write_row(&mut self, owner: u32, link: u16, value: u16) {
        let row = (0..self.g.links.len())
            .find(|&i| {
                self.g
                    .links_free
                    .get(i / 32)
                    .is_some_and(|w| w & (1 << (i % 32)) != 0)
            })
            .expect("a free link row");
        self.g.links[row] = LinkedAbilityRecord { owner, link, value };
        if let Some(w) = self.g.links_free.get_mut(row / 32) {
            *w &= !(1 << (row % 32));
        }
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

/// Puts a card with id `card` onto the battlefield in `slot`, under `seat`.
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

/// Answers every decision (entry 0) until the stack is empty again.
fn resolve_all(w: &mut World, p: Decision) -> Decision {
    let (mut d, mut n) = (p, 0);
    for _ in 0..64 {
        d = decision(w.apply(&d, 0));
        if d.kind == DecisionKind::Priority && w.stack_len() == 0 {
            return d;
        }
        n += 1;
    }
    panic!("the resolution never ended after {n} answers");
}

/// CR 607.2a: `LINK` records the card each `EXILE` made, `LINKED_SET` reads
/// back only the cards this source exiled that are still in exile, and a row
/// whose card left exile is freed in the same batch. A row of another source
/// under the same link is neither collected nor freed. Armed: zero
/// allocations.
#[test]
fn linked_set_reads_this_sources_exiles_and_frees_dead_rows() {
    let text = "\
LOAD r1, k0
EXILE r1
LINK r1, #0
LOAD r2, k1
EXILE r2
LINK r2, #0
MOVE r1, #1, #0
LINKED_SET s0, #0
COUNT_SET r3, s0, #0
LOSE_LIFE ctx.controller, r3
RET";
    let mut w = World::new(Book::new(text));
    let a = put_card(&mut w, 300, 1, 0);
    let b = put_card(&mut w, 301, 1, 0);
    // A row of another source under the same link: `LINK`'s orientation, so
    // its owner is the card it exiled and its value tags that source — here a
    // card that stays an object, so it is a live row of theirs.
    let theirs = put_card(&mut w, 302, 1, 1);
    let their_source = put_card(&mut w, 303, 1, 1);
    // The tag `LINK` writes: the slot and the low four incarnation bits.
    let tag = |o: ObjRef| (o.slot & 0x0FFF) | ((o.incarnation & 0x000F) << 12);
    w.write_row(theirs.to_u32(), 0, tag(their_source));
    w.book.consts = [a.to_u32(), b.to_u32(), 0, 0];
    let d = w.until_cast();
    let caster = d.seat as usize;
    let life = w.life(caster);
    let before = w.used_rows().len();
    let p = decision(w.apply(&d, 1));
    let armed = gx_alloc::check::arm();
    let _ = resolve_all(&mut w, p);
    let allocs = armed.disarm();
    assert_eq!(w.life(caster), life - 1, "only the card still in exile");
    assert_eq!(w.g.slots[a.slot as usize].zone, zone::hand(0), "it left");
    assert_eq!(
        w.g.slots[b.slot as usize].zone,
        zone::exile(4),
        "still there"
    );
    let rows = w.used_rows();
    assert_eq!(
        rows.len(),
        before + 1,
        "the dead row of the card that left exile was freed; the other \
         source's row and this source's live row stay"
    );
    assert!(
        rows.iter().any(|r| r.owner == theirs.to_u32()),
        "another source's row under the same link is left alone"
    );
    assert_eq!(allocs, 0);
}

/// CR 607.2a, 400.7: 40 exile-and-return cycles leave one row, not 40 — each
/// cycle's card is a new object, so the prior cycle's row is dead and the
/// reader frees it. Armed: zero allocations.
#[test]
fn forty_exile_cycles_leave_one_row() {
    let mut text = String::from("LOAD r1, k0\n");
    for _ in 0..40 {
        text.push_str("EXILE r1\nLINK r1, #0\nLINKED_SET s0, #0\nMOVE r1, #3, #0\n");
    }
    text.push_str("RET");
    let mut w = World::new(Book::new(&text));
    let a = put_card(&mut w, 300, 1, 0);
    w.book.consts = [a.to_u32(), 0, 0, 0];
    let armed = gx_alloc::check::arm();
    let d = w.until_cast();
    let p = decision(w.apply(&d, 1));
    let _ = resolve_all(&mut w, p);
    let allocs = armed.disarm();
    assert_eq!(
        w.used_rows().len(),
        1,
        "each cycle's dead row was freed, the last one's card is in a graveyard"
    );
    assert_eq!(allocs, 0);
}

/// CR 607.2a: the pool holds a row per (owner, link); a source with no row
/// collects nothing, so `LINKED_SET` on an empty pool is a bare frame write.
#[test]
fn linked_set_with_no_row_collects_nothing() {
    let text = "\
LINKED_SET s0, #0
COUNT_SET r3, s0, #0
LOSE_LIFE ctx.controller, r3
RET";
    let mut w = World::new(Book::new(text));
    let _ = put_card(&mut w, 300, 1, 0);
    let armed = gx_alloc::check::arm();
    let d = w.until_cast();
    let caster = d.seat as usize;
    let life = w.life(caster);
    let p = decision(w.apply(&d, 1));
    let _ = resolve_all(&mut w, p);
    let allocs = armed.disarm();
    assert_eq!(w.life(caster), life);
    assert_eq!(w.used_rows().len(), 0);
    assert_eq!(allocs, 0);
}

/// Fills `filler` rows with live rows of another source under link 0, then
/// has this source exile a card, link it and read it back. Armed: zero
/// allocations. Returns whether the read found the card.
fn reads_after_filler(filler: usize) -> bool {
    let text = "\
LOAD r1, k0
EXILE r1
LINK r1, #0
LINKED_SET s0, #0
COUNT_SET r3, s0, #0
LOSE_LIFE ctx.controller, r3
RET";
    let mut w = World::new(Book::new(text));
    let a = put_card(&mut w, 300, 1, 0);
    let theirs = put_card(&mut w, 302, 1, 1);
    let their_source = put_card(&mut w, 303, 1, 1);
    let tag = |o: ObjRef| (o.slot & 0x0FFF) | ((o.incarnation & 0x000F) << 12);
    for _ in 0..filler {
        w.write_row(theirs.to_u32(), 0, tag(their_source));
    }
    w.book.consts = [a.to_u32(), 0, 0, 0];
    let d = w.until_cast();
    let caster = d.seat as usize;
    let life = w.life(caster);
    let p = decision(w.apply(&d, 1));
    let armed = gx_alloc::check::arm();
    let _ = resolve_all(&mut w, p);
    let allocs = armed.disarm();
    assert_eq!(allocs, 0);
    assert_eq!(
        w.used_rows().len(),
        filler + 1,
        "no row of the other source was freed"
    );
    w.life(caster) == life - 1
}

/// CR 607.2a: the source's own row lies past the first 128 used rows.
#[test]
fn linked_set_reads_a_row_past_the_first_128() {
    assert!(reads_after_filler(140), "the card exiled was not found");
}

/// CR 607.2a: the source's own row is the last row of the pool.
#[test]
fn linked_set_reads_the_last_row_of_the_pool() {
    let w = World::new(Book::new("RET"));
    let rows = w.g.links.len();
    assert!(rows > 128, "the pool is larger than 128 rows");
    assert!(
        reads_after_filler(rows - 1),
        "the card exiled was not found"
    );
}
