//! The M1+ seam's appended IR variants are reachable (D-M1PLUS, D-LABEL): each
//! compiles a hand-built body or face and is refused by the name of the lane
//! stub that owns it (`engine:m1p <lane> not built`); the lane that builds a
//! variant replaces its assertion with its own proof. One test per variant
//! (the counter kinds and the keyword group share one each).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine::compile;
use gx_ir::ability::{Ability, DamageClass, Limits, RedirectTo, Repl};
use gx_ir::arith::{Expr, History};
use gx_ir::card::Card;
use gx_ir::change::Change;
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Counter, Destination, Effect, Recipient};
use gx_ir::filter::{CardType, Colour, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation};
use gx_ir::flow::Cond;
use gx_ir::library::{Dest, Library, PlayUntil, Rest, Take};
use gx_ir::shield::PreventToObject;
use gx_ir::statics::{Scope, StaticAbility};
use gx_ir::value::Value;

/// The refusal compiling `effect` alone produces, `None` when it compiles.
fn refusal(effect: Effect) -> Option<String> {
    let body = Body {
        targets: Vec::new(),
        effects: vec![effect],
        ..Default::default()
    };
    compile(&body, &Subtypes::default()).err()
}

/// The refusal compiling an artifact with `ability` alone produces.
fn face(ability: Ability) -> Option<String> {
    let card = Card {
        types: vec![CardType::Artifact],
        abilities: vec![ability],
        ..Card::default()
    };
    layout::compile(&card, &Subtypes::default()).err()
}

/// `Some(s)`, for the comparisons below.
fn want(s: &str) -> Option<String> {
    Some(s.to_owned())
}

fn lib(l: Library) -> Effect {
    Effect::Library(Box::new(l))
}

fn this() -> ObjSet {
    ObjSet::One(ObjRef::Source)
}

/// A static ability over the source making `change`.
fn static_of(change: Change) -> Ability {
    Ability::Static(StaticAbility {
        scope: Scope::This,
        changes: vec![change],
        cond: None,
    })
}

/// A resolving effect making `change` on the source.
fn change_effect(change: Change) -> Effect {
    Effect::Continuous(Continuous {
        duration: Duration::EndOfTurn,
        changes: vec![change],
        on: Recipient::Objects(this()),
    })
}

/// An activated ability whose cost is `part`.
fn paid_with(part: CostPart) -> Ability {
    Ability::Activated {
        cost: Cost { parts: vec![part] },
        limits: Limits::default(),
        body: Body::default(),
    }
}

// --- lane impulse, look, reveal: the library appends.

/// `Library::ExilePlayable` compiles (M1P-1; CR 601.2, 305.1): its own proof is `tests/impulse.rs`.
#[test]
fn exile_playable_compiles() {
    let got = refusal(lib(Library::ExilePlayable {
        player: PlayerRef::You,
        n: Value::Fixed(1),
        choose_one: false,
        until: PlayUntil::ThisTurn,
    }));
    assert_eq!(got, None);
}

/// `Library::LookArrange` (CR 701.20, 401.4): built by the look lane
/// (`tests/look_arrange.rs` holds its proof), so it compiles.
#[test]
fn look_arrange_compiles() {
    let got = refusal(lib(Library::LookArrange {
        player: PlayerRef::You,
        n: Value::Fixed(3),
        pick: Filter::Any,
        take: Take::UpTo(1),
        reveal: true,
        to: Dest::Zone(Destination::Hand),
        tapped: false,
        rest: Rest::Bottom,
    }));
    assert_eq!(got, None);
}

/// `Library::RevealUntilRest` (CR 701.20a, 701.57a): built by the reveal lane
/// (`tests/reveal_until_rest.rs` holds its proof), so it compiles.
#[test]
fn reveal_until_rest_compiles() {
    let got = refusal(lib(Library::RevealUntilRest {
        player: PlayerRef::You,
        filter: Filter::Any,
        to: Dest::Zone(Destination::Hand),
        rest: Rest::Graveyard,
        cast_free: Some(Value::Fixed(3)),
        into: 0,
    }));
    assert_eq!(got, None);
}

