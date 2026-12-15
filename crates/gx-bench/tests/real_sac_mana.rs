//! A real artifact whose one `{T}` ability, with the cost "sacrifice this",
//! adds one mana of any colour (CR 106.1, 605.3a, 601.2g, 602.2b), chosen
//! by that shape and never by name. It compiles to one ability per colour,
//! each carrying the sacrifice, and its source pays one pip of any colour
//! (a coloured cost as well as a generic one). Armed: zero allocations.
//! Prints counts only. Skips, saying so, when the release is absent.

gx_alloc::install!();

mod pinned_cards;

use gx_bench::real::RealBook;
use gx_core::control::activate::potential;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Env, StoreRng};
use gx_core::mana::pays;
use gx_front::lower::Lowered;
use gx_front::ogram;
use gx_prog::spell::{GENERIC, leg};
use gx_state::event::Event;
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::Program;

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

/// Five abilities, one per colour: each a free `{T}` mana ability with one
/// self-sacrifice leg adding one unit of that colour.
fn any_colour_sac(l: &Lowered) -> bool {
    gx_compile::layout::compile(&l.card, &Default::default()).is_ok_and(|r| {
        r.abilities.len() == 5
            && r.abilities.iter().enumerate().all(|(i, a)| {
                a.mana
                    && a.tap
                    && a.cost == [0; 8]
                    && a.legs.len() == 1
                    && a.legs.iter().all(|g| g.kind == leg::SACRIFICE_SELF)
                    && a.adds == vec![(i as u8, 1)]
            })
    })
}

#[test]
fn a_real_any_colour_sacrifice_source_pays_a_coloured_cost() {
    let dir = ogram::default_dir();
    let Some(dir) = dir else {
        println!("real_sac_mana: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let pool = pinned_cards::lower_ids(&rel, &[CARD]);
    const CARD: &str = "b5eb72bb-897f-4911-a797-3153c31df3e0";
    let card = pool
        .iter()
        .find(|l| l.oracle_id == CARD)
        .expect("pinned sacrifice mana source lowers");
    assert!(
        any_colour_sac(card),
        "pinned sacrifice mana source compiles"
    );
    let book = RealBook::of(&[card]).expect("the card's program");
    // The flag counts cost-free abilities only: false for this card.
    assert!(!book.features().flex_mana);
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
    let b = cx.batch().unwrap();
    let to = pack_dest(zone::battlefield(4), Pos::Bottom);
    let ev = Event::zone_move(b, 300, to, Cause::Create).with_b(1);
    let o = cx.emit_with(&ev, &[]).unwrap();
    cx.g.slots[o.slot as usize].set_controller(0);
    let s = potential(&mut cx, 0);
    let approx = cx.env.mana_approx;
    let mut results = [false; 6];
    for (c, r) in results.iter_mut().enumerate() {
        let mut p = [0u8; 8];
        if c < 5 {
            p[c] = 1;
        } else {
            p[GENERIC] = 1;
        }
        *r = pays(&s, &p, 0);
    }
    assert_eq!(armed.disarm(), 0);
    assert_eq!(s.flex.len, 1, "the source is one flexible unit");
    assert_eq!(approx, 0, "no approximation");
    assert_eq!(results, [true; 6], "every colour and a generic pip");
}
