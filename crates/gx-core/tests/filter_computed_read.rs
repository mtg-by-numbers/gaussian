//! A target filter that compares with a value the game computes (CR 601.2c,
//! 603.3d, 608.2b, 113.7a): a count, the source's power, the greatest power
//! over a set, a life total. The
//! scan reads it once, now; a recheck on resolution reads it again. A source
//! that is gone reads as 0, never "holds". Four seats; invented cards; every
//! filter is compiled by `gx-compile` from the IR.

gx_alloc::install!();

use std::sync::LazyLock;

use gx_compile::filter::{Site, Subtypes, compile_with, fills};
use gx_core::act;
use gx_core::control::cast::candidates::candidates;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Env, StoreRng};
use gx_core::{legal, target};
use gx_ir::arith::Expr;
use gx_ir::filter::{CardType, Filter, ObjRef as IrRef, ObjSet, PlayerRef, Prop, Relation, Zone};
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::Filter as Compiled;
use gx_prog::spell::Target;
use gx_state::event::{EmitStore, Event};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

const FILL: u16 = 301;
const C1: u16 = 311;
const C2: u16 = 312;
const C4: u16 = 314;
const SRC: u16 = 315;
const PLAIN_GROUND: u16 = 320;
use gx_compile::layout::types::{CREATURE, LAND as LAND_TYPE};

struct Book;

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        let (types, power) = match card {
            C1 => (CREATURE, 1),
            C2 => (CREATURE, 2),
            C4 => (CREATURE, 4),
            SRC => (CREATURE, 3),
            PLAIN_GROUND => (LAND_TYPE, 0),
            _ => (CREATURE, 1),
        };
        Face {
            types,
            power,
            toughness: power.max(1),
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
}

static BOOK: LazyLock<Book> = LazyLock::new(|| Book);

fn expr(e: Expr) -> Value {
    Value::Expr(Box::new(e))
}

fn power(c: Cmp, v: Value) -> Filter {
    Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Compare(Prop::Power, c, v),
    ])
}

fn compile(f: Filter) -> Compiled {
    compile_with(&f, Site::SpellTarget, &Subtypes::default(), fills::TARGET).expect("compiles")
}

fn spec(filter: Compiled) -> Target {
    Target {
        zones: 1 << gx_core::exec::zone_code::BATTLEFIELD,
        types: CREATURE,
        filter,
        ..Target::plain(0, 0, false)
    }
}

fn lands_you_control() -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Type(CardType::Land),
            Filter::Controller(Relation::You),
        ]),
    }
}

fn creatures_you_control() -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::You),
        ]),
    }
}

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

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Log,
    next: u16,
}

impl W {
    /// A four-seat game, dealt and ready to enter its first turn.
    fn new(seed: u64) -> W {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Log(Box::new([Event::ZERO; 8192]), 0),
            next: 500,
        };
        let deck = [FILL; 12];
        let decks: [&[u16]; 4] = [&deck; 4];
        w.with(|cx| {
            let s = Setup {
                decks: &decks,
                life: 40,
                format: 0,
            };
            game::start(cx, &s).unwrap()
        });
        w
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

    /// Card `card` owned and controlled by `owner`, in zone `z`.
    fn put(&mut self, card: u16, owner: u8, z: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, u32::from(slot), pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b(u32::from(card) | u32::from(owner) << 24);
        let o = self.with(|cx| cx.emit(&ev).unwrap());
        self.g.slots[usize::from(o.slot)].set_controller(owner);
        o
    }

    fn bf(&mut self, card: u16, owner: u8) -> ObjRef {
        self.put(card, owner, zone::battlefield(4))
    }

    /// Moves `o` to its owner's graveyard.
    fn bury(&mut self, o: ObjRef) {
        let owner = usize::from(self.g.regions().slots[usize::from(o.slot)].owner());
        let ev = Event::zone_move(
            0,
            o.to_u32(),
            pack_dest(zone::graveyard(owner), Pos::Top),
            Cause::Destroy,
        );
        let mut pcx = PullCx::new(&*BOOK, &mut *self.x);
        let _ = act::act::<Full, dyn FullLog, St>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut pcx,
            &[ev],
            &[],
            &[],
        )
        .unwrap();
    }

    /// The candidate cards (as card ids) of `spec` for a source `source` of seat 0.
    fn scan(&mut self, spec: &Target, source: ObjRef) -> Vec<u16> {
        let mut out = Vec::new();
        self.with(|cx| {
            candidates(cx, spec, u16::MAX, (0, source.to_u32()), |c| {
                out.push(c);
                true
            })
            .unwrap()
        });
        let mut cards: Vec<u16> = out
            .iter()
            .map(|c| (c - legal::operand::OBJECT_BASE) as u16)
            .map(|s| self.g.regions().slots[usize::from(s)].card)
            .collect();
        cards.sort_unstable();
        cards
    }

    /// Whether `v` is a legal target of `spec` as its legality is rechecked (CR 608.2b).
    fn legal(&mut self, spec: &Target, v: ObjRef, source: ObjRef) -> bool {
        self.with(|cx| {
            target::legal_from(
                cx,
                spec,
                v.to_u32(),
                (0, source.to_u32()),
                0,
                source.to_u32(),
            )
            .unwrap()
        })
    }

    fn lose_life(&mut self, seat: u8, n: u32) {
        let ev = Event::lose_life(0, seat, n, 0);
        self.with(|cx| cx.emit(&ev).unwrap());
    }
}