/// `Library::PutFoundOnTop` (CR 701.23): built by the look lane; alone, with
/// no search before it, it refuses by the lane's own name.
#[test]
fn put_found_on_top_needs_a_search() {
    let got = refusal(lib(Library::PutFoundOnTop(0)));
    assert_eq!(got, want("compile:put found without search"));
}

// --- lane permit, mana, small: the changes.

/// `Change::PlayFromTop` as a static (CR 601.3, 305.1, 401.5).
#[test]
fn play_from_top_refuses() {
    let change = Change::PlayFromTop {
        filter: Box::new(Filter::Any),
        look: true,
        any_mana_type: false,
        any_colour: false,
    };
    // M1P-4: a permission names its seat, so over the source it is a player
    // rule under an object scope.
    assert_eq!(
        face(static_of(change.clone())),
        want("engine:player rule scope")
    );
    // As a resolving effect, through a spell face (CR 601.3).
    let spell = Ability::Spell(Body {
        targets: Vec::new(),
        effects: vec![change_effect(change)],
        ..Default::default()
    });
    assert_eq!(face(spell), want("engine:m1p permit not built"));
}

/// `Change::CastFromHandFree` (CR 601.3, 118.9).
#[test]
fn cast_from_hand_free_refuses() {
    let got = face(static_of(Change::CastFromHandFree(Box::new(Filter::Any))));
    assert_eq!(got, want("engine:player rule scope"));
}

/// `Change::PlayFromGraveyardPerType` (CR 601.3, 305.1, 401.5).
#[test]
fn play_from_graveyard_per_type_refuses() {
    let got = face(static_of(Change::PlayFromGraveyardPerType));
    assert_eq!(got, want("engine:player rule scope"));
}

/// `Change::RetainMana` (CR 500.5): a seat's rule, built in
/// `retain_mana.rs`; under an object scope it has no home, and as a resolving
/// effect's change it stays the mana lane's.
#[test]
fn retain_mana_refuses() {
    let got = face(static_of(Change::RetainMana(Colour::G)));
    assert_eq!(got, want("engine:player rule scope"));
}

/// `Change::NoLifeGain` (CR 119.7).
#[test]
fn no_life_gain_refuses() {
    let got = face(static_of(Change::NoLifeGain));
    assert_eq!(got, want("engine:m1p small not built"));
}

// --- lane raid, history: the number and the condition.

/// `Expr::TurnHistory` (CR 500.4): the history lane reads the tallies
/// (`turn_history.rs`); "attacked" is no tally and stays the raid lane's, and
/// one opponent's died tally is not built (a death counts for its owner).
#[test]
fn turn_history_refuses() {
    let n = Value::Expr(Box::new(Expr::TurnHistory(
        PlayerSet::One(PlayerRef::You),
        History::Attacked,
    )));
    let got = refusal(Effect::GainLife(PlayerSet::One(PlayerRef::You), n));
    assert_eq!(got, want("engine:m1p raid not built"));
}

/// `Cond::ActivePlayerIs` (CR 102.1): built by the history lane (`EQ` of the
/// active seat).
#[test]
fn active_player_is_compiles() {
    let got = refusal(Effect::If {
        cond: Cond::ActivePlayerIs(PlayerRef::You),
        then: vec![Effect::GainLife(
            PlayerSet::One(PlayerRef::You),
            Value::Fixed(1),
        )],
        otherwise: Vec::new(),
    });
    assert_eq!(got, None);
}

// --- lanes combat, fight, loyalty, created, delayed: the effects.

/// `Effect::AddCombat` (CR 500.8, 506.1): built by the combat lane
/// (`ADD_COMBAT`).
#[test]
fn add_combat_after_this_compiles() {
    for then_main in [false, true] {
        assert_eq!(refusal(Effect::AddCombat { then_main }), None);
    }
}

/// A pair of phases added by an ability with no use limit is refused by its form; with a limit, or
/// for a lone combat phase, it is built.
#[test]
fn a_repeatable_activation_adds_no_pair_of_phases() {
    let row = |once_each_turn, then_main| {
        face(Ability::Activated {
            cost: gx_ir::cost::Cost { parts: Vec::new() },
            limits: gx_ir::ability::Limits {
                once_each_turn,
                ..Default::default()
            },
            body: Body {
                effects: vec![Effect::AddCombat { then_main }],
                ..Default::default()
            },
        })
    };
    let form = "engine:a combat and a main phase added by a repeatable activation";
    assert_eq!(row(false, true), want(form));
    assert_eq!((row(true, true), row(false, false)), (None, None));
}

