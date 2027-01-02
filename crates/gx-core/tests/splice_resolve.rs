//! A spliced spell's resolution (CR 702.47c, 702.47d, 608.2b, 612.10, 707.2).
//! No cast path splices yet: each test casts a spell whose cast-time row asks
//! for every target, then writes the `SPLICE_i` marks and the `spliced` fact.

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, Topic, apply, step};
use gx_core::exec::{Context, Exec, Routine, Work};
use gx_core::marks::link;
use gx_prog::casting::{Casting, flag as cflag};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Target, Timing};
use gx_state::event::{EmitDerived, EmitStore, Event, EventKind as K, designation as des, facet, mana};
use gx_state::journal::{FullLog, FullLogError, FullMark, Full};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static, layout, split};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

const PLAYER: Target = Target {
    zones: 0,
    types: 0,
    players: true,
    filter: gx_prog::filter::Filter::ANY,
    gift_only: false,
    kicked_only: false,
    unkicked_only: false,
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
    splices: [Option<Casting>; 3],
    arcane: bool,
    /// The halves of card 1, a split card with fuse; its fused spell is then `texts[0]`.
    halves: Option<[Text; 2]>,
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let types = if card != 9 && self.splices.iter().any(Option::is_some) { 1 << 6 } else { 0 };
        Face { power: 1, toughness: 1, types, ..Face::default() }
    }
    fn subtypes(&self, card: u16, _: u8) -> gx_prog::filter::Subtypes {
        if self.arcane && card == 1 { [7, 0, 0, 0, 0, 0] } else { [0; gx_prog::filter::SUBTYPE_CELLS] }
    }
    fn features(&self) -> Features {
        Features { faces: self.halves.is_some(), ..Features::NONE }
    }
    fn layout(&self, card: u16) -> u8 {
        if self.halves.is_some() && card == 1 { layout::SPLIT } else { layout::NORMAL }
    }
    fn split_flags(&self, _: u16) -> u8 {
        split::FUSE
    }
    fn has_casting(&self) -> bool {
        self.splices.iter().any(Option::is_some)
    }
    fn casting(&self, card: u16, _: u8) -> &[Casting] {
        let Some(Some(c)) = usize::from(card).checked_sub(1).and_then(|i| self.splices.get(i)) else {
            return &[];
        };
        core::slice::from_ref(c)
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        if let (Some(h), 1, 1 | 2) = (&self.halves, card, face) {
            return h.get(usize::from(face) - 1).map(Text::spell);
        }
        let t = self.texts.get(usize::from(card).checked_sub(1)?)?;
        Some(if card == 1 { Spell { targets: self.cast, ..t.spell() } } else { t.spell() })
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        let halves = self.halves.iter().flatten();
        self.texts.iter().chain(halves).find(|t| t.routine == r).map(Text::spell)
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
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Full, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx = Ctx::<Full, dyn FullLog, _, _>::new(&mut *self.g, &mut *self.d, &mut self.log, &mut env);
        f(&mut cx)
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env, d.tag, i).unwrap()
    }
    /// Passes until a priority decision lists a cast, adding mana for all.
    fn until_cast(&mut self) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut o = step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env).unwrap();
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
    /// Copies the spell `o` for seat 0 with the targets it has, by the instruction a card uses.
    fn copy(&mut self, o: ObjRef) -> ObjRef {
        let mut ops = [Op::ZERO; 4];
        let n = assemble("COPY_STACK_OBJECT_SAME r1, r0, ctx.controller\nRET", &mut ops).unwrap() + 1;
        let routine = Routine { ops: &ops[..n], consts: &[] };
        let (mut staged, mut payload) = ([Event::ZERO; 64], [0u16; 256]);
        let derive = PullCx::new(&self.book, &mut *self.x);
        let work = Work { staged: &mut staged, payload: &mut payload, derive };
        let mut ex = Exec::new(Context::seats(0, 0), work);
        ex.regs.r[0] = o.to_u32();
        ex.run::<Full, dyn FullLog, St, _>(&mut self.g, &mut self.d, &mut self.log, &mut StoreRng, &routine, 1000)
            .unwrap();
        ObjRef::from_u32(ex.regs.r[1])
    }
    /// The cards spliced onto `o`, in the order of their marks.
    fn spliced_cards(&mut self, o: ObjRef) -> Vec<u16> {
        let r = self.g.regions();
        let mut rows: Vec<_> = gx_core::marks::used_rows(r.links_free, r.links.len())
            .filter_map(|i| r.links.get(i))
            .filter(|l| l.owner == o.to_u32() && (link::SPLICE.0..=link::SPLICE.1).contains(&l.link))
            .map(|l| (l.link, l.value))
            .collect();
        rows.sort_unstable();
        rows.into_iter().map(|(_, c)| c).collect()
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
    Book { cast, texts: [t(0), t(1), t(2)], splices: [None; 3], arcane: false, halves: None }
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

/// CR 707.10, 702.47a, 601.2b: the cards to splice are chosen as the spell is cast, and a copy
/// copies those choices: it has the spliced field and marks of its own, in the same order, and
/// runs every text on the targets copied with it. Spending its marks leaves the original's.
#[test]
fn a_copy_of_a_spliced_spell_has_the_same_parts() {
    let mut w = World::new(book(&ALL_PLAYERS, [&P1, &P1, &P1], LOSE));
    let (p, spell) = w.cast_spliced(&[0, 1, 2], &[3, 2]);
    let copy = w.copy(spell);
    let field = |w: &World, o: ObjRef| {
        gx_state::facts::get(w.g.facts[o.slot as usize], gx_state::facts::SPLICED)
    };
    assert_eq!(field(&w, spell), 3, "two cards are spliced on, held as one more");
    assert_eq!(field(&w, copy), 3);
    assert_eq!(w.spliced_cards(spell), [3, 2]);
    assert_eq!(w.spliced_cards(copy), [3, 2]);
    assert_eq!((w.marks(), w.stack_len()), (4, 2));
    // The copy, on top of the stack, runs the main text and both parts; then the original does.
    let once = [(0, 3), (1, 5), (2, 2)];
    let mut p = p;
    while w.stack_len() == 2 {
        p = decision(w.apply(&p, 0));
    }
    assert_eq!(w.log.0, once);
    assert_eq!((w.marks(), w.spliced_cards(spell)), (2, vec![3, 2]));
    w.resolve(p);
    assert_eq!(w.log.0, [once, once].concat());
    assert_eq!(w.marks(), 0);
}

fn splice_rec(subtype: u16, per_types: u16, r_pips: u8) -> Casting {
    Casting { flags: cflag::SPLICE, pips: [0, 0, 0, r_pips, 0, 0, 0, 0], subtype, per_types, ..Casting::NONE }
}

fn prep_hand(w: &mut World, seat: u8, cards: &[u16], r_mana: u8) -> Vec<u16> {
    let mut hand = {
        let r = w.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::hand(usize::from(seat))).to_vec()
    };
    hand.sort_unstable();
    let out: Vec<u16> = hand.iter().skip(1).zip(cards).map(|(&si, &c)| { w.g.slots[usize::from(si)].card = c; si }).collect();
    w.with(|cx| {
        let b = cx.batch().unwrap();
        let ev = Event::new(K::AddMana, b).with_seat(seat).with_c(mana::word(mana::key(0, 3, mana::GENERIC), r_mana));
        cx.emit_with(&ev, &[]).unwrap();
    });
    out
}

