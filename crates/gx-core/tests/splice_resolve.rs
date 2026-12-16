//! A spliced spell's resolution (CR 702.47c, 702.47d, 608.2b, 612.10, 707.2).
//! No cast path splices yet: each test casts a spell whose cast-time row asks
//! for every target, then writes the `SPLICE_i` marks and the `spliced` fact.

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::marks::link;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Target, Timing};
use gx_state::event::{EmitStore, Event, EventKind as K, designation as des, mana};
use gx_state::journal::{FullLog, FullLogError, FullMark, Full};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;

const PLAYER: Target = Target {
    zones: 0,
    types: 0,
    players: true,
    filter: gx_prog::filter::Filter::ANY,
    gift_only: false,
    kicked_only: false,
};
const PERMANENT: Target = Target { zones: 1 << 2, players: false, ..PLAYER };

/// One spell text: its ops and target specs, under routine `routine`.
struct Text {
    ops: [Op; 8],
    n: usize,
    targets: &'static [Target],
    routine: u16,
}

impl Text {
    fn new(src: &str, targets: &'static [Target], routine: u16) -> Self {
        let mut ops = [Op::ZERO; 8];
        let n = assemble(src, &mut ops).unwrap() + 1;
        Self { ops, n, targets, routine }
    }
    fn spell(&self) -> Spell<'_> {
        Spell {
            cost: [0, 0, 0, 1, 0, 0, 0, 1],
            targets: self.targets,
            timing: Timing::Instant,
            ops: &self.ops[..self.n],
            regs: 1,
            routine: self.routine,
            ..Spell::EMPTY
        }
    }
}

/// Card 1 is the main spell (its cast-time row lists every target of every
/// part), cards 2 and 3 are the spliced ones.
struct Book {
    cast: &'static [Target],
    texts: [Text; 3],
}

impl Program for Book {
    fn face(&self, _: u16, _: u8) -> Face {
        Face { power: 1, toughness: 1, ..Face::default() }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        let t = self.texts.get(usize::from(card).checked_sub(1)?)?;
        Some(if card == 1 { Spell { targets: self.cast, ..t.spell() } } else { t.spell() })
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.texts.iter().find(|t| t.routine == r).map(Text::spell)
    }
}