/// `Effect::Fight` (CR 701.14a): built by the fight lane (`FIGHT_EACH`).
#[test]
fn fight_compiles() {
    let got = refusal(Effect::Fight {
        a: ObjRef::Source,
        b: ObjRef::Target(0),
    });
    assert_eq!(got, None);
}

/// `Effect::CreateEmblem` (CR 114.1): built, proven in `emblem.rs`.
#[test]
fn create_emblem_compiles() {
    let got = refusal(Effect::CreateEmblem(Box::new(static_of(Change::Pump {
        power: gx_ir::change::Amount::Fixed(1),
        toughness: gx_ir::change::Amount::Fixed(1),
    }))));
    assert_eq!(got, None);
}

/// `Effect::PutAttacking` (CR 508.4): built by the combat lane (M1P-10b),
/// proven in `put_from_hand.rs`.
#[test]
fn put_attacking_compiles() {
    let got = refusal(Effect::PutAttacking { from: Filter::Any });
    assert_eq!(got, None);
}

/// `Effect::DieExileThisTurn` (CR 614.1a): built by the created lane (M1P-7).
#[test]
fn die_exile_this_turn_compiles() {
    assert_eq!(refusal(Effect::DieExileThisTurn(this())), None);
}

/// `Effect::ReturnAtNextEndStep` (CR 603.7, 610.3).
#[test]
fn return_at_next_end_step_refuses() {
    // M1P-17a: built; a return of the source (no exile before it) refuses by
    // its own name (`tests/delayed_return.rs` holds the proof).
    let got = refusal(Effect::ReturnAtNextEndStep {
        set: this(),
        under_owner: true,
    });
    assert_eq!(got, want("compile:return at next end step"));
}

/// `Effect::PreventToObject` and its `shield::PreventToObject` (CR 615.1a):
/// built by the created lane (M1P-7).
#[test]
fn prevent_to_object_compiles() {
    let got = refusal(Effect::PreventToObject(Box::new(PreventToObject {
        set: this(),
        combat_only: true,
    })));
    assert_eq!(got, None);
}

// --- lane counters: the named counter kinds.

/// Loyalty counters compile since the loyalty lane (CR 306.5b, 122.1); the
/// nine named kinds since the named-counters change (`tests/named_counters.rs`).
#[test]
fn loyalty_counters_compile() {
    let got = refusal(Effect::AddCounters {
        on: this(),
        counter: Counter::Loyalty,
        count: Value::Fixed(1),
    });
    assert_eq!(got, None);
}

// --- lanes loyalty, addcost: the cost parts.

/// `CostPart::Loyalty` (CR 606.4): the loyalty legs (`tests/loyalty_costs.rs`).
#[test]
fn loyalty_cost_compiles() {
    assert_eq!(face(paid_with(CostPart::Loyalty(-2))), None);
}

/// `CostPart::LoyaltyX` (CR 606.4, 107.3a): the announced-X loyalty leg.
#[test]
fn loyalty_x_cost_compiles() {
    assert_eq!(face(paid_with(CostPart::LoyaltyX)), None);
}

/// `CostPart::OneOf` (CR 118.8).
#[test]
fn one_of_cost_refuses() {
    let got = face(paid_with(CostPart::OneOf(vec![Cost {
        parts: vec![CostPart::Tap],
    }])));
    assert_eq!(got, want("engine:m1p addcost not built"));
}

/// `CostPart::Behold` (CR 701.4a, 702.57b): the behold leg an activation pays
/// (`gx-core` `activate::costs`), which forecast's reveal uses.
#[test]
fn behold_cost_compiles() {
    assert_eq!(face(paid_with(CostPart::Behold(Filter::Any))), None);
}

// --- lanes kw, combat: the keywords.

// --- M1P-0d: the lanes dmgrepl and zonerepl, static replacements.

