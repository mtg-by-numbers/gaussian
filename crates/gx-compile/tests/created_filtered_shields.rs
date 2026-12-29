//! Filtered damage-prevention and die-exile created shields (CR 510.2, 614.1a,
//! 614.6, 615.1, 615.1a, 615.3): `PreventToPlayers`, `DieExileMatching`, and
//! live-filter `PreventToObject`.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::replace::{self, filter, flags, kind, qual, routine};
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Colour, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::shield::PreventToObject;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::disassemble;

fn spell(effects: Vec<Effect>, targets: Vec<Target>) -> Card {
    Card {
        types: vec![CardType::Instant],
        abilities: vec![Ability::Spell(Body { targets, effects, ..Default::default() })],
        ..Card::default()
    }
}

fn dis(ops: &[Op]) -> String {
    let mut s = String::new();
    disassemble(ops, &mut s).expect("disassembles");
    s
}

/// The op of a row with live affected code `code`: only a relation that reads "you"
/// names a seat, whose departure then ends the row (CR 800.4a).
fn keyed(code: u16) -> &'static str {
    match code {
        filter::CREATURE_YOU | filter::YOUR_OBJECT => "SHIELD ctx.controller, #65535, #0",
        _ => "SHIELD #15, #65535, #0",
    }
}

fn bf_set(filter: Filter) -> ObjSet {
    ObjSet::Zone { zone: Zone::Battlefield, players: None, filter }
}

#[test]
fn prevent_to_players_compiles_for_player_sets_sources_and_abilities() {
    let st = Subtypes::default();
    let ptp = |players, sources, combat_only| Effect::PreventToPlayers { players, sources, combat_only };
    let you = PlayerSet::One(PlayerRef::You);

    let row = layout::compile(&spell(vec![ptp(you, Filter::Any, false)], vec![]), &st).unwrap();
    assert!(dis(&row.ops).contains("SHIELD ctx.controller, #65535, #0"));
    let [d] = row.created.as_slice() else { panic!("one def") };
    assert_eq!(
        (d.kind, d.qualifier, d.flags, d.affected, d.source),
        (kind::DAMAGE_DEALT, qual::ANY, flags::PREVENTION, filter::SELF, filter::ANY)
    );

    let tp = Target { kind: TargetKind::Player, filter: Filter::Any, players: Players::All };
    let row = layout::compile(
        &spell(vec![ptp(PlayerSet::One(PlayerRef::Target(0)), Filter::Any, true)], vec![tp]),
        &st,
    ).unwrap();
    assert!(dis(&row.ops).contains("SHIELD r0, #65535, #0"));
    assert_eq!((row.targets.len(), row.created[0].qualifier), (1, qual::COMBAT));

    let row = layout::compile(
        &spell(vec![ptp(PlayerSet::All, Filter::Type(CardType::Creature), true)], vec![]),
        &st,
    ).unwrap();
    let text = dis(&row.ops);
    assert!(text.contains("FOR_EACH_SEAT") && text.contains("SHIELD r0, #65535, #0"), "{text}");
    assert_eq!(row.created[0].source, filter::CREATURE);

    for (src, want) in [
        (Filter::Colour(Colour::R), filter::COLOUR_W + 3),
        (Filter::Type(CardType::Artifact), filter::ARTIFACT),
        (Filter::Controller(Relation::Opponent), filter::OPPONENT),
    ] {
        let r = layout::compile(&spell(vec![ptp(you, src, false)], vec![]), &st).unwrap();
        assert_eq!(r.created[0].source, want);
    }

    let perm = Card {
        types: vec![CardType::Creature],
        pt: Some((1, 1)),
        abilities: vec![
            Ability::Activated {
                cost: gx_ir::cost::Cost::default(),
                limits: gx_ir::ability::Limits::default(),
                body: Body { effects: vec![ptp(you, Filter::Any, true)], ..Default::default() },
            },
            Ability::Triggered {
                event: TriggerEvent::ZoneChange {
                    from: None,
                    to: Zone::Battlefield,
                    objects: Filter::SameObject(ObjRef::Source),
                },
                body: Body {
                    effects: vec![ptp(PlayerSet::Opponents(PlayerRef::You), Filter::Any, false)],
                    ..Default::default()
                },
            },
        ],
        ..Card::default()
    };
    let row = layout::compile(&perm, &st).unwrap();
    assert_eq!((row.abilities[0].created.len(), row.triggers[0].created.len()), (1, 1));

    for (pl, src) in [
        (PlayerSet::All, Filter::Controller(Relation::Opponent)),
        (you, Filter::Subtype("Elf".into())),
    ] {
        let r = layout::compile(&spell(vec![ptp(pl, src, false)], vec![]), &st).unwrap();
        assert_eq!((r.created[0].source, r.created_filters.len()), (filter::PROGRAM, 1));
    }
    // CR 608.2h: whether a source is modified is not kept once it has left; in combat it is there.
    let from = |f, combat_only| layout::compile(&spell(vec![ptp(you, f, combat_only)], vec![]), &st);
    let left = "engine:damage source reads state of a source that has left";
    assert_eq!(from(Filter::Modified, false).unwrap_err(), left);
    for (f, combat_only) in [(Filter::Modified, true), (Filter::Attacking, false), (Filter::Attacking, true)] {
        assert_eq!(from(f, combat_only).unwrap().created_filters.len(), 1);
    }
}

