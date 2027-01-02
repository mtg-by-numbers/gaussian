//! The sacrifice family (`gx_front::lower::sacrifice`): sacrificing battlefield
//! permanents lowers to `Effect::Sacrifice` (CR 701.21a, 101.4).
//!
//! All unit samples are hand-written JSON literals in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, DrawnInstead, Repl};
use gx_front::ir::card::Card;
use gx_front::ir::casting::Casting;
use gx_front::ir::change::Change;
use gx_front::ir::cost::CostPart;
use gx_front::ir::effect::{Destination, Effect};
use gx_front::ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_front::ir::library::{Library, Take};
use gx_front::json::{Value, parse};
use gx_front::lower::{self, ability};
use gx_front::ogram;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

const BF_CREATURES: &str = r#"{"kind":"Zone","args":{"kind":"Permanent","filter":{"kind":"CardType","args":"Creature"},"scope":{"Shared":"Battlefield"}}}"#;

fn sac_op(players: &str, objects: &str, choose: &str) -> Value {
    json(&format!(
        r#"{{"kind":"Sacrifice","args":{{"players":{players},"objects":{objects},"choose":{choose}}}}}"#
    ))
}

/// CR 701.21a, 101.4: `choose: null` and `AsManyAsCan(1)` lower to `Effect::Sacrifice`.
#[test]
fn sacrifice_null_and_as_many_as_can_one_lower() {
    let expected_set = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![Filter::Permanent, Filter::Type(CardType::Creature)]),
    };

    let all_op = sac_op(r#"{"kind":"All"}"#, BF_CREATURES, "null");
    assert_eq!(
        ability::effect(&all_op),
        Ok(Effect::Sacrifice {
            players: PlayerSet::All,
            set: expected_set.clone(),
            one: false,
        })
    );

    let one_op = sac_op(
        r#"{"kind":"All"}"#,
        BF_CREATURES,
        r#"{"AsManyAsCan":{"kind":"Constant","args":1}}"#,
    );
    assert_eq!(
        ability::effect(&one_op),
        Ok(Effect::Sacrifice {
            players: PlayerSet::All,
            set: expected_set.clone(),
            one: true,
        })
    );

    let target_op = sac_op(
        r#"{"kind":"One","args":{"kind":"Target","args":{"slot":0,"index":0}}}"#,
        BF_CREATURES,
        r#"{"AsManyAsCan":{"kind":"Constant","args":1}}"#,
    );
    assert_eq!(
        ability::effect(&target_op),
        Ok(Effect::Sacrifice {
            players: PlayerSet::One(PlayerRef::Target(0)),
            set: expected_set,
            one: true,
        })
    );
}