/// CR 702.47a-d, 612.10, 601.2b, 601.2c, 601.2f: cast-time splice reveals the
/// card, keeps it in hand, adds its targets and cost, and resolves after main.
#[test]
fn cast_path_splices_one_card_adds_cost_and_keeps_it_in_hand() {
    let mut b = book(&P1, [&P1, &P1, &P1], LOSE);
    (b.arcane, b.splices[1]) = (true, Some(splice_rec(7, 0, 1)));
    let mut w = World::new(b);
    let d = w.until_cast();
    let (seat, sp) = (d.seat, prep_hand(&mut w, d.seat, &[2], 1)[0]);
    let pick = decision(w.apply(&d, 1));
    assert_eq!((pick.topic, pick.count), (Topic::Hand, 2));
    let t0 = decision(w.apply(&pick, 0));
    assert_eq!((t0.topic, w.g.slots[usize::from(sp)].zone, w.g.slots[usize::from(sp)].known), (Topic::Target, zone::hand(usize::from(seat)), 0x0F));
    let t1 = decision(w.apply(&t0, 0));
    let p = decision(w.apply(&t1, 1));
    let pool: u32 = (0..mana::CELLS).map(|i| u32::from(mana::count(mana::cell(&w.g.seats[usize::from(seat)].mana_pool, i)))).sum();
    assert_eq!((p.kind, w.stack_len(), pool), (DecisionKind::Priority, 1, 1));
    w.resolve(p);
    assert_eq!((&w.log.0[..], w.g.slots[usize::from(sp)].zone), (&[(0, 3), (1, 2)][..], zone::hand(usize::from(seat))));
}