/// Every `LoseLife` of the game, in order: (seat, amount).
#[derive(Default)]
struct Rec(Vec<(u8, u32)>);
impl FullLog for Rec {
    fn append(&mut self, e: &Event) {
        if e.event_kind() == Some(K::LoseLife) {
            self.0.push((e.seat(), e.b));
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

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    log: Rec,
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

impl World {
    fn new(book: Book) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
            log: Rec::default(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(3));
        let decks: [&[u16]; 4] = [&[1; 20]; 4];
        let setup = Setup { decks: &decks, life: 20, format: 0 };
        w.with(|cx| game::start(cx, &setup).unwrap());
        w
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Full, Rec, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx = Ctx::new(&mut *self.g, &mut *self.d, &mut self.log, &mut env);
        f(&mut cx)
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<Full, Rec, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env, d.tag, i).unwrap()
    }
    /// Passes until a priority decision lists a cast, adding mana for all.
    fn until_cast(&mut self) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut o = step::<Full, Rec, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env).unwrap();
        for _ in 0..2000 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority {
                if d.count > 1 {
                    return d;
                }
                self.with(|cx| {
                    let b = cx.batch().unwrap();
                    for (seat, (ty, n)) in (0..4).flat_map(|s| [(s, (3u8, 1u8)), (s, (5, 2))]) {
                        let key = mana::key(0, ty, mana::GENERIC);
                        let ev = Event::new(K::AddMana, b).with_seat(seat).with_c(mana::word(key, n));
                        cx.emit_with(&ev, &[]).unwrap();
                    }
                });
            }
            o = self.apply(&d, 0);
        }
        panic!("no cast offered");
    }
    fn stack_len(&self) -> usize {
        self.g.zones[zone::stack(4) as usize].len as usize
    }
    /// Moves `o` to `to`; a card of seat 3's library when `o` is none.
    fn put(&mut self, o: Option<ObjRef>, to: u8) -> ObjRef {
        self.with(|cx| {
            let r = cx.g.regions();
            let s = zone::segment(r.order, r.zones, r.index, zone::library(3))[0];
            let o = o.unwrap_or(ObjRef { slot: s, incarnation: r.slots[s as usize].incarnation });
            let (b, to) = (cx.batch().unwrap(), pack_dest(to, Pos::Top));
            cx.emit_with(&Event::zone_move(b, o.to_u32(), to, Cause::Effect), &[]).unwrap()
        })
    }
    /// Casts card 1 answering each target decision with the given entry, and
    /// splices `cards` onto it in that order. Returns the priority decision.
    fn cast_spliced(&mut self, picks: &[u16], cards: &[u16]) -> (Decision, ObjRef) {
        let d = self.until_cast();
        let mut o = self.apply(&d, 1);
        for &p in picks {
            let t = decision(o);
            assert_eq!(t.kind, DecisionKind::Choose);
            o = self.apply(&t, p);
        }
        let p = decision(o);
        assert_eq!((p.kind, self.stack_len()), (DecisionKind::Priority, 1));
        let spell = self.with(|cx| {
            let r = cx.g.regions();
            let s = zone::segment(r.order, r.zones, r.index, zone::stack(4))[0];
            ObjRef { slot: s, incarnation: r.slots[s as usize].incarnation }
        });
        self.with(|cx| {
            let b = cx.batch().unwrap();
            for (i, &c) in cards.iter().enumerate() {
                let id = u32::from(link::SPLICE.0) + i as u32;
                let ev = Event::new(K::LinkSet, b).with_a(spell.to_u32()).with_b(id | u32::from(c) << 16);
                cx.emit_with(&ev, &[]).unwrap();
            }
            let ev = Event::new(K::Designate, b)
                .with_a(spell.to_u32())
                .with_c(u32::from(des::SPLICED) | (1 + cards.len() as u32) << 8);
            cx.emit_with(&ev, &[]).unwrap();
        });
        (p, spell)
    }
    /// Everyone passes until the stack is empty.
    fn resolve(&mut self, mut d: Decision) {
        for _ in 0..64 {
            if d.kind == DecisionKind::Priority && self.stack_len() == 0 {
                return;
            }
            d = decision(self.apply(&d, 0));
        }
        panic!("the resolution never ended");
    }
    fn marks(&mut self) -> usize {
        let r = self.g.regions();
        gx_core::marks::used_rows(r.links_free, r.links.len())
            .filter(|&i| r.links.get(i).is_some_and(|l| (link::SPLICE.0..=link::SPLICE.1).contains(&l.link)))
            .count()
    }
}

const LOSE: [&str; 3] = ["LOSE_LIFE r0, #3\nRET", "LOSE_LIFE r0, #2\nRET", "LOSE_LIFE r0, #5\nRET"];
static ALL_PLAYERS: [Target; 3] = [PLAYER; 3];
static P1: [Target; 1] = [PLAYER];

fn book(cast: &'static [Target], specs: [&'static [Target]; 3], src: [&str; 3]) -> Book {
    let t = |i: usize| Text::new(src[i], specs[i], 7 + i as u16);
    Book { cast, texts: [t(0), t(1), t(2)] }
}

/// CR 702.47b, 612.10: the main text runs, then each spliced text in the
/// order chosen (mark order, not card order), each on its own targets, as the
/// spell; the marks are spent and the spell goes to the graveyard (608.2n).
#[test]
fn a_spliced_spell_runs_its_text_then_each_part_in_mark_order() {
    let mut w = World::new(book(&ALL_PLAYERS, [&P1, &P1, &P1], LOSE));
    let (p, spell) = w.cast_spliced(&[0, 1, 2], &[3, 2]);
    assert_eq!(w.marks(), 2);
    w.resolve(p);
    // Main on seat 0; card 3 (first marked) on seat 1; card 2 on seat 2.
    assert_eq!(w.log.0, [(0, 3), (1, 5), (2, 2)]);
    assert_eq!(w.marks(), 0, "each mark cleared as its part started");
    assert_eq!(w.g.slots[spell.slot as usize].zone, zone::graveyard(w.g.slots[spell.slot as usize].owner() as usize));
    assert_eq!(w.g.targets_free, St::EMPTY.targets_free, "the targets run was released");
}

