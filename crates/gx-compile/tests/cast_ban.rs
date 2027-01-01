//! `Repl::CantCast` compiles to a `CANT_CAST` player rule of its face that names the players it
//! binds (CR 101.2, 601.3), optionally gated via `Program::repl_cond`, and to nothing anywhere else.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::Row;
use gx_compile::{player_rule, replace};
use gx_ir::ability::Repl;
use gx_ir::arith::{Expr, History};
use gx_ir::filter::{CardType, Filter, PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value};
use gx_prog::player_rule::{MAX_PER_FACE, PlayerRule, ban, bans, kind, whom};
use gx_prog::spell::{cond, tally};

const CREATURE: Filter = Filter::Type(CardType::Creature);

#[test]
fn each_player_set_a_ban_can_name_has_its_own_number() {
    let st = Subtypes::default();
    for (who, bits) in [
        (PlayerSet::One(PlayerRef::You), whom::CONTROLLER),
        (PlayerSet::Opponents(PlayerRef::You), whom::OPPONENTS),
        (PlayerSet::All, whom::EACH),
    ] {
        let mut row = Row::default();
        player_rule::ban((who, &CREATURE), None, &st, &mut row).expect("compiles");
        assert_eq!(
            (
                row.player_rules.len(),
                row.player_rules[0].kind,
                row.player_rules[0].n
            ),
            (1, kind::CANT_CAST | bits, 0)
        );
        assert!(bans(&row.player_rules));
        assert!(!ban::is_cond(row.player_rules[0].n));
        assert!(row.repl_conds.is_empty());
    }
    // CR 307.5: the time of a sorcery is a bit of the rule, not a condition row.
    let shut = Cond::Not(Box::new(Cond::SorceryTime(PlayerRef::EventSubject)));
    let mut row = Row::default();
    player_rule::ban((PlayerSet::All, &CREATURE), Some(&shut), &st, &mut row).expect("compiles");
    assert_eq!(row.player_rules[0].n, ban::NOT_SORCERY_TIME);
    assert!(!ban::is_cond(row.player_rules[0].n) && row.repl_conds.is_empty());
    // Conditional bans store their condition in `repl_conds` and register tally clamps.
    let caster = PlayerSet::One(PlayerRef::EventSubject);
    let cast_one = Cond::Compare(
        Value::Expr(Box::new(Expr::TurnHistory(caster, History::SpellsCast))),
        Cmp::Ge,
        Value::Fixed(1),
    );
    for (ir, want_kind) in [
        (Cond::ActivePlayerIs(PlayerRef::You), cond::ACTIVE),
        (
            Cond::Not(Box::new(Cond::ActivePlayerIs(PlayerRef::EventSubject))),
            cond::ACTIVE,
        ),
        (Cond::DuringCombat, cond::DURING_COMBAT),
        (cast_one.clone(), cond::TURN_HISTORY),
    ] {
        let mut row = Row::default();
        player_rule::ban((PlayerSet::All, &CREATURE), Some(&ir), &st, &mut row).expect("compiles");
        let n = row.player_rules[0].n;
        assert!(ban::is_cond(n));
        assert_eq!(ban::cond_idx(n), 0);
        assert_eq!(row.repl_conds.len(), 1);
        assert_eq!(row.repl_conds[0].0.kind, want_kind);
    }
    let mut row = Row::default();
    player_rule::ban((PlayerSet::All, &CREATURE), Some(&cast_one), &st, &mut row)
        .expect("compiles");
    assert_eq!(
        row.repl_conds[0].0.tally_id(),
        Some(tally::CASTS | tally::EVENT_SEAT)
    );
    assert!(row.tally_clamp().of(usize::from(tally::CASTS)) >= 2);
    assert_ne!(row.tally_clamp().reads() & (1 << tally::CASTS), 0);
    // Whom the bits bind, seat 1 being the controller; both bits are the player the permanent names, whom the store knows.
    for (who, want) in [
        (whom::CONTROLLER, [false, true, false]),
        (whom::OPPONENTS, [true, false, true]),
        (whom::EACH, [true, true, true]),
        (whom::MASK, [false, false, false]),
    ] {
        let rule = PlayerRule {
            kind: kind::CANT_CAST | who,
            ..PlayerRule::NONE
        };
        assert_eq!(rule.what(), kind::CANT_CAST);
        assert_eq!([0, 1, 2].map(|c| rule.binds(c == 1)), want);
    }
}