#[test]
fn prevent_to_object_compiles_every_described_set_to_one_live_row() {
    let st = Subtypes::default();
    st.id("Dog").expect("a subtype id");
    let pto = |f, combat_only| Effect::PreventToObject(Box::new(PreventToObject { set: bf_set(f), combat_only }));

    for (f, want) in [
        (Filter::Type(CardType::Creature), filter::CREATURE),
        (Filter::AllOf(vec![Filter::Type(CardType::Creature), Filter::Controller(Relation::You)]), filter::CREATURE_YOU),
        (Filter::AllOf(vec![Filter::Controller(Relation::You), Filter::Type(CardType::Creature)]), filter::CREATURE_YOU),
        (Filter::AllOf(vec![Filter::Type(CardType::Creature), Filter::Controller(Relation::Opponent)]), filter::PROGRAM),
        (Filter::Any, filter::PROGRAM),
        (Filter::AllOf(vec![Filter::Type(CardType::Artifact), Filter::Type(CardType::Creature)]), filter::PROGRAM),
        (Filter::AllOf(vec![Filter::Subtype("Dog".into()), Filter::Controller(Relation::You)]), filter::PROGRAM),
        (Filter::Controller(Relation::You), filter::YOUR_OBJECT),
    ] {
        let row = layout::compile(&spell(vec![pto(f, false)], vec![]), &st).unwrap();
        let text = dis(&row.ops);
        assert!(text.contains(keyed(want)) && !text.contains("FOR_EACH_OBJ"), "{text}");
        assert_eq!(row.created[0].affected, want);
    }
}

#[test]
fn die_exile_matching_compiles_live_filters_and_objects_and_players_pair() {
    let st = Subtypes::default();
    let cr = Filter::Type(CardType::Creature);
    for (objects, want) in [
        (Filter::Any, filter::ANY),
        (cr.clone(), filter::CREATURE),
        (Filter::Controller(Relation::You), filter::YOUR_OBJECT),
        (Filter::AllOf(vec![cr.clone(), Filter::Controller(Relation::Opponent)]), filter::PROGRAM),
        (Filter::AllOf(vec![cr.clone(), Filter::Controller(Relation::You)]), filter::CREATURE_YOU),
        (Filter::AllOf(vec![cr.clone(), Filter::Controller(Relation::Opponent), Filter::Not(Box::new(Filter::Token))]), filter::PROGRAM),
        (Filter::AllOf(vec![cr.clone(), Filter::Owner(Relation::Opponent), Filter::Not(Box::new(Filter::Token))]), filter::PROGRAM),
    ] {
        let row = layout::compile(&spell(vec![Effect::DieExileMatching { objects }], vec![]), &st).unwrap();
        assert!(dis(&row.ops).contains(keyed(want)));
        let [d] = row.created.as_slice() else { panic!("one def") };
        assert_eq!(
            (d.kind, d.zq, d.routine, d.affected),
            (kind::ZONE_MOVE, replace::DIE, routine::code(routine::REDIRECT, routine::ZONE_EXILE), want)
        );
    }

    let pair = layout::compile(
        &spell(
            vec![
                Effect::PreventToPlayers { players: PlayerSet::One(PlayerRef::You), sources: Filter::Any, combat_only: true },
                Effect::PreventToObject(Box::new(PreventToObject {
                    set: bf_set(Filter::AllOf(vec![cr, Filter::Controller(Relation::You)])),
                    combat_only: true,
                })),
            ],
            vec![],
        ),
        &st,
    ).unwrap();
    let text = dis(&pair.ops);
    assert!(text.contains("SHIELD ctx.controller, #65535, #0") && text.contains("SHIELD ctx.controller, #65535, #1"), "{text}");
    assert_eq!((pair.created[0].affected, pair.created[1].affected), (filter::SELF, filter::CREATURE_YOU));
}
