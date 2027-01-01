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
    fn links_cards(&self) -> bool {
        true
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

/// Moves `o` to zone `to`.
fn away(w: &mut World, o: ObjRef, to: u8) -> ObjRef {
    w.with(|cx| {
        let b = cx.batch().unwrap();
        let to = pack_dest(to, Pos::Bottom);
        let ev = Event::zone_move(b, o.to_u32(), to, Cause::Effect);
        cx.emit_with(&ev, &[]).unwrap()
    })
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
/// back only the cards this source exiled that are still in exile. A row of
/// another source under the same link is neither collected nor freed. Once the
/// spell is gone nothing reads its rows, and both are freed (CR 400.7). Armed: zero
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
    // its owner is the card it exiled and its value tags that source, a
    // card that stays an object, so it is a live row of theirs.
    let theirs = put_card(&mut w, 302, 1, 1);
    let theirs = away(&mut w, theirs, zone::exile(4));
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
    assert_eq!(rows.len(), before, "both rows of the spell were freed");
    assert!(
        rows.iter().any(|r| r.owner == theirs.to_u32()),
        "another source's row under the same link is left alone"
    );
    assert_eq!(allocs, 0);
}

/// CR 113.7a, 400.7, 607.2a, 603.7d: a row of an exiler that left stays while something that waits has
/// that exiler as its source, here a delayed trigger, and its card is in exile. Then it is freed.
#[test]
fn a_link_of_a_gone_exiler_ends_with_the_last_ability_that_can_read_it() {
    let mut w = World::new(Book::new("LINKED_SET s0, #0\nRET"));
    let [by, held, freed] = [300, 301, 302].map(|s| put_card(&mut w, s, FIELD, 1));
    let [held, freed] = [held, freed].map(|o| away(&mut w, o, zone::exile(4)));
    let tag = (by.slot & 0x0FFF) | ((by.incarnation & 0x000F) << 12);
    w.write_row(held.to_u32(), 0, tag);
    w.write_row(freed.to_u32(), 0, tag);
    away(&mut w, by, zone::graveyard(1));
    away(&mut w, freed, zone::graveyard(1));
    // A record that no event of this test fires.
    w.g.delayed[0].source = by.to_u32();
    w.g.delayed[0].expires = 0xFFFF;
    w.g.delayed_free[0] &= !1;
    let owners = |w: &World| w.used_rows().iter().map(|r| r.owner).collect::<Vec<_>>();
    let d = w.until_cast();
    assert_eq!(owners(&w), [held.to_u32()]);
    w.g.delayed_free[0] |= 1;
    let p = decision(w.apply(&d, 1));
    let armed = gx_alloc::check::arm();
    let _ = resolve_all(&mut w, p);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(owners(&w), []);
}

/// CR 607.2a: more exiles than the pool has rows, each of a source and a card that both left since and
/// no reader ever ran: the next link takes a dead row, and the one card still in exile keeps its own.
#[test]
fn a_long_game_does_not_fill_the_pool_with_links_of_gone_exilers() {
    let mut w = World::new(Book::new("RET"));
    let rows = w.g.links.len() as u32;
    let go = |w: &mut World, o: u32, to: u8, cause: Cause| {
        w.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, o, pack_dest(to, Pos::Bottom), cause).with_b(u32::from(FIELD));
            cx.emit_with(&ev, &[]).unwrap().to_u32()
        })
    };
    let link = |w: &mut World, card: u32, by: u32| {
        w.with(|cx| {
            let b = cx.batch().unwrap();
            let tag = gx_state::event::emit::link_tag(by);
            let ev = Event::new(K::LinkSet, b).with_a(card).with_b(u32::from(tag) << 16);
            cx.emit_with(&ev, &[]).unwrap();
        });
    };
    let (exile, field) = (zone::exile(4), zone::battlefield(4));
    let kept = go(&mut w, 300, exile, Cause::Create);
    let mut by = go(&mut w, 301, field, Cause::Create);
    let mut card = go(&mut w, 302, exile, Cause::Create);
    link(&mut w, kept, by);
    let armed = gx_alloc::check::arm();
    for _ in 0..2 * rows {
        link(&mut w, card, by);
        for o in [&mut by, &mut card] {
            *o = go(&mut w, *o, zone::graveyard(0), Cause::Effect);
        }
        by = go(&mut w, by, field, Cause::Effect);
        card = go(&mut w, card, exile, Cause::Effect);
    }
    assert_eq!(armed.disarm(), 0);
    let used = gx_core::marks::used_rows(&w.g.links_free, w.g.links.len());
    assert_eq!(used.count(), rows as usize);
    assert!(w.used_rows().iter().any(|r| r.owner == kept));
}