/// A static replacement `r` on an artifact.
fn repl(r: Repl) -> Option<String> {
    face(Ability::Replacement(r))
}

/// The rows a static replacement `r` on an artifact compiles to.
fn rows(r: Repl) -> Vec<gx_compile::replace::ReplDef> {
    let card = Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Replacement(r)],
        ..Card::default()
    };
    layout::compile(&card, &Subtypes::default())
        .expect("compiles")
        .repl
}

/// `Repl::DamageMultiply` (CR 614.1a, 616.1) compiles (M1P-8a): one
/// `DAMAGE_DEALT` row, routine `MULTIPLY` by the factor.
#[test]
fn damage_multiply_compiles() {
    let cases = [
        (
            Filter::Controller(Relation::You),
            Filter::Controller(Relation::Opponent),
            PlayerSet::Opponents(PlayerRef::You),
            2,
            (3, 2),
        ),
        (
            Filter::Controller(Relation::You),
            Filter::Any,
            PlayerSet::All,
            2,
            (0, 2),
        ),
        (
            Filter::Controller(Relation::You),
            Filter::Any,
            PlayerSet::All,
            3,
            (0, 2),
        ),
        (Filter::Any, Filter::Any, PlayerSet::All, 2, (0, 0)),
    ];
    for (sources, objects, players, factor, (affected, source)) in cases {
        let got = rows(Repl::DamageMultiply {
            sources,
            objects,
            players,
            factor,
        });
        let [d] = got.as_slice() else {
            panic!("one row")
        };
        assert_eq!(
            (d.kind, d.routine >> 12, d.routine & 0xFFF),
            (25, 3, u16::from(factor))
        );
        assert_eq!((d.affected, d.source), (affected, source));
    }
    // A subtype source filter has no fixed code: it is a program row (issue 2726).
    let got = rows(Repl::DamageMultiply {
        sources: Filter::AllOf(vec![
            Filter::Subtype("Giant".into()),
            Filter::Controller(Relation::You),
        ]),
        objects: Filter::Any,
        players: PlayerSet::All,
        factor: 2,
    });
    let [d] = got.as_slice() else {
        panic!("one row")
    };
    assert_eq!((d.affected, d.source), (0, 0x8000));
}

/// `Repl::PreventDamage` (CR 615.1a, 120.2) compiles (M1P-8a): other creatures
/// you control, noncombat only; every other shape refuses by name.
#[test]
fn prevent_damage_compiles() {
    let others = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::You),
        Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
    ]);
    let got = rows(Repl::PreventDamage {
        sources: Filter::Any,
        objects: others.clone(),
        players: None,
        kind: DamageClass::Noncombat,
    });
    let [d] = got.as_slice() else {
        panic!("one row")
    };
    assert_eq!((d.qualifier, d.affected, d.flags), (7, 7, 2));
    // No fixed code names combat damage to them: a program row (issue 2726).
    let got = rows(Repl::PreventDamage {
        sources: Filter::Any,
        objects: others,
        players: None,
        kind: DamageClass::Combat,
    });
    assert_eq!((got[0].qualifier, got[0].affected), (5, 0x8000));
}

/// "Prevent all damage that would be dealt to this" is one `SELF` row of
/// every damage, its source any or, "by creatures", `CREATURE` (8; CR 615.1,
/// 609.7c); any other source clause refuses by name.
#[test]
fn prevent_all_to_self_compiles() {
    let me = Filter::SameObject(ObjRef::Source);
    let all = |sources| {
        rows(Repl::PreventDamage {
            sources,
            objects: me.clone(),
            players: None,
            kind: DamageClass::Any,
        })
        .iter()
        .map(|d| (d.qualifier, d.affected, d.source, d.flags))
        .collect::<Vec<_>>()
    };
    assert_eq!(all(Filter::Any), [(0, 1, 0, 2)]);
    assert_eq!(all(Filter::Type(CardType::Creature)), [(0, 1, 8, 2)]);
    assert_eq!(all(Filter::Type(CardType::Artifact)), [(0, 1, 19, 2)]);
    // Any other source clause is a program row (issue 2726).
    assert_eq!(all(Filter::Type(CardType::Enchantment)), [(0, 1, 0x8000, 2)]);
}

