//! "Enters tapped unless you control ..." (w10-enter-cond; docs/hld/07-replacement.md
//! "Algorithms", the ETB projection; CR 614.1c, 614.12, 608.2c): a land whose
//! entry carries `TAPPED_IF` tests its conditions with the trigger path's
//! evaluator, for the controller it will have, before it is on the
//! battlefield, and enters tapped when they all hold. "Stub Check Ford" is
//! tapped unless its controller has a Plains or an Island (two tests: no
//! Plains and no Island). "Stub Slow Vale" is tapped unless its controller has
//! two or more other lands: the count is taken before the move, so the vale
//! itself is never one of them (614.12). Four seats; every engine call runs
//! armed, allocating nothing. Invented card names only.

gx_alloc::install!();

use std::sync::LazyLock;

use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Outcome, StepError, StoreRng, apply, step,
};
use gx_core::legal::{self, arg_of, class, class_of};
use gx_prog::enter::{Entry, flags};
use gx_prog::filter::{Atom, Clause, Filter, atom, cmp, patch, sig};
use gx_prog::spell::{Cond, cond};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;

/// Every card not named below: a 2/2 creature.
const CARD: u16 = 301;
/// "Stub Check Ford": a land that enters tapped unless you control a Plains
/// or an Island.
const FORD: u16 = 330;
/// "Stub Slow Vale": a land that enters tapped unless you control two or
/// more other lands.
const VALE: u16 = 331;
/// "Stub Isle Scrap": a land with the Island subtype.
const ISLE: u16 = 332;
/// "Stub Plain Scrap": a land with the Plains subtype.
const PLAIN: u16 = 333;
/// "Stub Wood Scrap": a land with the Forest subtype.
const WOOD: u16 = 334;
/// "Stub Reveal Port": a land that enters tapped unless its controller
/// reveals an Island card from their hand (the front lowers it to "no Island
/// card in the hand"; CR 614.1c, 614.12, 701.20a).
const PORT: u16 = 335;
const ISLAND_ID: i16 = 1;
const PLAINS_ID: i16 = 2;
const FOREST_ID: i16 = 3;
use gx_compile::layout::types::{CREATURE, LAND};
/// 02-signature's zone bit of the battlefield (library 0, hand 1, ...).
const BATTLEFIELD: u128 = 1 << 2;

/// Lands on the battlefield you control, with the subtype `sub` when it is
/// not 0.
fn lands(sub: i16) -> Filter {
    let lit = u128::from(LAND) << sig::TYPES | BATTLEFIELD << sig::ZONE;
    let mut f = Filter::ANY;
    f.clauses[0] = Clause {
        mask: lit,
        want: lit,
        patch: patch::CTRL_EQ,
    };
    f.n = 1;
    if sub != 0 {
        f.atoms[0] = Atom {
            kind: atom::SUBTYPE,
            cmp: cmp::EQ,
            value: sub,
            clauses: 1,
        };
        f.atoms_n = 1;
    }
    f.with_reads()
}

/// "The count of `f` is below `n`": the test an "unless" entry holds.
fn fewer(f: Filter, n: i16) -> Cond {
    Cond {
        kind: cond::COUNT,
        filter: f,
        cmp: cmp::LT,
        value: n,
    }
}

