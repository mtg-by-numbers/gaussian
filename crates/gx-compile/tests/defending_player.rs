//! Compiling "controlled by the defending player of the source" (CR 506.2):
//! `Relation::DefendingPlayerOfSource` is the `DEFENDING_PLAYER` atom, read
//! only where the engine fills the source's defending player (a target spec).
//! `Relation::EventSubject` ("that player controls", CR 603.2) is the
//! `EVENT_PLAYER` atom, read only by a triggered ability's target.

gx_alloc::install!();

use gx_compile::filter::{self, Site, Subtypes, fills};
use gx_compile::layout;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, PlayerRef, PlayerSet, Relation};
use gx_ir::value::Value;
use gx_prog::filter::{atom, cmp};

fn defended() -> Filter {
    Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::DefendingPlayerOfSource),
    ])
}

/// A target spec reads the atom and its filter asks for the defending player.
#[test]
fn a_target_filter_compiles_to_the_defending_player_atom() {
    let f = filter::compile_with(
        &defended(),
        Site::Other,
        &Subtypes::default(),
        fills::TARGET,
    )
    .expect("a target filter compiles");
    assert!(f.reads_defending());
    assert!(
        f.atoms
            .iter()
            .take(usize::from(f.atoms_n))
            .any(|a| a.kind == atom::DEFENDING_PLAYER && a.cmp == cmp::EQ),
        "the atom is in the filter"
    );
}

/// A site whose engine does not fill it refuses by name, never reads nothing.
#[test]
fn a_site_that_does_not_fill_it_refuses() {
    for site in [
        Site::Routine,
        Site::Cost,
        Site::Static,
        Site::TriggerSubject,
    ] {
        let e =
            filter::compile_with(&defended(), site, &Subtypes::default(), 0).expect_err("refused");
        assert_eq!(e, "engine:defending player site");
    }
}

/// "Not controlled by the defending player" is the atom's `NE`.
#[test]
fn the_negation_is_the_ne_comparison() {
    let f = Filter::Not(Box::new(Filter::Controller(
        Relation::DefendingPlayerOfSource,
    )));
    let f = filter::compile_with(&f, Site::Other, &Subtypes::default(), fills::TARGET)
        .expect("compiles");
    assert!(
        f.atoms
            .iter()
            .take(usize::from(f.atoms_n))
            .any(|a| a.kind == atom::DEFENDING_PLAYER && a.cmp == cmp::NE)
    );
}

/// "An artifact that player controls": the triggering event's player (CR 603.2).
fn event_players() -> Filter {
    Filter::AllOf(vec![
        Filter::Type(CardType::Artifact),
        Filter::Controller(Relation::EventSubject),
    ])
}

/// A target spec reads the event's player through the `EVENT_PLAYER` atom; its
/// negation is the atom's `NE`.
#[test]
fn a_target_filter_compiles_to_the_event_player_atom() {
    let st = Subtypes::default();
    let has = |f: &Filter, c: u8| {
        let f = filter::compile_with(f, Site::Other, &st, fills::TARGET).expect("compiles");
        f.reads_event_player()
            && f.atoms
                .iter()
                .take(usize::from(f.atoms_n))
                .any(|a| a.kind == atom::EVENT_PLAYER && a.cmp == c)
    };
    assert!(has(&event_players(), cmp::EQ));
    let not = Filter::Not(Box::new(Filter::Controller(Relation::EventSubject)));
    assert!(has(&not, cmp::NE));
}

/// A site whose engine does not fill the event's player refuses by name, and so
/// does "that player owns".
#[test]
fn the_event_player_elsewhere_refuses() {
    let site = "engine:event player site";
    for s in [
        Site::Routine,
        Site::Cost,
        Site::Static,
        Site::TriggerSubject,
    ] {
        let e = filter::compile_with(&event_players(), s, &Subtypes::default(), 0);
        assert_eq!(e.expect_err("refused"), site, "{s:?}");
    }
    let owned = Filter::Owner(Relation::EventSubject);
    let e = filter::compile_with(&owned, Site::Other, &Subtypes::default(), fills::TARGET);
    assert_eq!(e.expect_err("refused"), site);
}

