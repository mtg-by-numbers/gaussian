//! A filter that compares against the announced X (CR 107.3a, 601.2b):
//! "target creature with power X or less", "a card with mana value X or
//! less" in a search. The atom carries `cmp::X` and value 0, so the engine
//! reads the X through the filter context. Refused as `engine:filter number`
//! before. Invented filters only (no card data).

gx_alloc::install!();

use gx_compile::filter::{Site, Subtypes, compile_with, compile_x as compile, fills};
use gx_compile::layout;
use gx_ir::ability::{Ability, Limits, Step, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Effect, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Zone};
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::{Candidate, FilterCx, X_UNANNOUNCED, atom, cmp, test};

fn creature_with(p: Prop, c: Cmp) -> Filter {
    Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Compare(p, c, Value::X),
    ])
}

/// CR 107.3a: power X or less is a `POWER` atom, `LE` flagged `X`, value 0.
#[test]
fn power_x_or_less_is_an_x_atom() {
    let f = compile(
        &creature_with(Prop::Power, Cmp::Le),
        Site::SpellTarget,
        &Subtypes::default(),
    )
    .expect("compiles");
    assert!(f.reads_x());
    let a = f.atoms[0];
    assert_eq!((a.kind, a.cmp, a.value), (atom::POWER, cmp::LE | cmp::X, 0));
}

/// The atom reads the context's X; unannounced, it holds (a castability
/// check before CR 601.2b); a negated compare inverts the code.
#[test]
fn the_atom_reads_the_context_x() {
    let f = compile(
        &Filter::Not(Box::new(Filter::Compare(
            Prop::ManaValue,
            Cmp::Gt,
            Value::X,
        ))),
        Site::Other,
        &Subtypes::default(),
    )
    .expect("compiles");
    let c = Candidate {
        mana_value: 3,
        ..Candidate::default()
    };
    let at = |x| {
        test(
            &f,
            &c,
            &FilterCx {
                x,
                ..FilterCx::default()
            },
        )
    };
    assert!(at(3) && at(5) && !at(2));
    assert!(at(X_UNANNOUNCED));
}

/// Where no X is announced (a static, a protection quality) the compare
/// still refuses.
#[test]
fn a_compare_against_x_elsewhere_refuses() {
    let e = gx_compile::filter::compile(
        &creature_with(Prop::ManaValue, Cmp::Le),
        Site::Other,
        &Subtypes::default(),
    )
    .expect_err("refused");
    assert_eq!(e, "engine:filter number");
}

const NUMBER: &str = "engine:filter number";

/// CR 601.2b, 601.2c: a target site fills X, so the filter compiles there;
/// a site that fills nothing still refuses.
#[test]
fn a_target_site_accepts_x_and_a_bare_site_refuses() {
    let f = creature_with(Prop::ManaValue, Cmp::Le);
    for site in [Site::SpellTarget, Site::Other] {
        let ok = compile_with(&f, site, &Subtypes::default(), fills::TARGET).expect("compiles");
        assert!(ok.reads_x());
        assert_eq!(
            compile_with(&f, site, &Subtypes::default(), 0).unwrap_err(),
            NUMBER
        );
    }
}

/// A static scope, a trigger subject and a combat filter have no
/// announcement of X: each refuses, whatever else the site fills.
#[test]
fn the_other_sites_still_refuse_x() {
    let f = creature_with(Prop::ManaValue, Cmp::Le);
    let all = fills::TARGET | fills::COST | fills::COMBAT | fills::ROUTINE;
    for site in [Site::Static, Site::TriggerSubject, Site::Combat] {
        assert_eq!(
            compile_with(&f, site, &Subtypes::default(), all).unwrap_err(),
            NUMBER,
            "{site:?}"
        );
    }
}

/// A cost leg reads the announced X (CR 107.3a, 602.2b): "sacrifice a creature
/// with mana value X" compiles at the cost site and its filter asks for X; a site
/// that fills no X ([`fills::CHOICE`]) refuses it.
#[test]
fn a_cost_leg_reads_the_announced_x() {
    let f = creature_with(Prop::ManaValue, Cmp::Eq);
    let st = Subtypes::default();
    let leg = compile_with(&f, Site::Cost, &st, fills::COST).expect("cost");
    assert!(leg.reads_x());
    assert_eq!(
        compile_with(&f, Site::Cost, &st, fills::CHOICE).unwrap_err(),
        NUMBER
    );
}

fn target_mv_x_or_less() -> Target {
    Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: creature_with(Prop::ManaValue, Cmp::Le),
        players: Players::All,
    }
}

fn destroy_target() -> Vec<Effect> {
    vec![Effect::Destroy(ObjSet::One(ObjRef::Target(0)))]
}

fn x_cost() -> ManaCost {
    ManaCost {
        x: 1,
        ..ManaCost::default()
    }
}