/// The creatures of seat 1 the filters below are scanned over.
fn creatures(w: &mut W) -> [ObjRef; 3] {
    [w.bf(C1, 1), w.bf(C2, 1), w.bf(C4, 1)]
}

/// CR 601.2c, 608.2b: "power at most the number of lands you control" lists
/// creatures against the count now, and the same count is read again when the
/// target's legality is rechecked, so a land that left makes a target illegal.
#[test]
fn a_count_is_read_when_listed_and_when_rechecked() {
    let mut w = W::new(1);
    let f = spec(compile(power(
        Cmp::Le,
        Value::Count(Box::new(lands_you_control())),
    )));
    let [_, two, _] = creatures(&mut w);
    let land_a = w.bf(PLAIN_GROUND, 0);
    let land_b = w.bf(PLAIN_GROUND, 0);
    // An opponent's land is not "you control".
    let _theirs = w.bf(PLAIN_GROUND, 1);
    assert_eq!(w.scan(&f, land_a), vec![C1, C2]);
    assert!(w.legal(&f, two, land_a));
    w.bury(land_b);
    assert_eq!(
        w.scan(&f, land_a),
        vec![C1],
        "a land in a graveyard is not counted"
    );
    assert!(!w.legal(&f, two, land_a), "the count read now");
}

/// A sum with a constant adds it to the count (the atom's constant).
#[test]
fn a_constant_added_to_a_count_is_added_to_it() {
    let mut w = W::new(2);
    let v = expr(Expr::Add(
        Value::Fixed(1),
        Value::Count(Box::new(lands_you_control())),
    ));
    let f = spec(compile(power(Cmp::Le, v)));
    creatures(&mut w);
    let land = w.bf(PLAIN_GROUND, 0);
    assert_eq!(w.scan(&f, land), vec![C1, C2]);
}

/// CR 608.2f: "power greater than the greatest power among creatures you
/// control" reads the greatest value now: a 0 for none.
#[test]
fn the_greatest_value_is_read_now() {
    let mut w = W::new(3);
    let f = spec(compile(power(
        Cmp::Gt,
        expr(Expr::Most(Prop::Power, creatures_you_control())),
    )));
    creatures(&mut w);
    let src = w.bf(PLAIN_GROUND, 0);
    assert_eq!(
        w.scan(&f, src),
        vec![C1, C2, C4],
        "none of ours: the greatest is 0"
    );
    let mine = w.bf(C2, 0);
    assert_eq!(w.scan(&f, src), vec![C4]);
    let _ = mine;
    w.bf(C4, 0);
    assert!(w.scan(&f, src).is_empty());
}

/// CR 119.1: "power at most your life total" reads the controller's life.
#[test]
fn a_life_total_is_read_now() {
    let mut w = W::new(4);
    let f = spec(compile(power(Cmp::Le, expr(Expr::Life(PlayerRef::You)))));
    creatures(&mut w);
    let src = w.bf(PLAIN_GROUND, 0);
    w.lose_life(0, 38);
    assert_eq!(w.scan(&f, src), vec![C1, C2]);
    w.lose_life(0, 1);
    assert_eq!(w.scan(&f, src), vec![C1]);
}

/// CR 113.7a, 608.2h: the source's power is read from the source while it is
/// the object it was, and 0 once it is gone with no last known information
/// held: the atom fails, it does not hold for every creature.
#[test]
fn a_source_property_is_read_live_and_a_gone_source_reads_zero() {
    let mut w = W::new(5);
    let f = spec(compile(power(
        Cmp::Le,
        expr(Expr::Of(Prop::Power, IrRef::Source)),
    )));
    creatures(&mut w);
    let src = w.bf(SRC, 0);
    assert_eq!(w.scan(&f, src), vec![C1, C2, SRC]);
    w.bury(src);
    assert!(w.scan(&f, src).is_empty());
}