/// "To and by this" is two combat rows (CR 615.1a, 510.2).
#[test]
fn prevent_to_and_by_compiles() {
    let me = Filter::SameObject(ObjRef::Source);
    let got = rows(Repl::PreventDamage {
        sources: me.clone(),
        objects: me,
        players: Some(PlayerSet::All),
        kind: DamageClass::Combat,
    });
    let pairs: Vec<_> = got
        .iter()
        .map(|d| (d.qualifier, d.affected, d.source))
        .collect();
    assert_eq!(pairs, [(5, 1, 0), (5, 0, 1)]);
}

/// `Repl::EntersTapped` (CR 614.1c, 614.12): "a creature an opponent
/// controls" compiles (M1P-8b), as does a filter over a compiled row (issue
/// 2726); one that reads what an entering object lacks refuses by name.
#[test]
fn enters_tapped_compiles() {
    let opponents = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::Opponent),
    ]);
    assert_eq!(repl(Repl::EntersTapped(opponents)), None);
    assert_eq!(repl(Repl::EntersTapped(Filter::Type(CardType::Creature))), None);
    let got = repl(Repl::EntersTapped(Filter::Token));
    assert_eq!(got, want("engine:zonerepl entering filter reads"));
}

/// `Repl::ToGraveyardInstead` (CR 614.1a): an instant or sorcery card that is
/// not a token, to exile, compiles (M1P-8b); any other set or destination
/// refuses by name.
#[test]
fn to_graveyard_instead_compiles() {
    let spells = Filter::AllOf(vec![
        Filter::AnyOf(vec![
            Filter::Type(CardType::Instant),
            Filter::Type(CardType::Sorcery),
        ]),
        Filter::Any,
        Filter::Not(Box::new(Filter::Token)),
    ]);
    let instead = |objects: Filter, to| Repl::ToGraveyardInstead { objects, to };
    assert_eq!(repl(instead(spells.clone(), Destination::Exile)), None);
    assert_eq!(
        repl(instead(spells, Destination::Hand)),
        want("engine:zonerepl graveyard destination")
    );
    // General card/token filters compile via ProgFilters (CR 614.1a).
    let got = repl(instead(
        Filter::Not(Box::new(Filter::Token)),
        Destination::Exile,
    ));
    assert_eq!(got, None);
}

/// `Repl::SelfToLibraryShuffled`, revealed or not (CR 614.1a, 113.6, 401.3)
/// compiles (M1P-8b).
#[test]
fn self_to_library_shuffled_compiles() {
    for reveal in [true, false] {
        assert_eq!(
            repl(Repl::SelfToLibraryShuffled { reveal }),
            None,
            "{reveal}"
        );
    }
}

/// `Repl::SelfDiscardedInstead` (CR 614.1a, 701.9a, 113.6) is one discard-only
/// row of the source in any zone, redirecting to the battlefield, with an
/// opponent as the source; another causer or destination refuses by name.
#[test]
fn discard_instead_is_a_discard_only_self_anywhere_row_with_an_opponent_source() {
    let repl_of = |by, to| Repl::SelfDiscardedInstead { by, to };
    let got = rows(repl_of(Relation::Opponent, Destination::BattlefieldYours));
    let got: Vec<_> = got
        .iter()
        .map(|d| (d.zq, d.qualifier, d.affected, d.source, d.routine))
        .collect();
    assert_eq!(got, [(
        1 << 7,
        8,
        gx_compile::replace::filter::SELF_ANYWHERE,
        gx_compile::replace::filter::OPPONENT,
        gx_compile::replace::routine::code(gx_compile::replace::routine::REDIRECT, 2)
    )]);
    for bad in [
        repl_of(Relation::You, Destination::BattlefieldYours),
        repl_of(Relation::Opponent, Destination::Exile),
    ] {
        assert_eq!(repl(bad), want("engine:discard instead shape"));
    }
}

