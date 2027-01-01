//! A pool card with a cycling ability, chosen by that shape and never by
//! name, is listed from its owner's hand with only untapped lands and an
//! empty pool, is not listed from the battlefield, discards itself as its
//! cost and resolves (CR 702.29a, 113.6b, 602.2b, 601.2g). Its compiled row
//! carries the cycling bit the "when you cycle" interface reads (CR 702.29c).
//! A four-seat Commander game, armed: zero allocations while the engine
//! runs. Prints counts only. Skips, saying so, when the release is absent.

gx_alloc::install!();

mod pinned_cards;

use gx_bench::real::RealBook;
use gx_compile::cycling::{CYCLING, HAND};
use gx_core::control::activate::{self, operand};
use gx_core::control::commander;
use gx_core::control::game::{Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, Topic, apply, step};
use gx_core::legal::{self, class, code};
use gx_front::lower::Lowered;
use gx_front::ogram;
use gx_prog::spell::{GENERIC, leg};
use gx_state::event::Event;
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

/// A land: one free `{T}` mana ability adding one unit.
fn plain_land(l: &Lowered) -> bool {
    gx_compile::layout::compile(&l.card, &Default::default()).is_ok_and(|r| {
        r.abilities.len() == 1
            && r.abilities.iter().all(|a| {
                a.mana && a.tap && a.cost == [0; 8] && a.legs.is_empty() && a.adds.len() == 1
            })
    })
}

/// A hand ability with the cycling bit: one to three generic mana, no
/// target, no `{T}`, and one discard (the card itself).
fn cycling_shape(l: &Lowered) -> Option<u8> {
    let r = gx_compile::layout::compile(&l.card, &Default::default()).ok()?;
    let i = r.abilities.iter().position(|a| {
        a.zone == HAND | CYCLING
            && !a.mana
            && !a.tap
            && !a.sorcery
            && a.targets.is_empty()
            && (1..=3).contains(&a.cost[GENERIC])
            && a.cost.iter().sum::<u8>() == a.cost[GENERIC]
            && a.legs.len() == 1
            && a.legs.iter().all(|g| g.kind == leg::DISCARD)
    })?;
    u8::try_from(i).ok()
}

struct Play {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: RealBook,
}

impl Play {
    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap()
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i).unwrap()
    }
    fn code(&mut self, d: &Decision, i: u16) -> u32 {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        let f = cx.frame(d.frame).unwrap();
        legal::nth(&mut cx, f, d.kind, u32::from(i)).unwrap()
    }
    fn index(&mut self, d: &Decision, want: u32) -> Option<u16> {
        (0..d.count).find(|&i| self.code(d, i) == want)
    }
    fn stack(&self) -> usize {
        self.g.zones[zone::stack(4) as usize].len as usize
    }
    fn zone_of(&self, slot: u32) -> u8 {
        self.g.slots[slot as usize].zone
    }
    fn hand(&self, seat: u8) -> usize {
        self.g.zones[zone::hand(usize::from(seat)) as usize].len as usize
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

/// Builds the game for one candidate: card 1 the land, card 2 the candidate;
/// each seat has five lands on the battlefield, and one candidate in its hand
/// (`afield`: on the battlefield instead).
fn game(land: &Lowered, card: &Lowered, afield: bool) -> Play {
    let book = RealBook::of(&[land, card]).expect("the program");
    let mut p = Play {
        g: Box::new(St::EMPTY),
        d: Box::new(Dv::ZERO),
        x: Box::new(Scratch::ZERO),
        book,
    };
    p.g.set_rng(&Xoshiro256::from_seed(5));
    let deck = [1u16; 40];
    let decks: [&[u16]; 4] = [&deck; 4];
    let lists: [&[u16]; 4] = [&[], &[], &[], &[]];
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &p.book, &mut *p.x);
    let mut log = ();
    let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut *p.g, &mut *p.d, &mut log, &mut env);
    let setup = Setup {
        decks: &decks,
        life: 40,
        format: 0,
    };
    commander::start_with(&mut cx, &setup, &lists, Options::DEFAULT).unwrap();
    for seat in 0..4u32 {
        for k in 0..5u32 {
            let b = cx.batch().unwrap();
            let to = pack_dest(zone::battlefield(4), Pos::Bottom);
            let ev = Event::zone_move(b, 300 + 8 * seat + k, to, Cause::Create).with_b(1);
            let o = cx.emit_with(&ev, &[]).unwrap();
            cx.g.slots[o.slot as usize].set_controller(seat as u8);
        }
        let b = cx.batch().unwrap();
        let z = if afield {
            zone::battlefield(4)
        } else {
            zone::hand(seat as usize)
        };
        let ev = Event::zone_move(b, 200 + seat, pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b(2 | seat << 24);
        let o = cx.emit_with(&ev, &[]).unwrap();
        cx.g.slots[o.slot as usize].set_controller(seat as u8);
    }
    p
}