#[test]
fn another_player_set_a_full_face_and_another_site_refuse() {
    let st = Subtypes::default();
    let mut row = Row::default();
    let except = PlayerSet::OpponentsExcept(PlayerRef::You);
    assert!(player_rule::ban((except, &CREATURE), None, &st, &mut row).is_err());
    for _ in 0..MAX_PER_FACE {
        player_rule::ban((PlayerSet::All, &CREATURE), None, &st, &mut row).expect("fits");
    }
    assert!(player_rule::ban((PlayerSet::All, &CREATURE), None, &st, &mut row).is_err());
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

#[test]
fn a_condition_no_evaluator_answers_outside_a_trigger_is_refused_by_name() {
    let st = Subtypes::default();
    // "If its alternative cost was paid" is a trigger's row: a ban that asked it
    // would read every answer as "not met" (CR 101.2).
    let paid = Cond::AltCostPaid(gx_ir::casting::AltCost::Evoke);
    let mut row = Row::default();
    assert_eq!(
        player_rule::ban((PlayerSet::All, &CREATURE), Some(&paid), &st, &mut row),
        Err("engine:condition ALT_PAID outside a trigger".to_owned())
    );
    assert!(row.player_rules.is_empty() && row.repl_conds.is_empty());
}

#[test]
fn a_ban_may_ask_how_the_opponents_compare() {
    let st = Subtypes::default();
    for (ir, want) in [
        (
            Cond::OpponentCount(CREATURE, Cmp::Ge, Value::Fixed(3)),
            cond::OPP_COUNT,
        ),
        (
            Cond::OpponentHasMore(gx_ir::flow::Measure::Life),
            cond::OPP_MORE_LIFE,
        ),
    ] {
        let mut row = Row::default();
        player_rule::ban((PlayerSet::All, &CREATURE), Some(&ir), &st, &mut row).expect("compiles");
        assert_eq!(row.repl_conds[0].0.kind, want);
    }
}

/// "With the same name as the exiled card" (CR 201.2a, 607.2a) is a ban on a name the permanent has for itself; of
/// another set of objects it refuses, and so does a face that exiles nothing.
#[test]
fn a_ban_on_the_exiled_cards_name_says_whose_names_it_reads() {
    use gx_ir::filter::{ObjSet, SetProp, Zone};
    let of = |zone, filter| {
        let players = None;
        let set = ObjSet::Zone {
            zone,
            players,
            filter,
        };
        let mut row = Row::default();
        let spells = Filter::SharesWithSet(SetProp::Name, Box::new(set));
        player_rule::ban(
            (PlayerSet::All, &spells),
            None,
            &Subtypes::default(),
            &mut row,
        )
        .map(|()| row)
    };
    let row = of(Zone::Exile, Filter::ExiledWith { link: 0 }).expect("compiles");
    let rule = &row.player_rules[0];
    assert_eq!((rule.what(), rule.n), (kind::CANT_CAST, ban::EXILED));
    let mut chosen = Row::default();
    player_rule::ban(
        (PlayerSet::All, &Filter::ChosenName),
        None,
        &Subtypes::default(),
        &mut chosen,
    )
    .expect("compiles");
    assert_eq!(rule.filter, chosen.player_rules[0].filter);
    assert_eq!(chosen.player_rules[0].n, 0);
    for (zone, f) in [
        (Zone::Exile, Filter::Any),
        (Zone::Graveyard, Filter::ExiledWith { link: 0 }),
    ] {
        assert_eq!(
            of(zone, f).err().as_deref(),
            Some("engine:cast ban on the names of a set")
        );
    }
}
