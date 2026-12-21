//! A cast from a hand is listed for the mana its caster's mana abilities make
//! with its card on the stack (CR 601.2a, 601.2g, 602.5b; #6492): an
//! activation condition that counts the hand is read without the card cast,
//! as the cast frame reads it, in a program with casting records and in one
//! without. A grid runs the same boards for every seat that holds priority and
//! with the card cast at each end of the hand, beside a condition that reads no
//! hand (#6575: that one is not tested with the card moved, and answers the
//! same). Invented cards only; zero allocations.

gx_alloc::install!();

use core::sync::atomic::{AtomicU16, Ordering};

use gx_compile::layout::types as ty;
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, StoreRng, apply, game, step};
use gx_core::legal::{self, class, class_of};
use gx_prog::filter::{Filter, patch, sig};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, Leg, Spell, leg, mana_bit};
use gx_prog::spell_legs;
use gx_state::event::{Event, mana};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_state::{journal::Undo, rng::Xoshiro256, scratch::n4::Scratch, store::n4};
use gx_view::ce::part::{Face, Program};

const FILL: u16 = 1;
/// A sorcery costing `{R}`.
const BOLT: u16 = 2;
/// An artifact: "{T}: add {R}; activate only with N or more cards in your hand".
const MANY: u16 = 3;
/// An artifact: "{T}: add {R}; activate only with fewer than N cards in your hand".
const FEW: u16 = 4;
/// A land: "{T}: add {R}".
const PEAK: u16 = 5;
/// An artifact with "{1}: nothing", a non-mana ability with a mana cost.
const KEY: u16 = 6;
/// An artifact: "{T}: add {R}; activate only if you control an artifact".
const ARTS: u16 = 7;

/// The hand-count condition for each N below 16, at least N or fewer than N.
const fn table(fewer: u16) -> [[Leg; 1]; 16] {
    let mut t = [[Leg {
        kind: leg::REQUIRES_CONTROL,
        n: 0,
        filter: Filter::ANY,
    }]; 16];
    let mut i = 0;
    while i < 16 {
        t[i][0].n = leg::CARDS_IN | leg::IN_HAND | fewer | i as u16;
        i += 1;
    }
    t
}
const AT_LEAST: [[Leg; 1]; 16] = table(0);
const FEWER_THAN: [[Leg; 1]; 16] = table(spell_legs::CARDS_FEWER);
const RED: [u32; 1] = [mana::word(mana::key(0, 3, mana::GENERIC), 1)];

struct Book {
    ops: [Op; 2],
    casting: bool,
    /// Whether `BOLT` is an instant, so a seat without the turn may cast it.
    instant: bool,
    /// The artifact count of `ARTS`.
    arts: [Leg; 1],
    /// N of both conditions, set once the hand is known.
    n: AtomicU16,
}
impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let mut f = Face::default();
        f.types = match c {
            MANY | FEW | KEY | ARTS => ty::ARTIFACT,
            BOLT if self.instant => ty::INSTANT,
            BOLT => ty::SORCERY,
            PEAK => ty::LAND,
            _ => return f,
        };
        f.name = u32::from(c);
        f
    }
    fn has_casting(&self) -> bool {
        self.casting
    }
    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        let mut s = (c == BOLT).then_some(Spell::EMPTY)?;
        (s.cost, s.ops, s.regs, s.routine) = ([0, 0, 0, 1, 0, 0, 0, 0], &self.ops[1..], 1, BOLT);
        Some(s)
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let n = usize::from(self.n.load(Ordering::Relaxed)).min(15);
        let mut a = Ability::default();
        if (card, i) == (KEY, 0) {
            (a.cost, a.effect.ops, a.effect.routine) = ([0, 0, 0, 0, 0, 0, 0, 1], &self.ops[1..], 99);
            return Some(a);
        }
        let costs: &[Leg] = match (card, i) {
            (MANY, 0) => &AT_LEAST[n],
            (FEW, 0) => &FEWER_THAN[n],
            (ARTS, 0) => &self.arts,
            (PEAK, 0) => &[],
            _ => return None,
        };
        (a.tap, a.mana, a.costs) = (true, mana_bit(false, true, false, false), costs);
        (a.effect.ops, a.effect.consts, a.effect.routine) = (&self.ops, &RED, 100 + card);
        Some(a)
    }
}