/// The first priority decision, the opening decisions answered by entry 0.
fn priority(p: &mut Play) -> Decision {
    let mut d = decision(p.step());
    while d.kind != DecisionKind::Priority {
        d = decision(p.apply(&d, 0));
    }
    d
}

fn by_id<'a>(pool: &'a [Lowered], id: &str) -> &'a Lowered {
    pool.iter()
        .find(|l| l.oracle_id == id)
        .unwrap_or_else(|| panic!("pinned card {id} lowers"))
}

#[test]
fn a_real_cycling_ability_is_listed_from_a_hand_and_cycles() {
    const LAND: &str = "02500f21-6e15-423e-93ff-891e09fe9904";
    const CARD: &str = "00625242-9348-4ef4-b975-f2ac82fee21d";
    let Some(dir) = ogram::default_dir() else {
        println!("real_cycling: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let pool = pinned_cards::lower_ids(&rel, &[LAND, CARD]);
    let land = by_id(&pool, LAND);
    assert!(plain_land(land), "pinned land {LAND} compiles");
    let card = by_id(&pool, CARD);
    let i = cycling_shape(card).expect("pinned card compiles with the cycling shape");
    // Not listed from the battlefield (CR 113.6b).
    let mut p = game(land, card, true);
    let d = priority(&mut p);
    let any = (0..d.count).map(|k| p.code(&d, k)).any(|c| {
        legal::class_of(c) == class::ACTIVATE
            && activate::split(legal::arg_of(c)).0 >= 200
            && activate::split(legal::arg_of(c)).0 < 204
    });
    assert!(!any, "a cycling ability was offered from the battlefield");

    let mut p = game(land, card, false);
    let d = priority(&mut p);
    let seat = u32::from(d.seat);
    let me = 200 + seat;
    let hand = p.hand(d.seat);
    let want = code(class::ACTIVATE, operand(me as u16, i));
    let at = p
        .index(&d, want)
        .expect("the cycling ability is offered with only lands and an empty pool");
    let armed = gx_alloc::check::arm();
    let mut win = decision(p.apply(&d, at));
    let mut windows = 0;
    while win.kind == DecisionKind::Choose && win.topic == Topic::Mana {
        windows += 1;
        let mana = (0..win.count)
            .find(|&k| legal::class_of(p.code(&win, k)) == class::MANA)
            .expect("a land to tap");
        win = decision(p.apply(&win, mana));
    }
    // The discard, then priority with the ability on the stack.
    while win.kind != DecisionKind::Priority {
        win = decision(p.apply(&win, 0));
    }
    assert_eq!(p.stack(), 1, "the ability is on the stack");
    assert_eq!(
        p.zone_of(me),
        zone::graveyard(seat as usize),
        "discarded as a cost"
    );
    assert_eq!(p.hand(d.seat), hand - 1);
    // Everyone passes: the ability resolves.
    let mut guard = 0;
    while p.stack() > 0 && guard < 20 {
        win = decision(p.apply(&win, 0));
        guard += 1;
    }
    assert_eq!(p.stack(), 0, "it resolved");
    assert_eq!(armed.disarm(), 0, "the engine allocated while armed");
    println!(
        "real_cycling: listed and cycled, windows={windows}, hand {hand} -> {}",
        p.hand(d.seat)
    );
}

/// CR 702.29b, 702.77b: `RealBook::printed_abilities` reports `CYCLING` for a
/// real cycling card, `REINFORCE` for a real reinforce card, and 0 for a plain
/// card (no signature bit; read by `atom::PRINTED` in any zone). The other bits say which kinds of ability
/// a face has (CR 113.1a), and are not asked here.
#[test]
fn real_book_reports_printed_cycling_and_reinforce() {
    use gx_prog::filter::atom::printed;
    use gx_view::ce::part::Program;

    const LAND: &str = "02500f21-6e15-423e-93ff-891e09fe9904";
    const CYCLING_CARD: &str = "00625242-9348-4ef4-b975-f2ac82fee21d";
    const REINFORCE_CARD: &str = "13ec2390-e08a-4645-99e9-bac7e41917bb";
    let Some(dir) = ogram::default_dir() else {
        println!("real_cycling: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let pool = pinned_cards::lower_ids(&rel, &[LAND, CYCLING_CARD, REINFORCE_CARD]);
    let land = by_id(&pool, LAND);
    let cyc = by_id(&pool, CYCLING_CARD);
    let rnf = by_id(&pool, REINFORCE_CARD);
    let book = RealBook::of(&[land, cyc, rnf]).expect("the program");
    let signs = |card| book.printed_abilities(card, 0) & (printed::CYCLING | printed::REINFORCE);
    assert_eq!(signs(1), 0);
    assert_eq!(signs(2), printed::CYCLING);
    assert_eq!(signs(3), printed::REINFORCE);
}