/// "If a source would deal damage to you, prevent `n` of that damage" is one
/// `YOU` prevention row whose `PREVENT` routine carries `n` (CR 615.10); an
/// amount of 0, another recipient, source or kind refuses by name.
#[test]
fn prevent_an_amount_to_you_compiles() {
    let you = Some(PlayerSet::One(PlayerRef::You));
    let some = |sources, objects, players, kind, amount| Repl::PreventDamageAmount {
        sources,
        objects,
        players,
        kind,
        amount,
    };
    let got = rows(some(Filter::Any, None, you, DamageClass::Any, 2));
    let got: Vec<_> = got
        .iter()
        .map(|d| (d.qualifier, d.affected, d.source, d.flags, d.routine))
        .collect();
    assert_eq!(got, [(0, 2, 0, 2, 2 << 12 | 2)]);
    // Rules chunk r13: a colour (`COLOUR_W` 14 + WUBRG index), an opponent's
    // source (`OPPONENT` 3), a creature (`CREATURE` 8) or an artifact
    // (`ARTIFACT` 19) as the source; the equipped creature (`HOST` 20) as the
    // recipient (CR 609.7, 615.10).
    let host = Some(Filter::SameObject(ObjRef::AttachedToSource));
    let cases = [
        (
            some(Filter::Colour(Colour::R), None, you, DamageClass::Any, 2),
            (2, 17),
        ),
        (
            some(Filter::Colour(Colour::W), None, you, DamageClass::Any, 2),
            (2, 14),
        ),
        (
            some(
                Filter::Controller(Relation::Opponent),
                None,
                you,
                DamageClass::Any,
                1,
            ),
            (2, 3),
        ),
        (
            some(
                Filter::Type(CardType::Creature),
                None,
                you,
                DamageClass::Any,
                1,
            ),
            (2, 8),
        ),
        (
            some(
                Filter::Type(CardType::Artifact),
                None,
                you,
                DamageClass::Any,
                1,
            ),
            (2, 19),
        ),
        (some(Filter::Any, host, None, DamageClass::Any, 2), (20, 0)),
    ];
    for (r, (affected, source)) in cases {
        let got = rows(r.clone());
        let got: Vec<_> = got.iter().map(|d| (d.affected, d.source)).collect();
        assert_eq!(got, [(affected, source)], "{r:?}");
    }
    assert_eq!(
        repl(some(Filter::Any, None, you, DamageClass::Any, 0)),
        want("engine:damage prevention amount 0")
    );
    // Any other kind is a program row (issue 2726).
    let r = some(Filter::Any, None, you, DamageClass::Combat, 1);
    assert_eq!(rows(r)[0].qualifier, 5);
}

/// "Damage that would be dealt to you is dealt to this permanent instead" is
/// one `YOU` row of the other class whose routine is form 15 with sub-code 1;
/// the same of this permanent's damage onto its controller is a `SELF` row with
/// sub-code 2 (CR 614.9). Any other recipient or source refuses by name.
#[test]
fn a_damage_redirect_compiles() {
    let none = Filter::Not(Box::new(Filter::Any));
    let you = Some(PlayerSet::One(PlayerRef::You));
    let redirect = |sources, objects, players, to| Repl::RedirectDamage {
        sources,
        objects,
        players,
        kind: DamageClass::Any,
        to,
    };
    let got = rows(redirect(Filter::Any, none.clone(), you, RedirectTo::Source));
    let got: Vec<_> = got
        .iter()
        .map(|d| (d.class, d.flags, d.affected, d.source, d.routine))
        .collect();
    assert_eq!(got, [(4, 0, 2, 0, 15 << 12 | 1)]);
    let me = Filter::SameObject(ObjRef::Source);
    let got = rows(redirect(Filter::Any, me, None, RedirectTo::Controller));
    assert_eq!(got.len(), 1);
    assert_eq!((got[0].affected, got[0].routine), (1, 15 << 12 | 2));
    let red = rows(redirect(
        Filter::Colour(Colour::R),
        none.clone(),
        you,
        RedirectTo::Source,
    ));
    assert_eq!(red.len(), 1);
    assert_eq!(red[0].routine, 15 << 12 | 1);
    let bad = redirect(Filter::Any, none, you, RedirectTo::Target(0));
    assert_eq!(
        face(Ability::Replacement(bad)),
        want("engine:static redirect to target")
    );
}