/// CR 607.2a, 400.7: 40 exile-and-return cycles leave no row: each cycle's card is
/// a new object by then. Armed: zero allocations.
#[test]
fn forty_exile_cycles_leave_no_row() {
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
        0,
        "each cycle's dead row was freed"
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
    let theirs = away(&mut w, theirs, zone::exile(4));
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
        filler,
        "the spell's own row was freed, and no other"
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

mod linked_cards {
    use super::*;
    use gx_compile::filter::Subtypes;
    use gx_compile::layout::{self, Row, types};
    use gx_core::control::cast;
    use gx_core::legal::{self, class, code, operand};
    use gx_front::{fields, json::parse, lower::ability::ability};
    use gx_ir::{card::Card, filter::CardType};
    use gx_prog::{op::Opcode, spell::Trigger};
    use gx_view::ce::part::features::Features;

    const WARD: u16 = 10;
    const IMP: u16 = 11;
    const UNMAKE: u16 = 12;
    const BEAR: u16 = 13;
    const PLAIN: u16 = 14;

    const WARD_ETB: &str = r#"{"kind":"Triggered","args":{"event":{"ZoneChange":{"from":null,"objects":{"args":{"kind":"Source"},"kind":"SameObject"},"to":"Battlefield"}},"intervening_if":null,"limits":{"per_turn":null,"total":null},"announcement":{"modes":null,"targets":[{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},"distribute":null,"filter":{"args":"Creature","kind":"CardType"},"kind":{"Object":{"kind":"Permanent","zones":["Battlefield"]}},"players":null,"slot":0}]},"body":{"instructions":[{"args":{"operation":{"args":{"destination":{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}},"objects":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"},"qualifiers":[]},"kind":"Move"},"result":4294967295},"kind":"Effect"}]}}}"#;
    const WARD_LTB: &str = r#"{"kind":"Triggered","args":{"event":{"Object":{"event":"LeavesBattlefield","objects":{"args":{"kind":"Source"},"kind":"SameObject"}}},"intervening_if":null,"limits":{"per_turn":null,"total":null},"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"operation":{"args":{"destination":{"Battlefield":{"arrival":{"controller":null,"counters":[],"states":[],"tapped":false},"controller":"Owner"}},"objects":{"args":{"filter":{"args":{"kind":"Source"},"kind":"ExiledWith"},"kind":"Card","scope":{"Shared":"Exile"}},"kind":"Zone"},"qualifiers":[]},"kind":"Move"},"result":4294967295},"kind":"Effect"}]}}}"#;
    const IMP_ETB: &str = r#"{"kind":"Triggered","args":{"event":{"ZoneChange":{"from":null,"objects":{"args":{"kind":"Source"},"kind":"SameObject"},"to":"Battlefield"}},"intervening_if":null,"limits":{"per_turn":null,"total":null},"announcement":{"modes":null,"targets":[{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},"distribute":null,"filter":{"kind":"Any"},"kind":"Player","players":{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"},"slot":0}]},"body":{"instructions":[{"args":{"operation":{"args":{"objects":{"args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{"players":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"},"zone":"Hand"}}},"kind":"Zone"}},"kind":"Reveal"},"result":0},"kind":"Effect"},{"args":{"operation":{"args":{"constraints":[],"count":{"AsManyAsCan":{"args":1,"kind":"Constant"}},"objects":{"args":{"filter":{"args":[{"args":{"args":"Land","kind":"CardType"},"kind":"Not"},{"args":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"},"kind":"OwnedBy"}],"kind":"AllOf"},"objects":{"args":{"objects":{"args":0,"kind":"Observed"},"zone":"Hand"},"kind":"InZone"}},"kind":"Matching"},"player":{"kind":"AbilityController"}},"kind":"ChooseObjects"},"result":1},"kind":"Effect"},{"args":{"operation":{"args":{"destination":{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}},"objects":{"args":1,"kind":"Selected"},"qualifiers":[]},"kind":"Move"},"result":4294967295},"kind":"Effect"}]}}}"#;
    const IMP_LTB: &str = r#"{"kind":"Triggered","args":{"event":{"Object":{"event":"LeavesBattlefield","objects":{"args":{"kind":"Source"},"kind":"SameObject"}}},"intervening_if":null,"limits":{"per_turn":null,"total":null},"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"operation":{"args":{"destination":{"OwnersHand":{"counters":[],"states":[]}},"objects":{"args":{"filter":{"args":{"kind":"Source"},"kind":"ExiledWith"},"kind":"Card","scope":{"Shared":"Exile"}},"kind":"Zone"},"qualifiers":[]},"kind":"Move"},"result":4294967295},"kind":"Effect"}]}}}"#;
    const UNMAKE_SP: &str = r#"{"kind":"Spell","args":{"announcement":{"modes":null,"targets":[{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},"distribute":null,"filter":{"kind":"Any"},"kind":{"Object":{"kind":"Permanent","zones":["Battlefield"]}},"players":null,"slot":0}]},"body":{"instructions":[{"args":{"operation":{"args":{"objects":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"},"regeneration":true},"kind":"Destroy"},"result":4294967295},"kind":"Effect"}]}}}"#;

    struct Book2([Row; 3]);
    impl Book2 {
        fn new() -> Self {
            let st = Subtypes::default();
            let mk = |t, pt, abs: &[(&str, bool)]| {
                let abilities = abs
                    .iter()
                    .map(|&(s, check)| {
                        let v = parse(s.as_bytes()).unwrap();
                        let (res, ledger) = fields::armed(&v, || ability(&v));
                        if check {
                            assert!(ledger.unread(&v).is_empty(), "{:?}", ledger.unread(&v));
                        }
                        res.unwrap()
                    })
                    .collect();
                let card = Card {
                    types: vec![t],
                    pt,
                    abilities,
                    ..Card::default()
                };
                layout::compile(&card, &st).unwrap()
            };
            let rows = [
                mk(
                    CardType::Enchantment,
                    None,
                    &[(WARD_ETB, true), (WARD_LTB, true)],
                ),
                mk(
                    CardType::Creature,
                    Some((1, 1)),
                    &[(IMP_ETB, true), (IMP_LTB, false)],
                ),
                mk(CardType::Instant, None, &[(UNMAKE_SP, false)]),
            ];
            for op in [Opcode::ChooseObjs, Opcode::MoveSet, Opcode::Link] {
                assert!(
                    rows[1].triggers[0]
                        .ops
                        .iter()
                        .any(|o| o.code() == op as u16)
                );
            }
            Self(rows)
        }
        fn sp(&self, i: usize) -> Spell<'_> {
            let r = &self.0[i];
            Spell {
                timing: r.timing,
                targets: &r.targets,
                ops: &r.ops,
                consts: &r.words,
                regs: r.regs.max(1),
                routine: 90 + i as u16,
                ..Spell::EMPTY
            }
        }
        fn tr(&self, idx: usize, i: usize) -> Trigger<'_> {
            let t = &self.0[idx].triggers[i];
            let effect = Spell {
                targets: &t.targets,
                ops: &t.ops,
                consts: &t.words,
                regs: t.regs.max(4) | 0x10,
                routine: 100 + (idx * 2 + i) as u16,
                ..Spell::EMPTY
            };
            Trigger {
                on: t.on,
                seat: t.seat,
                this: t.this,
                filter: t.filter,
                effect,
            }
        }
    }
    impl Program for Book2 {
        fn face(&self, c: u16, _: u8) -> Face {
            let (types, pt) = match c {
                WARD => (types::ENCHANTMENT, 0),
                IMP => (types::CREATURE, 1),
                UNMAKE => (types::INSTANT, 0),
                BEAR => (types::CREATURE, 2),
                PLAIN => (types::LAND, 0),
                _ => (0, 0),
            };
            Face {
                types,
                power: pt,
                toughness: pt,
                name: u32::from(c),
                ..Face::default()
            }
        }
        fn statics(&self, _: u16, _: u8) -> &[Static] {
            &[]
        }
        fn part(&self, _: u16, _: u8) -> Option<Part> {
            None
        }
        fn features(&self) -> Features {
            Features {
                triggers: true,
                ..Features::NONE
            }
        }
        fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
            (WARD..=UNMAKE)
                .contains(&c)
                .then(|| self.sp(usize::from(c - WARD)))
        }
        fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
            (90..93).contains(&r).then(|| self.sp(usize::from(r - 90)))
        }
        fn trigger(&self, c: u16, _: u8, i: u8) -> Option<Trigger<'_>> {
            ((c == WARD || c == IMP) && i < 2)
                .then(|| self.tr(usize::from(c - WARD), usize::from(i)))
        }
        fn trigger_by_routine(&self, r: u16) -> Option<Trigger<'_>> {
            (100..104)
                .contains(&r)
                .then(|| self.tr(usize::from(r - 100) / 2, usize::from(r - 100) % 2))
        }
    }

    struct Game {
        g: Box<St>,
        d: Box<Dv>,
        x: Box<Scratch>,
        book: Book2,
        next: u32,
    }
    impl Game {
        fn new() -> Self {
            let mut m = Self {
                g: Box::new(St::EMPTY),
                d: Box::new(Dv::ZERO),
                x: Box::new(Scratch::ZERO),
                book: Book2::new(),
                next: 300,
            };
            m.g.set_rng(&Xoshiro256::from_seed(5));
            let decks: [&[u16]; 4] = [&[PLAIN; 20]; 4];
            m.with(|cx| {
                game::start(
                    cx,
                    &Setup {
                        decks: &decks,
                        life: 20,
                        format: 0,
                    },
                )
                .unwrap()
            });
            m
        }
        fn run<R>(
            &mut self,
            f: impl FnOnce(&mut St, &mut Dv, &mut NoLog, &mut Env<'_, StoreRng>) -> R,
        ) -> R {
            let (mut src, mut log) = (StoreRng, NoLog);
            let mut env = Env::new(&mut src, &self.book, &mut *self.x);
            f(&mut self.g, &mut self.d, &mut log, &mut env)
        }
        fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, dyn FullLog, St, StoreRng>) -> R) -> R {
            self.run(|g, d, log, env| f(&mut Ctx::new(g, d, log, env)))
        }
        fn put(&mut self, card: u16, owner: u8, z: u8, ctrl: u8) -> ObjRef {
            let slot = self.next;
            self.next += 1;
            let o = self.with(|cx| {
                let b = cx.batch().unwrap();
                let ev = Event::zone_move(b, slot, pack_dest(z, Pos::Bottom), Cause::Create)
                    .with_b(u32::from(card))
                    .with_seat(owner);
                cx.emit_with(&ev, &[]).unwrap()
            });
            self.g.slots[usize::from(o.slot)].set_owner(owner);
            self.g.slots[usize::from(o.slot)].set_controller(ctrl);
            o
        }
        fn apply(&mut self, d: &Decision, i: u16) -> Decision {
            decision(self.run(|g, dv, log, env| {
                apply::<J, dyn FullLog, St, StoreRng>(g, dv, log, env, d.tag, i).unwrap()
            }))
        }
        fn actions(&mut self, d: &Decision) -> Vec<u32> {
            (0..d.count)
                .map(|i| {
                    self.with(|cx| {
                        let f = cx.frame(d.frame).unwrap();
                        legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
                    })
                })
                .collect()
        }
        fn pick(&mut self, d: &Decision, want: u32) -> Decision {
            let i = self.actions(d).iter().position(|&a| a == want).unwrap() as u16;
            self.apply(d, i)
        }
        fn main1(&mut self) -> Decision {
            let mut d =
                decision(self.run(|g, dv, log, env| {
                    step::<J, dyn FullLog, St, StoreRng>(g, dv, log, env).unwrap()
                }));
            while !(d.kind == DecisionKind::Priority
                && d.seat == 0
                && self.g.turn_plan.active == 0
                && self.g.turn_plan.cursor == gx_core::control::step::id::MAIN1)
            {
                d = self.apply(&d, 0);
            }
            d
        }
        fn cast(&mut self, d: &Decision, o: ObjRef) -> Decision {
            self.pick(d, code(class::CAST, cast::operand(o.slot, 0, 0)))
        }
        fn until_choose(&mut self, mut d: Decision) -> Decision {
            while d.kind != DecisionKind::Choose {
                d = self.apply(&d, 0);
            }
            d
        }
        fn drain(&mut self, mut d: Decision, pick: Option<u32>) -> Decision {
            while !(d.kind == DecisionKind::Priority
                && self.g.zones[zone::stack(4) as usize].len == 0)
            {
                d = if d.kind == DecisionKind::Choose {
                    self.pick(&d, pick.unwrap())
                } else {
                    self.apply(&d, 0)
                };
            }
            d
        }
    }

    fn obj(o: ObjRef) -> u32 {
        code(class::CHOOSE, u32::from(o.slot) + operand::OBJECT_BASE)
    }

    #[test]
    fn banish_ward_returns_under_owner_and_ltb_before_etb_keeps_exiled() {
        let mut m = Game::new();
        let bf = zone::battlefield(4);
        let (bear, ward, ward2, u1, u2) = (
            m.put(BEAR, 1, bf, 2),
            m.put(WARD, 0, zone::hand(0), 0),
            m.put(WARD, 0, zone::hand(0), 0),
            m.put(UNMAKE, 0, zone::hand(0), 0),
            m.put(UNMAKE, 0, zone::hand(0), 0),
        );
        let d = m.main1();
        let d = m.cast(&d, ward);
        let d = m.drain(d, Some(obj(bear)));
        assert_eq!(m.g.slots[usize::from(bear.slot)].zone, zone::exile(4));
        let d = m.cast(&d, u1);
        let d = m.drain(d, Some(obj(ward)));
        assert_eq!(m.g.slots[usize::from(bear.slot)].zone, bf);
        assert_eq!(m.g.slots[usize::from(bear.slot)].controller(), 1);
        // CR 607.2a: Banish Ward leaves before ETB resolves -> bear stays exiled.
        let d = m.cast(&d, ward2);
        let d = m.until_choose(d);
        let d = m.pick(&d, obj(bear));
        let d = m.cast(&d, u2);
        let _ = m.drain(d, Some(obj(ward2)));
        assert_eq!(m.g.slots[usize::from(bear.slot)].zone, zone::exile(4));
    }

    #[test]
    fn thought_imp_reveals_hand_exiles_nonland_and_returns_to_owners_hand() {
        let mut m = Game::new();
        let (land, c1, c2, imp, u1) = (
            m.put(PLAIN, 1, zone::hand(1), 1),
            m.put(BEAR, 1, zone::hand(1), 1),
            m.put(BEAR, 1, zone::hand(1), 1),
            m.put(IMP, 0, zone::hand(0), 0),
            m.put(UNMAKE, 0, zone::hand(0), 0),
        );
        let d = m.main1();
        let d = m.cast(&d, imp);
        let d = m.until_choose(d);
        let d = m.pick(&d, code(class::CHOOSE, 1));
        let d = m.until_choose(d);
        assert_eq!(d.seat, 0);
        let acts = m.actions(&d);
        assert!(acts.contains(&obj(c1)) && acts.contains(&obj(c2)) && !acts.contains(&obj(land)));
        let d = m.pick(&d, obj(c1));
        let d = m.drain(d, None);
        assert_eq!(m.g.slots[usize::from(c1.slot)].zone, zone::exile(4));
        assert_eq!(m.g.slots[usize::from(c2.slot)].zone, zone::hand(1));
        let d = m.cast(&d, u1);
        let _ = m.drain(d, Some(obj(imp)));
        assert_eq!(m.g.slots[usize::from(c1.slot)].zone, zone::hand(1));
    }
}