struct Book;

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        let (types, pt) = match card {
            FORD | VALE | PORT | ISLE | PLAIN | WOOD => (LAND, 0),
            _ => (CREATURE, 2),
        };
        Face {
            types,
            power: pt,
            toughness: pt,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn subtypes(&self, card: u16, _face: u8) -> gx_prog::filter::Subtypes {
        let id = match card {
            ISLE => ISLAND_ID,
            PLAIN => PLAINS_ID,
            WOOD => FOREST_ID,
            _ => 0,
        };
        [id as u16, 0, 0, 0]
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn has_entries(&self) -> bool {
        true
    }
    fn entry(&self, card: u16, _: u8) -> Entry {
        match card {
            FORD => Entry {
                flags: flags::TAPPED_IF,
                conds: [fewer(lands(PLAINS_ID), 1), fewer(lands(ISLAND_ID), 1)],
                ..Entry::NONE
            },
            VALE => Entry {
                flags: flags::TAPPED_IF,
                conds: [fewer(lands(0), 2), Cond::NONE],
                ..Entry::NONE
            },
            PORT => *PORT_ENTRY,
            _ => Entry::NONE,
        }
    }
}

/// The entry the compiler makes of the reveal land's lowering (built before any armed call).
static PORT_ENTRY: LazyLock<Entry> = LazyLock::new(port_entry);

fn port_entry() -> Entry {
    use gx_compile::enter::{Rows, row};
    use gx_ir::filter::{Filter as F, ObjSet, PlayerRef, PlayerSet, Zone};
    use gx_ir::flow::Cond as C;
    use gx_ir::value::{Cmp, Value};
    let st = gx_compile::filter::Subtypes::default();
    assert_eq!(st.id("Island"), Ok(ISLAND_ID as u16));
    let set = ObjSet::Zone {
        zone: Zone::Hand,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: F::Subtype("Island".into()),
    };
    let any = C::Compare(Value::Count(Box::new(set)), Cmp::Ge, Value::Fixed(1));
    let e = gx_ir::enter::Entry {
        reveal: Some(any),
        ..Default::default()
    };
    let mut r = Rows::default();
    row(&e, &st, &mut r).unwrap();
    r.entry()
}

static BOOK: LazyLock<Book> = LazyLock::new(|| Book);

/// The full log: every emitted row, in order.
struct Log(Box<[Event; 8192]>, usize);

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if let Some(e) = self.0.get_mut(self.1) {
            *e = *ev;
        }
        self.1 += 1;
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

impl Log {
    fn since(&self, at: usize) -> &[Event] {
        &self.0[at.min(self.1)..self.1.min(self.0.len())]
    }
}

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Log,
    next: u16,
}

const DECK: [u16; 12] = [CARD; 12];

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

impl W {
    /// A four-seat game at its first priority decision.
    fn new(seed: u64) -> (W, Decision) {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Log(Box::new([Event::ZERO; 8192]), 0),
            next: 500,
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let s = Setup {
                decks: &decks,
                life: 40,
                format: 0,
            };
            game::start(cx, &s).unwrap()
        });
        let o = w.step();
        let d = w.until(o, |_, d| d.kind == DecisionKind::Priority);
        (w, decision(d))
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Full, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(
            &mut *self.g,
            &mut *self.d,
            &mut self.log,
            &mut env,
        );
        f(&mut cx)
    }

    fn try_step(&mut self) -> Result<Outcome, StepError> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env)
    }

    fn step(&mut self) -> Outcome {
        self.try_step().unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let o = apply::<Full, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut env,
            d.tag,
            i,
        );
        assert_eq!(armed.disarm(), 0, "apply allocated");
        o.unwrap()
    }

    /// Answers entry 0 until `stop` holds at a decision (returned).
    fn until(
        &mut self,
        mut o: Outcome,
        mut stop: impl FnMut(&mut W, &Decision) -> bool,
    ) -> Outcome {
        for _ in 0..4000 {
            let Outcome::Decision(d) = o else {
                return o;
            };
            if stop(self, &d) {
                return o;
            }
            o = self.apply(&d, 0);
        }
        panic!("no stop");
    }

    /// The index of the first action of `d`'s legal list that `want` accepts.
    fn index_where(&mut self, d: &Decision, want: impl Fn(u32) -> bool) -> Option<u16> {
        let (posing, kind, count) = (d.frame, d.kind, d.count);
        self.with(|cx| {
            let f = cx.frame(posing)?;
            (0..u32::from(count))
                .find(|&i| legal::nth(cx, f, kind, i).is_some_and(&want))
                .map(|i| i as u16)
        })
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &[]).unwrap()
    }

    /// A card `card` owned and controlled by `owner`, created in `z`.
    fn put(&mut self, card: u16, owner: u8, z: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, u32::from(slot), pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b(u32::from(card) | u32::from(owner) << 24);
        let r = self.em(ev);
        self.g.slots[r.slot as usize].set_controller(owner);
        r
    }

    /// The object now in `o`'s slot.
    fn now(&self, o: ObjRef) -> ObjRef {
        self.g.obj(o.slot).unwrap()
    }

    fn tapped(&self, o: ObjRef) -> bool {
        self.g.slots[o.slot as usize].status & status::TAPPED != 0
    }

    fn on_battlefield(&self, slot: u16) -> bool {
        self.g.slots[usize::from(slot)].zone == zone::battlefield(n4::N)
    }

    fn logged(&self, at: usize, k: K) -> usize {
        self.log
            .since(at)
            .iter()
            .filter(|e| e.event_kind() == Some(k))
            .count()
    }
}