type St = n4::Store;

/// Where a case is run: how many seats pass before the one that is listed
/// (with them `BOLT` is an instant), whether `BOLT` goes on top of the hand
/// (else to the bottom), and how many more filler cards go on top after it.
#[derive(Clone, Copy, Debug)]
struct At {
    passes: u8,
    top: bool,
    extra: u8,
}
const FIRST: At = At {
    passes: 0,
    top: true,
    extra: 0,
};

/// An artifact count of one: "if you control an artifact".
fn arts() -> [Leg; 1] {
    let m = u128::from(ty::ARTIFACT) << sig::TYPES;
    let mut f = Filter::ANY;
    let c = &mut f.clauses[0];
    (c.mask, c.want, c.patch, f.n) = (m, m, patch::NONE, 1);
    [Leg {
        kind: leg::REQUIRES_CONTROL,
        n: 1,
        filter: f.with_reads(),
    }]
}

/// Whether seat 0's first priority lists the cast of a `BOLT` put in its hand,
/// with `bf` on its battlefield; N is the hand's size with `BOLT` in it plus
/// `off`; `casting` is whether the program has casting records.
fn listed(bf: &[u16], off: i8, casting: bool) -> bool {
    listed_at(bf, off, casting, FIRST)
}

/// [`listed`] for the seat that holds priority after `at.passes` passes (each
/// seat in turn order from the first to hold it), with
/// `BOLT` placed as `at` says.
fn listed_at(bf: &[u16], off: i8, casting: bool, at: At) -> bool {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(n4::Derived::ZERO));
    let (mut x, mut ops) = (Box::new(Scratch::ZERO), [Op::ZERO; 2]);
    assemble("ADD_MANA ctx.controller, k0\nRET", &mut ops).unwrap();
    let book = Book {
        ops,
        casting,
        instant: at.passes > 0,
        arts: arts(),
        n: AtomicU16::new(0),
    };
    let decks = [&[FILL; 20][..]; 4];
    g.set_rng(&Xoshiro256::from_seed(7));
    let (mut src, mut log) = (StoreRng, ());
    let mut env = Env::new(&mut src, &book, &mut *x);
    {
        let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        let setup = game::Setup { decks: &decks, life: 20, format: 0 };
        game::start(&mut cx, &setup).unwrap();
    }
    let mut o = step::<Undo, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env).unwrap();
    let (mut passes, mut first) = (at.passes, None);
    let dec = loop {
        let Outcome::Decision(dec) = o else { panic!("{o:?}") };
        if dec.kind == DecisionKind::Priority {
            let first = *first.get_or_insert(dec.seat);
            if passes == 0 {
                assert_eq!(dec.seat, (first + at.passes) % 4, "the seat listed");
                break dec;
            }
            passes -= 1;
        }
        // Answer 0 of a priority decision is the pass.
        o = apply::<Undo, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env, dec.tag, 0).unwrap();
    };
    let seat = dec.seat;
    {
        let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        let bf_z = pack_dest(zone::battlefield(4), Pos::Bottom);
        for (k, &card) in bf.iter().enumerate() {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, 300 + k as u32, bf_z, Cause::Create).with_b(u32::from(card));
            let sl = &mut cx.g.slots[cx.emit_with(&ev, &[]).unwrap().slot as usize];
            sl.set_controller(seat);
            sl.status &= !(status::SICK | status::TAPPED);
        }
        let hand = zone::hand(usize::from(seat));
        let b = cx.batch().unwrap();
        let pos = if at.top { Pos::Top } else { Pos::Bottom };
        let ev = Event::zone_move(b, 400, pack_dest(hand, pos), Cause::Create)
            .with_b(u32::from(BOLT));
        let bolt = cx.emit_with(&ev, &[]).unwrap().slot;
        cx.g.slots[bolt as usize].set_owner(seat);
        for k in 0..at.extra {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, 500 + u32::from(k), pack_dest(hand, Pos::Top), Cause::Create)
                .with_b(u32::from(FILL));
            let sl = cx.emit_with(&ev, &[]).unwrap().slot;
            cx.g.slots[sl as usize].set_owner(seat);
        }
        let size = cx.g.slots.iter().filter(|s| s.zone == hand).count();
        let n = (size as i16 + i16::from(off)).clamp(0, 15) as u16;
        book.n.store(n, Ordering::Relaxed);
    }
    let armed = gx_alloc::check::arm();
    let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
    let (f, k) = (cx.frame(dec.frame).unwrap(), dec.kind);
    let count = legal::fill(&mut cx, f, k);
    // `BOLT` is the one card with a spell.
    let hit = (0..count).any(|i| class_of(legal::nth(&mut cx, f, k, i).unwrap()) == class::CAST);
    assert_eq!(armed.disarm(), 0);
    hit
}