/// A spell's target has no triggering event: it refuses (CR 603.2).
#[test]
fn a_spell_target_refuses_the_event_player() {
    use gx_ir::ability::Ability;
    use gx_ir::card::Card;
    use gx_ir::effect::{Body, Effect, Players, Target, TargetKind};
    use gx_ir::filter::{ObjRef, ObjSet, Zone};
    let card = Card {
        types: vec![CardType::Sorcery],
        abilities: vec![Ability::Spell(Body {
            targets: vec![Target {
                kind: TargetKind::Object(Zone::Battlefield),
                filter: event_players(),
                players: Players::All,
            }],
            effects: vec![Effect::Destroy(ObjSet::One(ObjRef::Target(0)))],
            ..Default::default()
        })],
        ..Card::default()
    };
    let e = gx_compile::layout::compile(&card, &Subtypes::default());
    assert_eq!(e.err().as_deref(), Some("engine:event player site"));
}

/// An attack trigger of a creature whose body makes `who` lose 1 life.
fn lose_life_of(who: PlayerRef) -> Card {
    Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Triggered {
            event: TriggerEvent::Attacks(Filter::SameObject(ObjRef::Source)),
            body: Body {
                effects: vec![Effect::LoseLife(PlayerSet::One(who), Value::Fixed(1))],
                ..Default::default()
            },
        }],
        ..Card::default()
    }
}

/// CR 506.2, 508.5: the source's defending player is read as a player
/// operand, a `GET` of the source's defending property, never the controller.
#[test]
fn the_defending_player_of_the_source_compiles_as_a_player_operand() {
    let row = layout::compile(
        &lose_life_of(PlayerRef::DefendingPlayerOf(ObjRef::Source)),
        &Subtypes::default(),
    )
    .expect("compiles");
    let defending = format!("{row:?}");
    let you = format!(
        "{:?}",
        layout::compile(&lose_life_of(PlayerRef::You), &Subtypes::default()).expect("compiles")
    );
    assert_ne!(defending, you, "reads the defending seat, not the controller");
}

/// Any other object keeps a refusal by name.
#[test]
fn the_defending_player_of_another_object_refuses() {
    let e = layout::compile(
        &lose_life_of(PlayerRef::DefendingPlayerOf(ObjRef::Target(0))),
        &Subtypes::default(),
    )
    .expect_err("refused");
    assert_eq!(e, "engine:defending player of object");
}

/// CR 506.2, 509.1b, 611.3a: "can't be blocked as long as the defending player controls a land" is a
/// combat check with the place of its condition, a count of that player's permanents. On a set, whose
/// members each have a defending player of their own (CR 508.5a), it refuses.
#[test]
fn a_condition_on_the_defending_player_stands_beside_the_check() {
    use gx_ir::change::Change;
    use gx_ir::filter::{ObjSet, Zone};
    use gx_ir::rule::Rule;
    use gx_ir::statics::{Scope, StaticAbility, StaticCond};
    use gx_prog::player_rule::gate;
    let of = |scope: Scope| {
        let s = StaticAbility {
            scope,
            changes: vec![Change::Rule(Box::new(Rule::CantBeBlocked))],
            cond: Some(StaticCond::DefenderControls {
                filter: Box::new(Filter::Type(CardType::Land)),
                n: 2,
            }),
        };
        let card = Card {
            types: vec![CardType::Creature],
            abilities: vec![Ability::Static(s)],
            ..Card::default()
        };
        layout::compile(&card, &Subtypes::default())
    };
    let row = of(Scope::This).expect("compiles");
    assert_eq!((row.combat.len(), row.repl_conds.len()), (1, 1));
    assert_eq!(gate::index(row.combat[0].cond()), Some(0));
    let (cond, _) = &row.repl_conds[0];
    assert_eq!((cond.cmp, cond.value), (cmp::GE, 2));
    assert!(cond.filter.reads_defending());
    let all = Scope::Objects(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::Type(CardType::Creature),
    });
    assert_eq!(of(all).err().as_deref(), Some("engine:defending player condition scope"));
}