fn active(w: &mut W) -> u8 {
    gx_core::control::step::active(&mut *w.g)
}

/// The active seat's priority in its precombat main phase.
fn main_phase(w: &mut W, d: Decision) -> Decision {
    let o = w.until(Outcome::Decision(d), |w, d| {
        d.kind == DecisionKind::Priority
            && w.g.turn_plan.cursor == gx_core::control::step::id::MAIN1
            && d.seat == active(w)
    });
    decision(o)
}

/// Plays `land` (card `card` in the active seat's hand) after `others`
/// (card, seat offset from the active seat) are on the battlefield, and
/// returns whether the land is tapped on the battlefield afterwards.
fn play(seed: u64, others: &[(u16, u8)], card: u16) -> bool {
    play_with_hand(seed, others, &[], card)
}

/// [`play`] with `hand` (card, seat offset from the active seat) put into the
/// owners' hands first.
fn play_with_hand(seed: u64, others: &[(u16, u8)], hand: &[(u16, u8)], card: u16) -> bool {
    played(seed, others, hand, card, 0).tapped
}

/// What [`played`] saw of a land's entry.
struct Played {
    /// The land entered tapped.
    tapped: bool,
    /// Its controller was asked the reveal choice.
    asked: bool,
    /// The `Reveal` rows the entry logged.
    reveals: usize,
}

/// [`play_with_hand`], answering a reveal choice with `answer` (0 reveal, 1
/// decline) when one is asked.
fn played(seed: u64, others: &[(u16, u8)], hand: &[(u16, u8)], card: u16, answer: u16) -> Played {
    let (mut w, d0) = W::new(seed);
    let me = active(&mut w);
    for &(c, off) in others {
        w.put(c, (me + off) % 4, zone::battlefield(n4::N));
    }
    for &(c, off) in hand {
        let owner = (me + off) % 4;
        w.put(c, owner, zone::hand(usize::from(owner)));
    }
    let land = w.put(card, me, zone::hand(usize::from(me)));
    let d = main_phase(&mut w, d0);
    assert_eq!(d.seat, me);
    let play = w
        .index_where(&d, |c| {
            class_of(c) == class::SPECIAL && gx_core::control::land::split(arg_of(c)).0 == land.slot
        })
        .expect("the land is playable");
    let at = w.log.1;
    let mut o = w.apply(&d, play);
    let mut asked = false;
    if let Outcome::Decision(c) = &o
        && c.kind == DecisionKind::Choose
    {
        assert_eq!(c.seat, me, "the land's controller chooses");
        asked = true;
        o = w.apply(c, answer);
    }
    assert!(!matches!(&o, Outcome::Decision(c) if c.kind == DecisionKind::Choose));
    let l = w.now(land);
    assert!(w.on_battlefield(l.slot), "the land entered");
    let tapped = w.tapped(l);
    assert_eq!(w.logged(at, K::Tap), 0, "entering tapped is no Tap event");
    Played {
        tapped,
        asked,
        reveals: w.logged(at, K::Reveal),
    }
}