/// CR 601.2a, 601.2g: the card cast leaves the hand before its mana is made,
/// so a condition of N cards in hand needs N besides it.
#[test]
fn a_hand_count_condition_is_read_without_the_card_cast() {
    for casting in [false, true] {
        assert!(!listed(&[MANY], 0, casting), "casting records: {casting}");
        assert!(listed(&[MANY], -1, casting), "casting records: {casting}");
    }
}

/// CR 601.2a, 601.2g: a "fewer than" condition the card's move makes true
/// pays for the cast; one it leaves false does not.
#[test]
fn a_fewer_cards_condition_the_move_makes_true_pays_the_cast() {
    for casting in [false, true] {
        assert!(listed(&[FEW], 0, casting), "casting records: {casting}");
        assert!(listed(&[FEW], 1, casting), "casting records: {casting}");
        assert!(!listed(&[FEW], -1, casting), "casting records: {casting}");
    }
}

/// A board with a non-mana ability that has a mana cost: the activation
/// listing may walk the seat's mana before the cast listing does, and the
/// cast is still tested with its card on the stack.
#[test]
fn an_activation_listed_first_leaves_the_moved_test() {
    for casting in [false, true] {
        assert!(!listed(&[KEY, MANY], 0, casting), "casting records: {casting}");
        assert!(listed(&[KEY, FEW], 0, casting), "casting records: {casting}");
    }
}

/// A mana ability with no condition answers as before, beside a condition
/// that fails either way.
#[test]
fn mana_without_a_condition_is_unchanged() {
    for casting in [false, true] {
        assert!(listed(&[PEAK], 0, casting), "casting records: {casting}");
        assert!(listed(&[PEAK, MANY], 2, casting), "casting records: {casting}");
        assert!(!listed(&[MANY], 2, casting), "casting records: {casting}");
    }
}

/// A board, and whether the cast is listed for an offset of N.
type Case = (&'static [u16], fn(i8) -> bool);

/// The cases above over every seat that can hold priority (each passing seat
/// before it), `BOLT` at the bottom or the top of the hand, and 0 to 2 filler
/// cards over it, against what the rules give with the card on the stack
/// (CR 601.2a, 601.2g): at least N needs N besides the card, fewer than N
/// holds when the hand less the card is short of N, and an artifact count
/// reads no hand, so its answer is the one with the card in the hand.
#[test]
fn the_moved_test_holds_for_every_seat_and_hand_place() {
    let boards: [Case; 6] = [
        (&[MANY], |off| off <= -1),
        (&[FEW], |off| off >= 0),
        (&[KEY, MANY], |off| off <= -1),
        (&[KEY, FEW], |off| off >= 0),
        (&[ARTS], |_| true),
        (&[ARTS, MANY], |_| true),
    ];
    for passes in 0..4 {
        for top in [false, true] {
            for extra in 0..3 {
                let at = At { passes, top, extra };
                for (bf, want) in boards {
                    for off in -2..=2 {
                        for casting in [false, true] {
                            assert_eq!(
                                listed_at(bf, off, casting, at),
                                want(off),
                                "{bf:?} off {off} casting {casting} {at:?}"
                            );
                        }
                    }
                }
            }
        }
    }
}
