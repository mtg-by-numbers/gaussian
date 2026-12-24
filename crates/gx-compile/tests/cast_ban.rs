//! `Repl::CantCast` compiles to a `CANT_CAST` player rule of its face that names the players it
//! binds (CR 101.2, 601.3), and to nothing anywhere else.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::{player_rule, replace};
use gx_ir::ability::Repl;
use gx_ir::filter::{CardType, Filter, PlayerRef, PlayerSet};
use gx_prog::player_rule::{MAX_PER_FACE, ban, bans, kind};

const CREATURE: Filter = Filter::Type(CardType::Creature);

#[test]
fn each_player_set_a_ban_can_name_has_its_own_number() {
    let st = Subtypes::default();
    for (who, n) in [
        (PlayerSet::One(PlayerRef::You), ban::YOU),
        (PlayerSet::Opponents(PlayerRef::You), ban::OPPONENTS),
        (PlayerSet::All, ban::EACH),
    ] {
        let mut out = Vec::new();
        player_rule::ban((who, &CREATURE), &st, &mut out).expect("compiles");
        assert_eq!((out.len(), out[0].kind, out[0].n), (1, kind::CANT_CAST, n));
        assert!(bans(&out));
    }
    // Whom each number binds, seat 1 being the controller; 0 is no player set.
    for (who, want) in [
        (ban::YOU, [false, true, false]),
        (ban::OPPONENTS, [true, false, true]),
        (ban::EACH, [true, true, true]),
        (0, [false, false, false]),
    ] {
        assert_eq!([0, 1, 2].map(|c| ban::binds(who, 1, c)), want);
    }
}

#[test]
fn another_player_set_a_full_face_and_another_site_refuse() {
    let st = Subtypes::default();
    let mut out = Vec::new();
    let except = PlayerSet::OpponentsExcept(PlayerRef::You);
    assert!(player_rule::ban((except, &CREATURE), &st, &mut out).is_err());
    for _ in 0..MAX_PER_FACE {
        player_rule::ban((PlayerSet::All, &CREATURE), &st, &mut out).expect("fits");
    }
    assert!(player_rule::ban((PlayerSet::All, &CREATURE), &st, &mut out).is_err());
    let r = Repl::CantCast {
        who: PlayerSet::All,
        spells: CREATURE,
    };
    let (mut defs, mut rows) = (Vec::new(), Vec::new());
    let mut pf = replace::ProgFilters::new(&st, &mut rows);
    assert_eq!(
        replace::row(&r, &mut defs, &mut pf),
        Err("engine:cast ban site".to_owned())
    );
    assert!(defs.is_empty());
}
