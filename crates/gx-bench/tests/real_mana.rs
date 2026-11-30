//! A real land with a choice of two colours (CR 106.1, 605.1a, 605.3a,
//! 601.2g), chosen from the pool by its shape, never by name: its one
//! `{T}` ability adds one mana of either of two colours. It lowers to a
//! choice, compiles to one mana ability per colour, makes the program say
//! it has flexible mana, and two copies on the battlefield pay one pip of
//! each colour but not two of one. Armed: zero allocations. Prints counts
//! only. Skips, saying so, when the release is absent.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_core::control::activate::potential;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Env, StoreRng};
use gx_core::mana::pays;
use gx_front::ir::ability::Ability;
use gx_front::ir::cost::CostPart;
use gx_front::ir::effect::{Effect, Mana};
use gx_front::ir::filter::CardType;
use gx_front::lower::{self, Lowered};
use gx_front::ogram;
use gx_state::event::{Event, mana};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::Program;

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

fn pool() -> Option<Vec<Lowered>> {
    let dir = ogram::default_dir()?;
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    Some(lower::cached(&rel).expect("the faces decode"))
}

/// The first two colours of a permanent card whose only abilities are
/// `{T}` mana abilities, one of them "add one mana of any one of these
/// colours" (two or more colours, no colourless).
fn choice_land(l: &Lowered) -> Option<[Mana; 2]> {
    if l.card.is(CardType::Instant) || l.card.is(CardType::Sorcery) {
        return None;
    }
    let mut out = None;
    for a in &l.card.abilities {
        let Ability::Activated { cost, body, .. } = a else {
            return None;
        };
        if cost.parts != [CostPart::Tap] || !body.targets.is_empty() {
            return None;
        }
        match body.effects.as_slice() {
            [
                Effect::AddManaChoice {
                    colours,
                    amount: 1,
                    identity: false,
                },
            ] => match colours.as_slice() {
                &[a, b, ..] if !colours.contains(&Mana::C) => out = Some([a, b]),
                _ => return None,
            },
            [Effect::AddMana(_)] => {}
            _ => return None,
        }
    }
    out
}

#[test]
fn a_real_choice_land_pays_either_colour() {
    let Some(pool) = pool() else {
        println!("real_mana: SKIP: {}", ogram::ABSENT);
        return;
    };
    let lands: Vec<&Lowered> = pool.iter().filter(|l| choice_land(l).is_some()).collect();
    println!(
        "real_mana: two-colour choice lands in the pool: {}",
        lands.len()
    );
    let land = *lands
        .iter()
        .find(|l| gx_compile::layout::compile(&l.card, &Default::default()).is_ok())
        .expect("a choice land compiles");
    let [a, b] = choice_land(land).unwrap();
    let row = gx_compile::layout::compile(&land.card, &Default::default()).unwrap();
    for m in [a, b] {
        let one = row
            .abilities
            .iter()
            .any(|ab| ab.mana && ab.tap && ab.cost == [0; 8] && ab.adds == vec![(m as u8, 1)]);
        assert!(one, "one ability per colour");
    }
    let book = RealBook::of(&[land]).expect("the land's program");
    assert!(book.has_flex_mana());
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    g.set_rng(&Xoshiro256::from_seed(5));
    let deck = [1u16; 40];
    let decks: [&[u16]; 4] = [&deck; 4];
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &book, &mut *x);
    let mut log = ();
    let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
    let armed = gx_alloc::check::arm();
    let setup = Setup {
        decks: &decks,
        life: 20,
        format: 0,
    };
    game::start_with(&mut cx, &setup, game::Options::DEFAULT).unwrap();
    for k in 0..2u32 {
        let b = cx.batch().unwrap();
        let to = pack_dest(zone::battlefield(4), Pos::Bottom);
        let ev = Event::zone_move(b, 300 + k, to, Cause::Create).with_b(1);
        let o = cx.emit_with(&ev, &[]).unwrap();
        cx.g.slots[o.slot as usize].set_controller(0);
    }
    let s = potential(&mut cx, 0);
    let mut both = [0u8; 8];
    both[a as usize] = 1;
    both[b as usize] = 1;
    let mut two = [0u8; 8];
    two[a as usize] = 2;
    two[b as usize] = 1;
    let (one_each, too_many) = (pays(&s, &both, 0), pays(&s, &two, 0));
    let approx = cx.env.mana_approx;
    assert_eq!(armed.disarm(), 0);
    assert_eq!(s.flex.len, 2, "each source is one flexible unit");
    assert_eq!(
        usize::from(mana::ty(s.flex.keys[0])),
        usize::from(mana::NO_TYPE)
    );
    assert!(one_each, "one pip of each colour");
    assert!(!too_many, "three pips from two lands");
    assert_eq!(approx, 0);
}