/// CR 601.2b: "{X}: destroy target creature with mana value X or less" is a
/// spell whose target reads X.
#[test]
fn a_spell_target_reading_x_compiles() {
    let card = Card {
        types: vec![CardType::Instant],
        cost: Some(x_cost()),
        abilities: vec![Ability::Spell(Body {
            targets: vec![target_mv_x_or_less()],
            effects: destroy_target(),
            ..Default::default()
        })],
        ..Card::default()
    };
    let row = layout::compile(&card, &Subtypes::default()).expect("compiles");
    assert!(row.x == 1 && row.targets[0].filter.reads_x());
}

fn activated(cost: Vec<CostPart>) -> Card {
    Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: Cost { parts: cost },
            limits: Limits::default(),
            body: Body {
                targets: vec![target_mv_x_or_less()],
                effects: destroy_target(),
                ..Default::default()
            },
        }],
        ..Card::default()
    }
}

/// CR 602.2b: an activated ability announces X first, so its target may read
/// the `{X}` of its cost; with no `{X}` there is no X to read.
#[test]
fn an_activated_target_reads_x_only_with_an_x_cost() {
    let with = activated(vec![CostPart::Mana(x_cost()), CostPart::Tap]);
    layout::compile(&with, &Subtypes::default()).expect("compiles");
    let without = activated(vec![CostPart::Tap]);
    assert_eq!(
        layout::compile(&without, &Subtypes::default()).unwrap_err(),
        NUMBER
    );
}

/// CR 603.3d: a triggered ability announces no X, so its target refuses.
#[test]
fn a_trigger_target_reading_x_refuses() {
    let card = Card {
        types: vec![CardType::Enchantment],
        abilities: vec![Ability::Triggered {
            event: TriggerEvent::Step {
                step: Step::Upkeep,
                players: PlayerSet::One(PlayerRef::You),
            },
            body: Body {
                targets: vec![target_mv_x_or_less()],
                effects: destroy_target(),
                ..Default::default()
            },
        }],
        ..Card::default()
    };
    assert_eq!(
        layout::compile(&card, &Subtypes::default()).unwrap_err(),
        NUMBER
    );
}

/// CR 107.3m, 603.3d: the target of the source's own enters trigger reads the X its spell was cast
/// with, kept as the amount of its event, and not an announced X.
#[test]
fn an_own_enters_trigger_target_reads_the_x_it_was_cast_with() {
    let card = Card {
        types: vec![CardType::Artifact],
        cost: Some(x_cost()),
        abilities: vec![Ability::Triggered {
            event: TriggerEvent::ZoneChange {
                objects: Filter::SameObject(ObjRef::Source),
                from: None,
                to: Zone::Battlefield,
            },
            body: Body {
                targets: vec![target_mv_x_or_less()],
                effects: destroy_target(),
                ..Default::default()
            },
        }],
        ..Card::default()
    };
    let row = layout::compile(&card, &Subtypes::default()).expect("compiles");
    let f = &row.triggers[0].targets[0].filter;
    assert!(f.reads_cast_x() && f.reads_event_amount() && !f.reads_x());
}

/// CR 107.3a: "mana value X plus 1" is the announced X with the constant in the atom.
#[test]
fn x_plus_a_constant_is_the_announced_x_and_the_constant() {
    use gx_ir::arith::Expr;
    let v = Value::Expr(Box::new(Expr::Add(Value::X, Value::Fixed(1))));
    let f = Filter::Compare(Prop::ManaValue, Cmp::Eq, v);
    let f = compile(&f, Site::SpellTarget, &Subtypes::default()).expect("compiles");
    let a = f.atoms[0];
    assert_eq!((a.kind, a.cmp, a.value), (atom::MANA_VALUE, cmp::EQ | cmp::X, 1));
    assert!(f.reads_x());
}

/// CR 700.2a, 601.2b: a target of a mode of a spell may read X, for the modes and X are judged
/// together (`gx-core` `feasible::x::of_modes`).
#[test]
fn a_modal_spell_target_reads_x() {
    let card = Card {
        types: vec![CardType::Instant],
        cost: Some(x_cost()),
        abilities: vec![Ability::Spell(Body {
            targets: vec![target_mv_x_or_less()],
            effects: vec![Effect::Modal(Box::new(gx_ir::modal::Modal {
                modes: vec![
                    (0, destroy_target()),
                    (
                        1,
                        vec![Effect::GainLife(
                            PlayerSet::One(PlayerRef::You),
                            Value::Fixed(1),
                        )],
                    ),
                ],
            }))],
            ..Default::default()
        })],
        ..Card::default()
    };
    let row = layout::compile(&card, &Subtypes::default()).expect("compiles");
    assert!(row.targets[0].filter.reads_x());
}