/// Unsupported sacrifice counts and non-battlefield sets refuse by shape name.
#[test]
fn sacrifice_count_past_one_and_non_battlefield_set_refuse() {
    let two = sac_op(
        r#"{"kind":"All"}"#,
        BF_CREATURES,
        r#"{"AsManyAsCan":{"kind":"Constant","args":2}}"#,
    );
    assert_eq!(
        ability::effect(&two),
        Ok(Effect::SacrificeN {
            players: PlayerSet::All,
            set: ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: Filter::AllOf(vec![Filter::Permanent, Filter::Type(CardType::Creature)]),
            },
            count: 2,
        })
    );

    for n in [0, 128] {
        let out = sac_op(
            r#"{"kind":"All"}"#,
            BF_CREATURES,
            &format!(r#"{{"AsManyAsCan":{{"kind":"Constant","args":{n}}}}}"#),
        );
        assert_eq!(
            ability::effect(&out).err().as_deref(),
            Some("shape:sacrifice count")
        );
    }

    let x_count = sac_op(
        r#"{"kind":"All"}"#,
        BF_CREATURES,
        r#"{"AsManyAsCan":{"kind":"AnnouncedX"}}"#,
    );
    assert!(
        matches!(ability::effect(&x_count), Ok(Effect::ForEachPlayer(_))),
        "dynamic sacrifice count lowers to ForEachPlayer: {:?}",
        ability::effect(&x_count)
    );

    let x_one = sac_op(
        r#"{"kind":"One","args":{"kind":"AbilityController"}}"#,
        BF_CREATURES,
        r#"{"AsManyAsCan":{"kind":"AnnouncedX"}}"#,
    );
    assert!(
        matches!(ability::effect(&x_one), Ok(Effect::If { .. })),
        "single-player dynamic sacrifice count lowers: {:?}",
        ability::effect(&x_one)
    );

    let zero = sac_op(
        r#"{"kind":"One","args":{"kind":"AbilityController"}}"#,
        BF_CREATURES,
        r#"{"AsManyAsCan":{"kind":"Constant","args":0}}"#,
    );
    assert_eq!(
        ability::effect(&zero).err().as_deref(),
        Some("shape:sacrifice count")
    );

    // "Any number" is the controller's own choice (M1T-15, CR 701.21a): for
    // every player it refuses by its players, not by its count.
    let any_number = sac_op(r#"{"kind":"All"}"#, BF_CREATURES, r#""AnyNumber""#);
    assert_eq!(
        ability::effect(&any_number).err().as_deref(),
        Some("shape:sacrifice any players")
    );

    // CR 701.21a: "sacrifice this" is the ability's controller's alone, with
    // no count; any other player or count keeps the set refusal.
    let this = r#"{"kind":"One","args":{"kind":"Source"}}"#;
    let you = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
    assert_eq!(
        ability::effect(&sac_op(you, this, "null")),
        Ok(Effect::Sacrifice {
            players: PlayerSet::One(PlayerRef::You),
            set: ObjSet::One(ObjRef::Source),
            one: false,
        })
    );
    for (players, choose) in [
        (r#"{"kind":"All"}"#, "null"),
        (you, r#"{"AsManyAsCan":{"kind":"Constant","args":1}}"#),
    ] {
        assert_eq!(
            ability::effect(&sac_op(players, this, choose))
                .err()
                .as_deref(),
            Some("shape:sacrifice set")
        );
    }
    let target = sac_op(
        you,
        r#"{"kind":"One","args":{"kind":"Target","args":{"index":0,"slot":0}}}"#,
        "null",
    );
    assert_eq!(
        ability::effect(&target),
        Ok(Effect::Sacrifice {
            players: PlayerSet::One(PlayerRef::You),
            set: ObjSet::One(ObjRef::Target(0)),
            one: false,
        })
    );
    let target_all = sac_op(
        r#"{"kind":"All"}"#,
        r#"{"kind":"One","args":{"kind":"Target","args":{"index":0,"slot":0}}}"#,
        "null",
    );
    assert_eq!(
        ability::effect(&target_all).err().as_deref(),
        Some("shape:sacrifice set")
    );

    let graveyard_set = sac_op(
        r#"{"kind":"All"}"#,
        r#"{"kind":"Zone","args":{"kind":"Card","filter":{"kind":"Any"},"scope":{"Players":{"players":{"kind":"One","args":{"kind":"AbilityController"}},"zone":"Graveyard"}}}}"#,
        "null",
    );
    assert_eq!(
        ability::effect(&graveyard_set).err().as_deref(),
        Some("shape:sacrifice set")
    );
}

fn effects_have_sacrifice_one(effects: &[Effect]) -> bool {
    effects.iter().any(|e| match e {
        // `ChooseObjects` + `Move` lowers to `ChooseMove` or `ChooseCards`,
        // whose count is the same "a"; a put from a hand takes exactly one
        // card (`upto: 1`).
        Effect::Sacrifice { one: true, .. }
        | Effect::SacrificeN { .. }
        | Effect::ChooseMove { .. }
        | Effect::ChooseCards(_)
        | Effect::ChooseCardsTogether(_)
        | Effect::RemoveFromCombat(_)
        | Effect::ExchangeControl(..)
        | Effect::ChooseAct(_)
        | Effect::ChooseRest(_)
        | Effect::ChooseKinds(_)
        | Effect::ChooseEach(_)
        | Effect::Pick(_)
        | Effect::PutFromHand { upto: 1, .. }
        | Effect::LookAtRandomInHand { .. }
        | Effect::PutAttacking { .. } => true,
        // "Choose a card named X, exile it and this, meld them": the one pick (`lanes::meld_chain`).
        Effect::Meld { .. } => true,
        // "Create a token, then attach this to it": the one token created.
        Effect::CreateTokenAndAttach(_) => true,
        // "Attach this to a permanent of your choice": the one pick (`lower::attach`).
        Effect::AttachToChosen { .. } | Effect::ChoosePermanent(..) => true,
        // "Choose a Dwarf. Attach any number of Equipment to it": the one host
        // (`lower::attach`).
        Effect::KeywordAct(k) => matches!(
            **k,
            gx_front::ir::effect::KeywordAct::AttachChosen { .. }
        ),
        // `Reveal`/`LookAt` + `ChooseObjects` + `DiscardObjects` (`lanes::hand_discard`):
        // picks up to `count` (as many as possible, CR 609.3).
        // `lanes::picked_discard`, `lanes::shown_discard`: a pick of a number of cards, the cards
        // kept, or a pick among the cards shown, each as many as there are.
        Effect::Discard(d) => matches!(
            **d,
            gx_front::ir::discard::Discard::ChosenFromHand { .. }
                | gx_front::ir::discard::Discard::Picked { .. }
                | gx_front::ir::discard::Discard::AllBut { .. }
                | gx_front::ir::discard::Discard::ChosenFromShown { .. }
        ),
        // "Search your library for a card": an exact search (CR 701.23d).
        // "Put one onto the battlefield and the other into your hand": the
        // split's `take` is that count of the found cards, all of them when
        // fewer were found (CR 608.2d, 609.3; `library::look`).
        // "Put one of them into your hand": a look's mandatory take
        // (`library::look_read`, CR 608.2d).
        Effect::Library(l) => matches!(
            **l,
            Library::Search { exact: true, .. }
                | Library::SplitFound { .. }
                | Library::ExilePlayable {
                    choose_one: true,
                    ..
                }
                | Library::LookOther {
                    take: Take::Exactly(_),
                    ..
                }
                | Library::LookArrange {
                    take: Take::Exactly(_),
                    ..
                }
                | Library::RevealArrange {
                    take: Take::Exactly(_),
                    ..
                }
        ),
        Effect::If {
            then, otherwise, ..
        } => effects_have_sacrifice_one(then) || effects_have_sacrifice_one(otherwise),
        Effect::May(v) | Effect::MayOnceEachTurn(v) | Effect::MayBy(_, v) => {
            effects_have_sacrifice_one(v)
        }
        // The lists a player chooses among (CR 608.2d, 701.55a): the sacrifice of one, or the pick of
        // a card to put down, that the count belongs to stands inside one of them.
        Effect::ChooseAmong(lists) | Effect::ChooseAmongBy(_, lists) => {
            lists.iter().any(|v| effects_have_sacrifice_one(v))
        }
        Effect::ChooseOne(arms) | Effect::MayCast(arms) => {
            arms.iter().any(|v| effects_have_sacrifice_one(v))
        }
        Effect::ForEachPlayer(x) => effects_have_sacrifice_one(&x.body),
        // A player's offer and what happens without it.
        Effect::MayByElse(_, arms) => arms.iter().any(|v| effects_have_sacrifice_one(v)),
        // An instruction whose moved objects are kept for a later read (CR 608.2c).
        Effect::Kept(_, x) => effects_have_sacrifice_one(std::slice::from_ref(x)),
        Effect::Modal(m) => m.modes.iter().any(|(_, v)| effects_have_sacrifice_one(v)),
        Effect::ModalPick(p) => p
            .modal
            .modes
            .iter()
            .any(|(_, v)| effects_have_sacrifice_one(v)),
        Effect::ModalWeighted(p) => p
            .pick
            .modal
            .modes
            .iter()
            .any(|(_, v)| effects_have_sacrifice_one(v)),
        Effect::CreateTokens(k) => k.face.abilities.iter().any(ability_has_sacrifice_one),
        Effect::CreateEmblem(a) => ability_has_sacrifice_one(a),
        Effect::DelayedTrigger(d) => effects_have_sacrifice_one(&d.body.effects),
        Effect::Reflexive { body, .. } => effects_have_sacrifice_one(&body.effects),
        Effect::MakePrinted(x) => repl_has_sacrifice_one(&x.repl),
        _ => false,
    })
}

fn ability_has_sacrifice_one(ab: &Ability) -> bool {
    match ab {
        Ability::Spell(b) | Ability::Triggered { body: b, .. } => {
            effects_have_sacrifice_one(&b.effects)
        }
        Ability::Activated { cost, body: b, .. } => {
            cost.parts.iter().any(|p| {
                matches!(
                    p,
                    CostPart::Move {
                        to: Destination::LibraryTop,
                        ..
                    }
                )
            }) || effects_have_sacrifice_one(&b.effects)
        }
        Ability::Scoped(s) => ability_has_sacrifice_one(&s.ability),
        // A word-anchored ability (CR 607.2m) is the ability it anchors.
        Ability::Anchored { ability, .. } => ability_has_sacrifice_one(ability),
        Ability::Replacement(r) => repl_has_sacrifice_one(r),
        _ => false,
    }
}

/// The instructions followed in place of a draw (CR 614.11): a look's mandatory take, or an exact search,
/// stands inside them. A replacement that holds only while a condition does is the one it wraps.
fn repl_has_sacrifice_one(r: &Repl) -> bool {
    match r {
        Repl::DrawInstead {
            instead: DrawnInstead::Run(b),
            ..
        } => effects_have_sacrifice_one(&b.effects),
        Repl::OnYourTurn(repl) | Repl::When { repl, .. } => repl_has_sacrifice_one(repl),
        // The instructions followed right after damage (CR 615.5).
        Repl::DamageBody(d) => d.steps.iter().any(|s| {
            matches!(&s.act, gx_ir::shield::BodyAct::Run(b) if effects_have_sacrifice_one(&b.effects))
        }),
        _ => false,
    }
}

/// A static grants an ability (CR 613.1f) whose body is lowered too, so a
/// sacrifice inside a granted ability counts as the card's own.
fn static_has_sacrifice_one(ab: &Ability) -> bool {
    match ab {
        Ability::Static(s) => s.changes.iter().any(|c| match c {
            Change::GrantAbility(g) => ability_has_sacrifice_one(g),
            _ => false,
        }),
        _ => false,
    }
}

/// A cost to choose one permanent or to show one card: the pick is owed, so with none the spell is not cast (CR 118.3).
fn picks_one_as_cost(ab: &Ability) -> bool {
    let Ability::Casting(c) = ab else {
        return false;
    };
    let Casting::AdditionalCost(c) = &**c else {
        return false;
    };
    (c.parts.iter()).any(|p| matches!(p, CostPart::Behold(_, 1) | CostPart::OwnOrWarped(_)))
}

fn card_has_sacrifice_one(card: &Card) -> bool {
    card.abilities.iter().any(|a| {
        ability_has_sacrifice_one(a) || static_has_sacrifice_one(a) || picks_one_as_cost(a)
    })
}

/// Guard for `Count::AsManyAsCan`: every lowered pool card whose kinds contain
/// `Count::AsManyAsCan` must hold an `Effect::Sacrifice { one: true, .. }` (or
/// `Effect::ChooseMove`, `Effect::ChooseCards`, `Effect::ChooseAct`, `Effect::ChooseRest`, `Effect::ChooseKinds`, `Effect::ChooseEach`, `Effect::CreateTokenAndAttach`,
/// `Effect::AttachToChosen`, `Effect::ChoosePermanent`,
/// `Effect::PutFromHand { upto: 1, .. }`, `Effect::LookAtRandomInHand`, `Effect::PutAttacking`, an exact
/// `Library::Search`, or a
/// `Library::SplitFound`, an impulse exile's `choose_one`, a look's mandatory take, or an additional cost that picks one) in its IR,
/// so the kind is never silently accepted under another parent.
#[test]
fn as_many_as_can_only_lowers_under_sacrifice_one() {
    let Some(dir) = ogram::default_dir() else {
        println!("sacrifice_effect: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let mut checked = 0usize;
    let mut bad = Vec::new();
    for l in cards.iter() {
        if l.kinds.iter().any(|k| k == "Count::AsManyAsCan") {
            checked += 1;
            // A two-faced card's kinds are both faces' (CR 712.1).
            if !std::iter::once(&l.card)
                .chain(&l.faces)
                .any(card_has_sacrifice_one)
            {
                bad.push(l.oracle_id.as_str());
            }
        }
    }
    assert!(
        checked > 0,
        "expected at least one lowered card with Count::AsManyAsCan"
    );
    assert!(
        bad.is_empty(),
        "{} lowered card(s) carry Count::AsManyAsCan without Effect::Sacrifice {{ one: true, .. }}: {:?}",
        bad.len(),
        &bad[..bad.len().min(10)]
    );
}
