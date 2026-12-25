//! `Repl::SkipStep` (and `Repl::When` around it) compiles to a `SKIP_STEP`
//! player rule of its face (CR 614.10), carrying its conditional replacement
//! row in `Row::repl_conds` when gated, and refuses unsupported sections,
//! player sets, full faces, or direct replacement-table sites.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::{layout, player_rule, replace};
use gx_ir::ability::{Ability, Repl, Step};
use gx_ir::card::Card;
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value as Num};
use gx_prog::player_rule::{MAX_PER_FACE, ban, kind, skip, skips};

#[test]
fn unconditional_skip_step_encodes_players_and_step() {
    let st = Subtypes::default();
    for (who, step, want_who, want_step) in [
        (PlayerSet::One(PlayerRef::You), Step::Draw, ban::YOU, 2),
        (
            PlayerSet::Opponents(PlayerRef::You),
            Step::Upkeep,
            ban::OPPONENTS,
            1,
        ),
        (PlayerSet::All, Step::Untap, ban::EACH, 0),
    ] {
        let card = Card {
            types: vec![CardType::Enchantment],
            abilities: vec![Ability::Replacement(Repl::SkipStep { who, step })],
            ..Card::default()
        };
        let row = layout::compile(&card, &st).expect("compiles");
        assert!(row.repl.is_empty());
        assert!(row.repl_conds.is_empty());
        assert_eq!(row.player_rules.len(), 1);
        let r = row.player_rules[0];
        assert_eq!(r.kind, kind::SKIP_STEP);
        assert!(!skip::is_cond(r.n));
        assert_eq!(skip::who(r.n), want_who);
        assert_eq!(skip::step(r.n), want_step);
        assert!(skips(&row.player_rules));
    }
}

#[test]
fn conditional_skip_step_stores_cond_row_and_affected_filter() {
    let st = Subtypes::default();
    let cond = Cond::Compare(
        Num::Count(Box::new(ObjSet::Zone {
            zone: Zone::Hand,
            players: Some(PlayerSet::One(PlayerRef::You)),
            filter: Filter::Any,
        })),
        Cmp::Eq,
        Num::Fixed(0),
    );
    let card = Card {
        types: vec![CardType::Enchantment],
        abilities: vec![Ability::Replacement(Repl::When {
            cond: Box::new(cond),
            repl: Box::new(Repl::SkipStep {
                who: PlayerSet::One(PlayerRef::You),
                step: Step::Upkeep,
            }),
        })],
        ..Card::default()
    };
    let row = layout::compile(&card, &st).expect("compiles");
    assert_eq!(row.player_rules.len(), 1);
    let r = row.player_rules[0];
    assert_eq!(r.kind, kind::SKIP_STEP);
    assert!(skip::is_cond(r.n));
    assert_eq!(skip::step(r.n), 1);
    assert_eq!(skip::cond_idx(r.n), 0);
    assert_eq!(row.repl_conds.len(), 1);
    assert_eq!(row.repl_conds[0].1, replace::filter::YOU);
}

#[test]
fn bad_section_player_full_face_and_direct_site_refuse() {
    let st = Subtypes::default();
    let mut row = layout::Row::default();
    assert_eq!(
        player_rule::skip_step((PlayerSet::All, Step::End), None, &st, &mut row),
        Err("engine:skip step section".to_owned())
    );
    let except = PlayerSet::OpponentsExcept(PlayerRef::You);
    assert_eq!(
        player_rule::skip_step((except, Step::Draw), None, &st, &mut row),
        Err("engine:skip step players".to_owned())
    );
    for _ in 0..MAX_PER_FACE {
        player_rule::skip_step((PlayerSet::All, Step::Untap), None, &st, &mut row).expect("fits");
    }
    assert_eq!(
        player_rule::skip_step((PlayerSet::All, Step::Untap), None, &st, &mut row),
        Err("engine:player rules".to_owned())
    );
    let (mut defs, mut rows) = (Vec::new(), Vec::new());
    let mut pf = replace::ProgFilters::new(&st, &mut rows);
    assert_eq!(
        replace::row(
            &Repl::SkipStep {
                who: PlayerSet::All,
                step: Step::Draw,
            },
            &mut defs,
            &mut pf,
        ),
        Err("engine:skip step site".to_owned())
    );
    assert!(defs.is_empty());
}
