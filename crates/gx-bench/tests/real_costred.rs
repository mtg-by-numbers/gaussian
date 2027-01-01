//! A real cost reducer (CR 601.2f, 118.7), chosen from the pool by its
//! shape, never by name: a permanent whose static ability makes the
//! creature spells its controller casts cost {1} less. It lowers to
//! `Ability::CostMod`, compiles to one row of the program, and in a
//! four-seat game of real cards lowers the cost of a vanilla creature spell
//! by one: a pool of one mana short of the printed cost pays for it with the
//! reducer on the battlefield and never without. Armed: zero allocations.
//! Prints counts only. Skips, saying so, when the release is absent.

gx_alloc::install!();

mod pinned_cards;

use gx_bench::real::RealBook;
use gx_core::control::cast;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_front::ir::ability::Ability;
use gx_front::ir::costred::Who;
use gx_front::ir::filter::{CardType, Filter};
use gx_front::lower::Lowered;
use gx_front::ogram;
use gx_state::event::{EmitStore, Event, EventKind as K, mana};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::Program;

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

/// A permanent with "creature spells you cast cost {1} less" and nothing
/// that is not a plain ability of a permanent.
fn reducer(l: &Lowered) -> bool {
    !l.card.is(CardType::Instant)
        && !l.card.is(CardType::Sorcery)
        && l.card.abilities.iter().any(|a| match a {
            Ability::CostMod(m) => {
                m.who == Who::You
                    && !m.increase
                    && m.pips == [(None, 1)]
                    && m.spells == Filter::Type(CardType::Creature)
            }
            _ => false,
        })
}

/// A vanilla creature whose cost is generic mana alone, at least two.
fn vanilla(l: &Lowered) -> Option<u8> {
    let c = l.card.cost?;
    (l.card.is(CardType::Creature)
        && l.card.abilities.is_empty()
        && c.pips == [0; 6]
        && c.x == 0
        && c.generic >= 2)
        .then_some(c.generic)
}

fn compiles(l: &Lowered) -> bool {
    gx_compile::layout::compile(&l.card, &Default::default()).is_ok()
}

/// Plays four seats of `creature` decks through their priority decisions
/// with `pool` mana in the deciding seat's pool, and says whether the
/// deciding seat could cast a creature from its hand at one of them.
fn plays(book: &RealBook, reducer_on: bool, pool: u8) -> bool {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    g.set_rng(&Xoshiro256::from_seed(5));
    let deck = [2u16; 40];
    let decks: [&[u16]; 4] = [&deck; 4];
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, book, &mut *x);
    let mut log = ();
    let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
    let setup = Setup {
        decks: &decks,
        life: 40,
        format: 0,
    };
    game::start_with(&mut cx, &setup, game::Options::DEFAULT).unwrap();
    if reducer_on {
        for s in 0..4u32 {
            let b = cx.batch().unwrap();
            let to = pack_dest(zone::battlefield(4), Pos::Bottom);
            let ev = Event::zone_move(b, 300 + s, to, Cause::Create).with_b(1 | s << 24);
            let o = cx.emit_with(&ev, &[]).unwrap();
            cx.g.slots[usize::from(o.slot)].set_controller(s as u8);
        }
    }
    let armed = gx_alloc::check::arm();
    let mut castable = false;
    let mut o = step::<J, (), St, StoreRng>(cx.g, cx.d, &mut (), cx.env).unwrap();
    for _ in 0..400 {
        let Outcome::Decision(dec) = o else { break };
        if dec.kind == DecisionKind::Priority {
            let seat = dec.seat;
            // Top the pool up to exactly `pool` units (CR 106.4).
            let have: u32 = (0..mana::CELLS)
                .map(|i| {
                    u32::from(mana::count(mana::cell(
                        &cx.g.seats[usize::from(seat)].mana_pool,
                        i,
                    )))
                })
                .sum();
            let add = u32::from(pool).saturating_sub(have) as u8;
            let b = cx.batch().unwrap();
            let key = mana::key(0, 5, mana::GENERIC);
            let ev = Event::new(K::AddMana, b)
                .with_seat(seat)
                .with_c(mana::word(key, add));
            cx.emit_with(&ev, &[]).unwrap();
            let r = cx.g.regions();
            let first = zone::segment(r.order, r.zones, r.index, zone::hand(usize::from(seat)))
                .first()
                .copied();
            if let Some(slot) = first {
                castable |= cast::castable(&mut cx, seat, slot).unwrap_or(false);
            }
        }
        o = apply::<J, (), St, StoreRng>(cx.g, cx.d, &mut (), cx.env, dec.tag, 0).unwrap();
    }
    assert_eq!(armed.disarm(), 0);
    castable
}

#[test]
fn a_real_cost_reducer_lowers_a_creature_spell() {
    let Some(dir) = ogram::default_dir() else {
        println!("real_costred: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let pool = pinned_cards::lower_ids(&rel, &[REDUCER, BEAR]);
    const REDUCER: &str = "439bf6d1-bd65-474b-a70c-7fdd446de4bb";
    const BEAR: &str = "24e48968-bfeb-4965-9e06-8b04397fcb53";
    let by_id = |id: &str| {
        pool.iter()
            .find(|l| l.oracle_id == id)
            .unwrap_or_else(|| panic!("pinned card {id} lowers"))
    };
    let red = by_id(REDUCER);
    assert!(reducer(red) && compiles(red), "pinned reducer compiles");
    let bear = by_id(BEAR);
    assert!(compiles(bear), "pinned vanilla creature compiles");
    let cost = vanilla(bear).expect("pinned vanilla creature shape");
    let row = gx_compile::layout::compile(&red.card, &Default::default()).unwrap();
    assert_eq!(row.cost_mods.mods.len(), 1, "one row");
    let book = RealBook::of(&[red, bear]).expect("the program");
    assert!(book.has_cost_mods());
    assert_eq!(book.cost_mods(1, 0).len(), 1);
    assert!(book.cost_mods(2, 0).is_empty());
    assert!(plays(&book, true, cost - 1), "one short, with the reducer");
    assert!(!plays(&book, true, cost - 2), "two short is still short");
    assert!(!plays(&book, false, cost - 1), "one short, no reducer");
}

/// A modifier whose spell filter is "this spell" is refused at compile: a
/// row is read from the battlefield (CR 601.2f), where its source is no spell.
#[test]
fn a_modifier_of_the_spell_itself_is_refused() {
    use gx_front::ir::card::Card;
    use gx_front::ir::costred::{CostMod, Scale};
    use gx_front::ir::filter::ObjRef;
    let card = Card {
        lights: 0,
        stickers: None,
        types: vec![CardType::Creature],
        supertypes: vec![],
        subtypes: vec![],
        cost: None,
        pt: Some((1, 1)),
        abilities: vec![Ability::CostMod(Box::new(CostMod {
            of: gx_front::ir::costred::Priced::Spells,
            who: Who::You,
            spells: Filter::SameObject(ObjRef::Source),
            pips: vec![(None, 1)],
            increase: false,
            scale: Scale::Fixed,
            coloured_only: false,
            cond: None,
        }))],
        paragraphs: Vec::new(),
    };
    let why = gx_compile::layout::compile(&card, &Default::default()).err();
    assert_eq!(
        why.as_deref(),
        Some("engine:cost modifier of the spell itself")
    );
}
