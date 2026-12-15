//! A real land that adds one mana of any colour in its controller's
//! commander colour identity (CR 903.4, 903.4f), chosen from the pool by
//! its shape, never by name: one `{T}` ability, an `AddManaChoice` limited
//! by identity. It compiles to one ability per colour, each carrying its
//! colour's bit, and in a four-seat Commander game it pays the commander's
//! colours and no other; a seat with no commander gets nothing from it.
//! Armed: zero allocations. Prints counts only. Skips, saying so, when the
//! release is absent.

gx_alloc::install!();

mod pinned_cards;

use gx_bench::real::RealBook;
use gx_core::control::activate::potential;
use gx_core::control::commander;
use gx_core::control::game::{Options, Setup};
use gx_core::control::{Ctx, Env, StoreRng};
use gx_core::mana::pays;
use gx_front::ir::ability::Ability;
use gx_front::ir::cost::CostPart;
use gx_front::ir::effect::Effect;
use gx_front::lower::Lowered;
use gx_front::ogram;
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

fn pool(ids: &[&str]) -> Option<Vec<Lowered>> {
    let dir = ogram::default_dir()?;
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    Some(pinned_cards::lower_ids(&rel, ids))
}

/// A card whose abilities include a `{T}` ability that is an identity
/// choice of mana.
fn identity_source(l: &Lowered) -> bool {
    l.card.abilities.iter().any(|a| {
        matches!(a, Ability::Activated { cost, body, .. }
            if cost.parts == [CostPart::Tap]
                && matches!(body.effects.as_slice(),
                    [Effect::AddManaChoice { identity: true, .. }]))
    })
}

fn popcount(l: &Lowered) -> u32 {
    gx_compile::layout::identity(&l.card).count_ones()
}

#[test]
fn a_real_identity_land_pays_the_commanders_colours() {
    let Some(pool) = pool(&[LAND, CMDR]) else {
        println!("real_cmdr_mana: SKIP: {}", ogram::ABSENT);
        return;
    };
    const LAND: &str = "0895c9b7-ae7d-4bb3-af17-3b75deb50a25";
    const CMDR: &str = "0006faf6-7a61-426c-9034-579f2cfcfa83";
    let by_id = |id: &str| {
        pool.iter()
            .find(|l| l.oracle_id == id)
            .unwrap_or_else(|| panic!("pinned card {id} lowers"))
    };
    let land = by_id(LAND);
    assert!(identity_source(land), "pinned identity source {LAND}");
    let row = gx_compile::layout::compile(&land.card, &Default::default())
        .expect("pinned identity source compiles");
    let bits: Vec<u8> = row.abilities.iter().map(|a| a.identity).collect();
    println!("real_cmdr_mana: abilities per source: {}", bits.len());
    assert_eq!(bits, [1, 2, 4, 8, 16], "one ability per colour, its bit");
    // A commander of one to four colours, whose identity the source must follow.
    let cmdr = by_id(CMDR);
    assert!(
        (1..5).contains(&popcount(cmdr))
            && !identity_source(cmdr)
            && gx_compile::layout::compile(&cmdr.card, &Default::default()).is_ok(),
        "pinned commander {CMDR} compiles with one to four colours"
    );
    let id = gx_compile::layout::identity(&cmdr.card);
    let book = RealBook::of(&[land, cmdr]).expect("the program");
    assert!(book.features().flex_mana);
    assert_eq!(book.identity(2), id, "the program serves the identity");
    assert_eq!(book.identity(1), 0, "a land of no colour");
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    g.set_rng(&Xoshiro256::from_seed(5));
    let deck = [1u16; 40];
    let decks: [&[u16]; 4] = [&deck; 4];
    let lists: [&[u16]; 4] = [&[2], &[], &[], &[]];
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &book, &mut *x);
    let mut log = ();
    let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
    let armed = gx_alloc::check::arm();
    let setup = Setup {
        decks: &decks,
        life: 40,
        format: 0,
    };
    commander::start_with(&mut cx, &setup, &lists, Options::DEFAULT).unwrap();
    for (k, seat) in [0u8, 1].into_iter().enumerate() {
        let b = cx.batch().unwrap();
        let to = pack_dest(zone::battlefield(4), Pos::Bottom);
        let ev = Event::zone_move(b, 300 + k as u32, to, Cause::Create).with_b(1);
        let o = cx.emit_with(&ev, &[]).unwrap();
        cx.g.slots[o.slot as usize].set_controller(seat);
    }
    let (mine, none) = (potential(&mut cx, 0), potential(&mut cx, 1));
    let pip = |c: usize| {
        let mut p = [0u8; 8];
        p[c] = 1;
        p
    };
    let paid = [0, 1, 2, 3, 4].map(|c| pays(&mine, &pip(c), 0));
    let nothing = (0..5).any(|c| pays(&none, &pip(c), 0));
    assert_eq!(armed.disarm(), 0);
    for (c, ok) in paid.iter().enumerate() {
        assert_eq!(*ok, id & 1 << c != 0, "colour {c} follows the identity");
    }
    assert!(!nothing, "a seat with no commander gets no mana");
    println!(
        "real_cmdr_mana: commander colours={} paid={}",
        id.count_ones(),
        paid.iter().filter(|p| **p).count()
    );
}