/// CR 702.47b: two spliced cards pose an order pick and resolve in chosen order.
#[test]
fn cast_path_orders_two_spliced_cards_in_chosen_order() {
    let mut b = book(&P1, [&P1, &P1, &P1], LOSE);
    (b.arcane, b.splices[1], b.splices[2]) = (true, Some(splice_rec(7, 0, 1)), Some(splice_rec(7, 0, 1)));
    let mut w = World::new(b);
    let d = w.until_cast();
    prep_hand(&mut w, d.seat, &[2, 3], 2);
    let p0 = decision(w.apply(&d, 1));
    let p1 = decision(w.apply(&p0, 0));
    let ord = decision(w.apply(&p1, 0));
    assert_eq!((p0.count, p1.count, ord.topic, ord.count), (3, 2, Topic::Hand, 2));
    let t0 = decision(w.apply(&ord, 1)); // card 3 before card 2
    let t1 = decision(w.apply(&t0, 0));
    let t2 = decision(w.apply(&t1, 1));
    let p = decision(w.apply(&t2, 2));
    w.resolve(p);
    assert_eq!(w.log.0, [(0, 3), (1, 5), (2, 2)]);
}

/// CR 702.47a, 702.47b: quality, target legality, and cost filter offers.
#[test]
fn cast_path_filters_by_quality_targets_and_cost() {
    static PERM: [Target; 1] = [PERMANENT];
    let mut b = book(&P1, [&P1, &P1, &P1], LOSE);
    (b.splices[1], b.splices[2]) = (Some(splice_rec(7, 0, 1)), Some(splice_rec(0, (1 << 6) | (1 << 13), 1)));
    let mut w = World::new(b);
    let d = w.until_cast();
    prep_hand(&mut w, d.seat, &[2, 3], 2);
    let pick = decision(w.apply(&d, 1));
    assert_eq!((pick.topic, pick.count), (Topic::Hand, 2));
    for (specs, r_pips, extra) in [([&P1[..], &PERM[..], &P1[..]], 1, 1), ([&P1[..], &P1[..], &P1[..]], 2, 0)] {
        let mut bx = book(&P1, specs, LOSE);
        (bx.arcane, bx.splices[1]) = (true, Some(splice_rec(7, 0, r_pips)));
        let mut wx = World::new(bx);
        let dx = wx.until_cast();
        prep_hand(&mut wx, dx.seat, &[2], extra);
        assert_eq!(decision(wx.apply(&dx, 1)).topic, Topic::Target);
    }
}