/// CR 608.2b, 702.47d: a part with no legal target does nothing; the rest resolve.
#[test]
fn a_part_with_no_legal_target_does_nothing_while_the_rest_resolve() {
    static CAST: [Target; 3] = [PLAYER, PERMANENT, PLAYER];
    static GONE: [Target; 1] = [PERMANENT];
    let src = [LOSE[0], "DESTROY r0\nRET", LOSE[2]];
    let mut w = World::new(book(&CAST, [&P1, &GONE, &P1], src));
    let perm = w.put(None, zone::battlefield(4));
    let (p, _) = w.cast_spliced(&[0, 0, 2], &[2, 3]);
    w.put(Some(perm), zone::graveyard(3));
    w.resolve(p);
    assert_eq!(w.log.0, [(0, 3), (2, 5)]);
}

/// CR 702.47d, 608.2b: no legal target in any part, no resolution; one legal
/// target anywhere is enough.
#[test]
fn a_spliced_spell_whose_every_target_is_illegal_does_not_resolve() {
    static ALL_GONE: [Target; 2] = [PERMANENT, PERMANENT];
    static MIXED: [Target; 2] = [PERMANENT, PLAYER];
    static PERM: [Target; 1] = [PERMANENT];
    let src = ["LOSE_LIFE ctx.controller, #3\nRET", "DESTROY r0\nRET", LOSE[2]];
    for (cast, part, card, picks, want) in [
        (&ALL_GONE, &PERM, 2, [0, 0], false),
        (&MIXED, &P1, 3, [0, 2], true),
    ] {
        let specs: [&[Target]; 3] = [&PERM, part, part];
        let mut w = World::new(book(cast, specs, src));
        let (a, b) = (w.put(None, zone::battlefield(4)), w.put(None, zone::battlefield(4)));
        let (p, spell) = w.cast_spliced(&picks, &[card]);
        let seat = p.seat;
        w.put(Some(a), zone::graveyard(3));
        if !want {
            w.put(Some(b), zone::graveyard(3));
        }
        w.resolve(p);
        let owner = w.g.slots[spell.slot as usize].owner() as usize;
        assert_eq!(w.g.slots[spell.slot as usize].zone, zone::graveyard(owner));
        let ran = [(seat, 3), (2, 5)];
        assert_eq!(w.log.0, if want { &ran[..] } else { &[] }, "{card}");
    }
}

/// CR 707.2, 612.10: splice is no copiable value: a copy has no `spliced`
/// fact and no mark, so it resolves its own text only.
#[test]
fn a_copy_of_a_spliced_spell_has_no_part() {
    let mut w = World::new(book(&ALL_PLAYERS, [&P1, &P1, &P1], LOSE));
    let (p, spell) = w.cast_spliced(&[0, 1, 2], &[2, 3]);
    let copy = w.with(|cx| {
        let r = cx.g.regions();
        let at = r.free.iter().enumerate().find(|(_, w)| **w != 0).map(|(i, w)| i * 32 + w.trailing_zeros() as usize).unwrap();
        let o = ObjRef { slot: at as u16, incarnation: r.slots[at].incarnation };
        let b = cx.batch().unwrap();
        cx.emit_with(&Event::new(K::CopyStack, b).with_a(o.to_u32()).with_b(spell.to_u32()).with_seat(0), &[]).unwrap();
        o
    });
    let word = w.g.facts[copy.slot as usize];
    assert_eq!(gx_state::facts::get(word, gx_state::facts::SPLICED), 0);
    assert_eq!(w.marks(), 2, "the original's marks only");
    w.resolve(p);
    // The copy (top of the stack) runs the main text alone; then the original.
    assert_eq!(w.log.0, [(0, 3), (0, 3), (1, 2), (2, 5)]);
}