/// CR 614.1c, 614.12: "Stub Check Ford" enters untapped when its controller
/// has an Island or a Plains, tapped with neither (a Forest, or nothing).
#[test]
fn a_check_land_is_untapped_with_either_type() {
    let tapped = |others: &[(u16, u8)]| play(11, others, FORD);
    assert!(!tapped(&[(ISLE, 0)]), "an Island");
    assert!(!tapped(&[(PLAIN, 0)]), "a Plains");
    assert!(!tapped(&[(ISLE, 0), (PLAIN, 0)]), "both");
    assert!(tapped(&[]), "no land");
    assert!(tapped(&[(WOOD, 0)]), "a Forest");
}

/// CR 109.5: only the lands its future controller controls count: an
/// opponent's Island does not make "Stub Check Ford" enter untapped.
#[test]
fn an_opponents_land_does_not_count() {
    assert!(play(12, &[(ISLE, 1), (PLAIN, 2)], FORD));
    assert!(!play(12, &[(ISLE, 1), (ISLE, 0)], FORD));
}

/// CR 614.12: "Stub Slow Vale" counts the other lands before it moves: it is
/// tapped as the first or second land and untapped as the third; itself is
/// never one of the lands it counts.
#[test]
fn a_slow_land_counts_before_the_move() {
    let tapped = |n: usize| play(13, &vec![(WOOD, 0); n], VALE);
    assert!(tapped(0), "the first land");
    assert!(tapped(1), "the second land: itself is not counted");
    assert!(!tapped(2), "the third land");
    assert!(!tapped(3), "the fourth land");
    let opp = play(13, &[(WOOD, 1), (WOOD, 2), (WOOD, 3)], VALE);
    assert!(opp, "the opponents' lands do not count");
}

/// A permanent with no entry, and a land of the same kind that is created
/// (not played), is unaffected by the program's entries: a Forest enters
/// untapped.
#[test]
fn a_land_with_no_entry_enters_untapped() {
    assert!(!play(14, &[], WOOD));
}

/// CR 614.1c, 614.12, 701.20a, 118.12: "Stub Reveal Port" asks its controller
/// whether to reveal an Island card from their hand only when they hold one;
/// revealing enters it untapped and shows the card to every player, declining
/// enters it tapped and shows nothing; with no card (an empty hand, a Forest,
/// a card on the battlefield, an opponent's Island) nothing is asked, nothing
/// is revealed and it enters tapped.
#[test]
fn a_reveal_land_asks_when_a_card_can_be_revealed() {
    LazyLock::force(&PORT_ENTRY);
    let go =
        |others: &[(u16, u8)], hand: &[(u16, u8)], ans: u16| played(21, others, hand, PORT, ans);
    let p = go(&[], &[(ISLE, 0)], 0);
    assert!(p.asked && !p.tapped && p.reveals == 1, "reveal an Island");
    let p = go(&[], &[(WOOD, 0), (ISLE, 0)], 0);
    assert!(
        p.asked && !p.tapped && p.reveals == 1,
        "an Island among others"
    );
    let p = go(&[], &[(ISLE, 0)], 1);
    assert!(
        p.asked && p.tapped && p.reveals == 0,
        "declined: tapped, hidden"
    );
    for (others, hand, why) in [
        (&[][..], &[][..], "no card"),
        (&[], &[(WOOD, 0)], "a Forest"),
        (&[(ISLE, 0)], &[], "an Island on the battlefield"),
        (&[], &[(ISLE, 1), (ISLE, 2)], "opponents' hands"),
    ] {
        let p = go(others, hand, 0);
        assert!(!p.asked && p.tapped && p.reveals == 0, "{why}");
    }
}