/// Casts card 1 fused, with cards 2 and 3 spliced onto it in that order by the cast path, where the
/// text `gone` (0 the left half, 1 the right half, 2 and 3 the spliced cards) targets a permanent
/// that is no legal target as the spell resolves, for it has left or, when it `stays`, for it has
/// another type; text `i` else targets seat `i`; the text `exiles` first exiles the spell itself.
/// Returns the life lost, in order.
fn fused(gone: Option<usize>, stays: bool, exiles: Option<usize>) -> Vec<(u8, u32)> {
    const TYPED: Target = Target { types: 1 << 6, ..PERMANENT };
    static GONE: [Target; 1] = [TYPED];
    let text = |i: usize| {
        let spec = if gone == Some(i) { &GONE } else { &P1 };
        let own = if exiles == Some(i) { "EXILE ctx.self\n" } else { "" };
        let does = if gone == Some(i) { "DESTROY r0" } else { &format!("LOSE_LIFE r0, #{}", i + 1) };
        Text::new(&format!("{own}{does}\nRET"), spec, 20 + i as u16)
    };
    let both: &'static [Target] = match gone {
        Some(0) => &[TYPED, PLAYER],
        Some(1) => &[PLAYER, TYPED],
        _ => &[PLAYER; 2],
    };
    let mut w = World::new(Book {
        cast: both,
        texts: [Text::new("RET", both, 7), text(2), text(3)],
        splices: [None, Some(splice_rec(7, 0, 1)), Some(splice_rec(7, 0, 1))],
        arcane: true,
        halves: Some([text(0), text(1)]),
    });
    let perm = gone.map(|_| w.put(None, zone::battlefield(4)));
    let d = w.until_cast();
    prep_hand(&mut w, d.seat, &[2, 3], 2);
    // The first card's casts: its left half, its right half, both fused.
    let mut o = decision(w.apply(&d, 3));
    for _ in 0..3 {
        assert_eq!(o.topic, Topic::Hand, "a fused spell is offered the splice, then their order");
        o = decision(w.apply(&o, 0));
    }
    for i in 0..4 {
        assert_eq!(o.topic, Topic::Target);
        o = decision(w.apply(&o, if gone == Some(i) { 0 } else { i as u16 }));
    }
    assert_eq!((o.kind, w.stack_len(), w.marks()), (DecisionKind::Priority, 1, 2));
    if let Some(p) = perm {
        if stays {
            w.g.slots[usize::from(p.slot)].card = 9;
            let mut dr = EmitDerived::regions(&mut *w.d);
            dr.set_dirty_slot(usize::from(p.slot), facet::CHARS_BASE);
            dr.bump(facet::CHARS_BASE);
        } else {
            w.put(Some(p), zone::graveyard(3));
        }
    }
    w.resolve(o);
    if let Some(p) = perm.filter(|_| stays) {
        let s = &w.g.slots[usize::from(p.slot)];
        let left = s.zone != zone::battlefield(4) || s.incarnation != p.incarnation;
        assert!(!left, "an illegal target is not destroyed: gone {gone:?}, exiles {exiles:?}");
    }
    let left = {
        let r = w.g.regions();
        gx_core::marks::used_rows(r.links_free, r.links.len()).count()
    };
    assert_eq!(left, 0, "no row of a later text stays");
    w.log.0
}

/// CR 702.47a, 702.47b, 702.102b, 702.102d, 608.2b, 608.2m: a fused spell takes splices, each text
/// with its own target. The left half, the right half and the spliced texts run in that order; one
/// whose target is illegal does nothing and takes nothing from the others, whichever it is; and a
/// text that exiles the spell leaves the later ones to do, with their targets.
#[test]
fn a_fused_spell_runs_both_halves_and_then_each_spliced_text_on_its_own_target() {
    let options = [None, Some(0), Some(1), Some(2), Some(3)];
    for (gone, exiles) in options.iter().flat_map(|&g| options.map(|e| (g, e))) {
        let want: Vec<(u8, u32)> =
            (0..4u8).filter(|&i| gone != Some(usize::from(i))).map(|i| (i, u32::from(i) + 1)).collect();
        for stays in [false, true] {
            assert_eq!(fused(gone, stays, exiles), want, "gone {gone:?}, stays {stays}, exiles {exiles:?}");
        }
    }
}
