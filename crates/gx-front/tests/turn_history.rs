//! The "an opponent was dealt N or more damage this turn" condition (M1P-5c;
//! CR 120.3a damage dealt to a player, CR 500.4 "this turn" ends with the
//! turn, CR 102.2 "an opponent"): an `ExistsPlayer` over the controller's
//! opponents whose condition compares the bound player's total damage taken
//! this turn lowers to `Cond::OpponentHistory`, through `lower::judge` (the
//! census path). The card is the release's own JSON for Oracle id 690c7f8e;
//! every other measure, window, event shape or comparison refuses by shape.
//! The other this-turn reads of the M1P-5c lane lower on real faces: morbid
//! (CR 700.4), an opponent losing life (CR 119.3) and whose turn it is (CR
//! 102.1).

gx_alloc::install!();

use std::sync::OnceLock;

use gx_front::census::Schema;
use gx_front::json::{self, Value};
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};
use gx_ir::ability::Ability;
use gx_ir::arith::{Expr, History, WatchEdge};
use gx_ir::effect::Effect;
use gx_ir::filter::{CardType, Filter, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value as Num};

/// The release's card body for Oracle id 690c7f8e, as the release prints it.
const CARD: &str = r#"{"abilities":[{"args":{"ability":{"args":{"amount":{"args":4,"kind":"Constant"},"cost":null,"filter":null,"mechanic":"Hideaway"},"kind":"Mechanic"},"label":null,"reminder":true},"kind":"WithPresentation"},{"args":{"active":"SourceEntering","body":{"instructions":[{"args":{"operation":{"args":{"change":{"SetTapped":true}},"kind":"ModifyEvent"},"result":4294967295},"kind":"Effect"}]},"event":{"Enter":{"objects":{"args":{"kind":"Source"},"kind":"SameObject"}}}},"kind":"Replacement"},{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"operation":{"args":{"mana":{"Amount":{"amount":{"args":1,"kind":"Constant"},"color":"Red"}},"players":{"args":{"kind":"AbilityController"},"kind":"One"},"restriction":null},"kind":"AddMana"},"result":4294967295},"kind":"Effect"}]},"cost":{"parts":["TapSymbol"]},"limits":{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false},"origin":"Ordinary"},"kind":"Activated"},{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"condition":{"args":{"binding":0,"condition":{"args":{"left":{"args":{"event":{"Damage":{"grouping":"SourceRecipient","kind":"Any","recipients":{"Players":{"args":{"args":0,"kind":"Bound"},"kind":"One"}},"source_kind":"Any","sources":{"kind":"Any"},"subject":"Recipient"}},"measure":"TotalAmount","window":"ThisTurn"},"kind":"EventHistory"},"test":{"args":{"comparison":"GreaterOrEqual","value":{"args":7,"kind":"Constant"}},"kind":"Compare"}},"kind":"Compare"},"players":{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"}},"kind":"ExistsPlayer"},"otherwise":{"instructions":[]},"then":{"instructions":[{"args":{"body":{"instructions":[{"args":{"operation":{"args":{"action":"Either","actor":{"args":{"kind":"AbilityController"},"kind":"One"},"cards":{"args":{"args":{"index":0,"objects":{"args":{"filter":{"args":{"kind":"Source"},"kind":"ExiledWith"},"kind":"Card","scope":{"Shared":"Exile"}},"kind":"Zone"}},"kind":"Query"},"kind":"One"},"count":{"Exactly":{"args":1,"kind":"Constant"}},"group":null,"terms":{"cast_filter":null,"condition":null,"cost":"Free","during":null,"effects":[],"face_down":null,"flash":false,"into_exile":false,"limit":null,"may_look":false,"spend_as":null,"then":null}},"kind":"PlayCards"},"result":4294967295},"kind":"Effect"}]},"decider":{"kind":"AbilityController"}},"kind":"Optional"}]}},"kind":"If"}]},"cost":{"parts":[{"Mana":[{"Color":"Red"}]},"TapSymbol"]},"limits":{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false},"origin":"Ordinary"},"kind":"Activated"}],"characteristics":{"card_types":["Land"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":null,"power_toughness":null,"subtypes":[],"supertypes":[]},"schema_version":235}"#;

fn face_rec(card: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub History Land".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(card.as_bytes()).expect("sample JSON parses"),
    }
}

/// The pinned release and every face of it, read once per test process.
struct Pool {
    rel: ogram::Release,
    faces: Vec<FaceRec>,
}

/// The shared pool, or `None` with no release.
fn pool() -> Option<&'static Pool> {
    static POOL: OnceLock<Option<Pool>> = OnceLock::new();
    POOL.get_or_init(|| {
        let dir = ogram::default_dir()?;
        let rel = ogram::Release::open(&dir).expect("the pinned release checks");
        let mut faces = Vec::new();
        rel.faces(|f, _| faces.push(f.clone())).expect("faces");
        Some(Pool { rel, faces })
    })
    .as_ref()
}

/// The census verdict of the face, or `None` with no release.
fn judge(card: &str) -> Option<Result<lower::Lowered, Vec<String>>> {
    let Some(pool) = pool() else {
        println!("turn_history: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let schema = Schema::new(&pool.rel.schema).expect("schema");
    Some(lower::judge(&schema, &face_rec(card)))
}

/// The `If` condition of the land's last ability.
fn condition(l: &lower::Lowered) -> Cond {
    let a = l.card.abilities.last().expect("an ability");
    let Ability::Activated { body, .. } = a else {
        panic!("not activated: {a:?}");
    };
    match body.effects.as_slice() {
        [Effect::If { cond, .. }] => cond.clone(),
        _ => panic!("no if: {a:?}"),
    }
}

/// CR 120.3a, 500.4, 102.2: the release's existential over the opponents of
/// the damage total lowers to the opponent-history condition.
#[test]
fn the_release_condition_lowers() {
    let Some(r) = judge(CARD) else {
        return;
    };
    let l = r.expect("the face lowers through the census");
    assert_eq!(
        condition(&l),
        Cond::OpponentHistory(History::DamageTaken, Cmp::Ge, Num::Fixed(7))
    );
}

/// Every other window, measure, grouping, kind, source or recipient binding
/// keeps a refusal (never a guess).
#[test]
fn every_other_shape_refuses() {
    let cases = [
        (r#""window":"ThisTurn""#, r#""window":"ThisCombat""#),
        (r#""measure":"TotalAmount""#, r#""measure":"Occurrences""#),
        (
            r#""grouping":"SourceRecipient""#,
            r#""grouping":"Recipient""#,
        ),
        (r#""source_kind":"Any""#, r#""source_kind":"Permanent""#),
        (r#""args":0,"kind":"Bound""#, r#""args":1,"kind":"Bound""#),
    ];
    for (from, to) in cases {
        assert!(CARD.contains(from), "{from}");
        let Some(r) = judge(&CARD.replacen(from, to, 1)) else {
            return;
        };
        assert!(r.is_err(), "{to} must refuse");
    }
}

/// CR 510.2, 608.2h: of combat damage alone it is each opponent's own total that is compared, not
/// the opponents' sum.
#[test]
fn the_combat_damage_one_opponent_was_dealt_is_compared() {
    let card = CARD.replacen(r#""kind":"Any","recipients""#, r#""kind":"Combat","recipients""#, 1);
    let Some(r) = judge(&card) else { return };
    let Cond::SomePlayer(x) = condition(&r.expect("the face lowers")) else {
        panic!("one opponent is asked at a time");
    };
    let s = format!("{:?}", x.cond);
    assert!(s.contains("CombatDamage") && s.contains("Bound(0)") && s.contains("Ge, Fixed(7)"), "{s}");
}

/// The census verdict of the release's own face (or card for multi-face
/// layouts) for Oracle id prefix `id`.
fn real(id: &str) -> Option<Result<lower::Lowered, Vec<String>>> {
    let pool = pool()?;
    let schema = Schema::new(&pool.rel.schema).expect("schema");
    let faces: Vec<&FaceRec> = pool.faces.iter().filter(|f| f.oracle_id.starts_with(id)).collect();
    match faces.as_slice() {
        [] => None,
        [one] => Some(lower::judge(&schema, one)),
        many => Some(lower::judge_card(&schema, many)),
    }
}

/// The release's own face for Oracle id 690c7f8e lowers through the census
/// (the embedded body above is its copy).
#[test]
fn the_real_face_lowers() {
    if let Some(r) = real("690c7f8e") {
        r.expect("the real face lowers");
    }
}

/// The lowered triggered abilities' bodies of the real face `id`, or `None`
/// with no release.
fn triggered_bodies(id: &str) -> Option<Vec<Vec<Effect>>> {
    let l = real(id)?.expect("the real face lowers");
    Some(
        l.card
            .abilities
            .iter()
            .filter_map(|a| match a {
                Ability::Triggered { body, .. } => Some(body.effects.clone()),
                _ => None,
            })
            .collect(),
    )
}

/// Whether some triggered ability of `id` leads with the intervening `want`.
fn leads_with(id: &str, want: Cond) {
    let Some(bodies) = triggered_bodies(id) else {
        return;
    };
    let lead = Effect::Intervening(want);
    assert!(
        bodies.iter().any(|b| b.first() == Some(&lead)),
        "{id}: {bodies:?}"
    );
}

/// CR 700.4, 603.4 (morbid, Oracle id 898da62e): "if a creature died this
/// turn" is every player's died tally, at least one.
#[test]
fn morbid_lowers_to_every_players_died_tally() {
    let e = Expr::TurnHistory(PlayerSet::All, History::CreaturesDied);
    leads_with(
        "898da62e",
        Cond::Compare(Num::Expr(Box::new(e)), Cmp::Ge, Num::Fixed(1)),
    );
}

/// CR 119.3, 102.2 (Oracle id c85987b4): "if an opponent lost life this
/// turn" is some opponent's life-loss tally, at least one.
#[test]
fn an_opponents_loss_lowers_to_the_opponent_history() {
    leads_with(
        "c85987b4",
        Cond::OpponentHistory(History::LifeLost, Cmp::Ge, Num::Fixed(1)),
    );
}

/// CR 119.3: only "at least one loss" by the bound opponent this turn lowers;
/// another count, window, event or binding refuses by shape.
#[test]
fn a_life_loss_other_than_at_least_one_refuses() {
    let base = r#"{"args":{"binding":0,"condition":{"args":{"left":{"args":{"event":{"Player":{"event":"LosesLife","objects":null,"players":{"args":{"args":0,"kind":"Bound"},"kind":"One"}}},"measure":"Occurrences","window":"ThisTurn"},"kind":"EventHistory"},"test":{"args":{"comparison":"GreaterOrEqual","value":{"args":1,"kind":"Constant"}},"kind":"Compare"}},"kind":"Compare"},"players":{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"}},"kind":"ExistsPlayer"}"#;
    let lower = |s: &str| {
        let v = json::parse(s.as_bytes()).expect("parses");
        lower::flow::condition(&v)
    };
    assert_eq!(
        lower(base),
        Ok(Cond::OpponentHistory(
            History::LifeLost,
            Cmp::Ge,
            Num::Fixed(1)
        ))
    );
    for (from, to) in [
        (
            r#""args":1,"kind":"Constant""#,
            r#""args":2,"kind":"Constant""#,
        ),
        (r#""ThisTurn""#, r#""ThisCombat""#),
        (r#""LosesLife""#, r#""Discards""#),
        (r#""args":0,"kind":"Bound"}"#, r#""args":1,"kind":"Bound"}"#),
    ] {
        assert!(base.contains(from), "{from}");
        assert!(
            lower(&base.replacen(from, to, 1)).is_err(),
            "{to} must refuse"
        );
    }
    assert_eq!(
        lower(&base.replacen(r#""LosesLife""#, r#""GainsLife""#, 1)),
        Ok(Cond::OpponentHistory(History::LifeGained, Cmp::Ge, Num::Fixed(1)))
    );
}

/// CR 700.4, 110.1: a creature dying and a nonland permanent entering under the
/// controller's control lower to their own tallies, a creature exiled to a watch;
/// another zone, object, measure or window refuses by shape.
#[test]
fn a_zone_change_history_lowers_only_its_two_shapes() {
    let died = r#"{"args":{"event":{"ZoneChange":{"from":"Battlefield","objects":{"args":"Creature","kind":"CardType"},"to":"Graveyard"}},"measure":"Occurrences","window":"ThisTurn"},"kind":"EventHistory"}"#;
    let entered = r#"{"args":{"event":{"ZoneChange":{"from":null,"objects":{"args":[{"args":{"args":"Land","kind":"CardType"},"kind":"Not"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"}],"kind":"AllOf"},"to":"Battlefield"}},"measure":"Occurrences","window":"ThisTurn"},"kind":"EventHistory"}"#;
    let lower = |s: &str| {
        let v = json::parse(s.as_bytes()).expect("parses");
        lower::filter::number(&v)
    };
    let expr = |p, h| Ok(Num::Expr(Box::new(Expr::TurnHistory(p, h))));
    assert_eq!(lower(died), expr(PlayerSet::All, History::CreaturesDied));
    assert_eq!(
        lower(entered),
        expr(PlayerSet::One(PlayerRef::You), History::NonlandEntered)
    );
    // CR 400.7: a creature exiled from the battlefield is a move between two zones, whoever owns it.
    let exiled = Expr::WatchedBy {
        who: PlayerSet::All,
        edge: WatchEdge::Moved {
            from: Some(Zone::Battlefield),
            to: Zone::Exile,
        },
        filter: Box::new(Filter::Type(CardType::Creature)),
    };
    let to_exile = died.replacen(r#""Graveyard""#, r#""Exile""#, 1);
    assert_eq!(lower(&to_exile), Ok(Num::Expr(Box::new(exiled))));
    for (base, from, to) in [
        (died, r#""Graveyard""#, r#""Library""#),
        (died, r#""Occurrences""#, r#""TotalAmount""#),
        (died, r#""ThisTurn""#, r#""ThisCombat""#),
        (entered, r#""from":null"#, r#""from":"Graveyard""#),
        (entered, r#""AbilityController""#, r#""TargetPlayer""#),
    ] {
        assert!(base.contains(from), "{from}");
        assert!(
            lower(&base.replacen(from, to, 1)).is_err(),
            "{to} must refuse"
        );
    }
}

/// CR 701.8a, 109.5: "a noncreature permanent under your control was destroyed by a spell or ability an opponent
/// controlled" is a watch of the player's own; any other cause, player or event refuses.
#[test]
fn a_destruction_by_an_opponent_lowers_to_the_controllers_watch() {
    let base = r#"{"args":{"event":{"Caused":{"cause":{"args":{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"},"kind":"ControlledBy"},"event":{"Object":{"event":"Destroyed","objects":{"args":[{"args":{"args":"Creature","kind":"CardType"},"kind":"Not"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"}],"kind":"AllOf"}}}}},"measure":"Occurrences","window":"ThisTurn"},"kind":"EventHistory"}"#;
    let lower = |s: &str| {
        let v = json::parse(s.as_bytes()).expect("parses");
        lower::filter::number(&v)
    };
    let want = Expr::Watched {
        edge: WatchEdge::DestroyedByOpponent,
        filter: Box::new(Filter::Not(Box::new(Filter::Type(CardType::Creature)))),
    };
    assert_eq!(lower(base), Ok(Num::Expr(Box::new(want))));
    let opponents = r#"{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"}"#;
    let you = r#"{"args":{"kind":"AbilityController"},"kind":"One"}"#;
    for (from, to) in [
        (opponents, you),
        (opponents, r#"{"kind":"All"}"#),
        (you, r#"{"kind":"All"}"#),
        (you, opponents),
        ("Destroyed", "Countered"),
    ] {
        assert!(base.contains(from), "{from}");
        assert!(lower(&base.replacen(from, to, 1)).is_err(), "{to} refuses");
    }
}

/// CR 700.4: "a creature died under your control this turn" is the
/// controller's own controlled-death tally, not every seat's owner tally; a
/// creature they own counts in the owner's (CR 404.1), and the filter's other
/// parts refuse.
#[test]
fn a_death_under_your_control_lowers_to_the_controllers_tally() {
    let base = r#"{"args":{"event":{"ZoneChange":{"from":"Battlefield","objects":{"args":[{"args":"Creature","kind":"CardType"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"}],"kind":"AllOf"},"to":"Graveyard"}},"measure":"Occurrences","window":"ThisTurn"},"kind":"EventHistory"}"#;
    let lower = |s: &str| {
        let v = json::parse(s.as_bytes()).expect("parses");
        lower::filter::number(&v)
    };
    let want = Expr::TurnHistory(
        PlayerSet::One(PlayerRef::You),
        History::CreatureDiedControlled,
    );
    assert_eq!(lower(base), Ok(Num::Expr(Box::new(want))));
    let own = Expr::TurnHistory(PlayerSet::One(PlayerRef::You), History::CreaturesDied);
    let owned = base.replacen("ControlledBy", "OwnedBy", 1);
    assert_eq!(lower(&owned), Ok(Num::Expr(Box::new(own))));
    // CR 608.2h: exiled from under the player's control, whoever owns it.
    let exiled = Expr::Watched {
        edge: WatchEdge::LeftTo(Zone::Exile),
        filter: Box::new(Filter::Type(CardType::Creature)),
    };
    let to_exile = base.replacen("Graveyard", "Exile", 1);
    assert_eq!(lower(&to_exile), Ok(Num::Expr(Box::new(exiled))));
    for (from, to) in [
        (r#""AbilityController""#, r#""TargetPlayer""#),
        (r#""Graveyard""#, r#""Hand""#),
    ] {
        assert!(base.contains(from), "{from}");
        assert!(
            lower(&base.replacen(from, to, 1)).is_err(),
            "{to} must refuse"
        );
    }
}

/// CR 603.6a, 110.1: "a creature entered the battlefield under your control
/// this turn" is the controller's own creature-entered tally; another zone,
/// type or controller refuses.
#[test]
fn a_creature_entering_under_your_control_lowers_to_the_controllers_tally() {
    let base = r#"{"args":{"event":{"ZoneChange":{"from":null,"objects":{"args":[{"args":"Creature","kind":"CardType"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"}],"kind":"AllOf"},"to":"Battlefield"}},"measure":"Occurrences","window":"ThisTurn"},"kind":"EventHistory"}"#;
    let lower = |s: &str| {
        let v = json::parse(s.as_bytes()).expect("parses");
        lower::filter::number(&v)
    };
    let want = Expr::TurnHistory(PlayerSet::One(PlayerRef::You), History::CreatureEntered);
    assert_eq!(lower(base), Ok(Num::Expr(Box::new(want))));
    for (from, to) in [
        (r#""AbilityController""#, r#""TargetPlayer""#),
        (r#""from":null"#, r#""from":"Graveyard""#),
        (r#""Battlefield""#, r#""Graveyard""#),
    ] {
        assert!(base.contains(from), "{from}");
        assert!(
            lower(&base.replacen(from, to, 1)).is_err(),
            "{to} must refuse"
        );
    }
}

/// CR 102.1, 102.3, 603.2 (Oracle ids 916cb70f, 52f1b5a4): "during an
/// opponent's turn" is the controller not being the active player, and
/// "during each of your turns" the controller being it, both event facts.
#[test]
fn whose_turn_lowers_to_the_active_player() {
    let you = Cond::ActivePlayerIs(PlayerRef::You);
    leads_with(
        "916cb70f",
        Cond::OnEvent(Box::new(Cond::Not(Box::new(you.clone())))),
    );
    leads_with("52f1b5a4", Cond::OnEvent(Box::new(you)));
}

/// The history count of `from` to `to` of `objects` (JSON), through the shared number path.
fn zone_count(from: &str, to: &str, objects: &str) -> Result<Num, String> {
    let src = format!(
        r#"{{"args":{{"event":{{"ZoneChange":{{"from":{from},"objects":{objects},"to":"{to}"}}}},"measure":"Occurrences","window":"ThisTurn"}},"kind":"EventHistory"}}"#
    );
    lower::filter::number(&json::parse(src.as_bytes()).expect("parses"))
}

const YOURS: &str = r#"{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"}"#;

fn sub(n: &str) -> String {
    format!(r#"{{"args":"{n}","kind":"Subtype"}}"#)
}

fn all_of(parts: &[&str]) -> String {
    format!(r#"{{"args":[{}],"kind":"AllOf"}}"#, parts.join(","))
}

fn watched(edge: WatchEdge, f: Filter) -> Result<Num, String> {
    Ok(Num::Expr(Box::new(Expr::Watched {
        edge,
        filter: Box::new(f),
    })))
}

/// #4400, CR 603.4, 608.2h, 700.4: "a [filter] entered (died) under your
/// control this turn" is the controller's watched tally of its crossing and
/// filter; card types, subtypes, token or not and one "any of" are the clauses.
#[test]
fn a_filter_entering_or_dying_under_your_control_is_a_watch() {
    let goblin = all_of(&[&sub("Goblin"), YOURS]);
    assert_eq!(
        zone_count("null", "Battlefield", &goblin),
        watched(WatchEdge::Entered, Filter::Subtype("Goblin".into()))
    );
    let creature = r#"{"args":"Creature","kind":"CardType"}"#;
    let not_token = r#"{"args":{"kind":"Token"},"kind":"Not"}"#;
    assert_eq!(
        zone_count("\"Battlefield\"", "Graveyard", &all_of(&[creature, YOURS, not_token])),
        watched(
            WatchEdge::Died,
            Filter::AllOf(vec![
                Filter::Type(CardType::Creature),
                Filter::Not(Box::new(Filter::Token)),
            ])
        )
    );
    let any = format!(
        r#"{{"args":[{},{}],"kind":"AnyOf"}}"#,
        sub("Bird"),
        sub("Frog")
    );
    assert_eq!(
        zone_count("null", "Battlefield", &all_of(&[&any, YOURS])),
        watched(
            WatchEdge::Entered,
            Filter::AnyOf(vec![
                Filter::Subtype("Bird".into()),
                Filter::Subtype("Frog".into())
            ])
        )
    );
}

/// CR 400.7, 603.4: "another [filter] entered under your control this turn" is a watch of its own,
/// which marks what it counts so that the source can leave its own entry out.
#[test]
fn another_filter_entering_under_your_control_is_its_own_watch() {
    let another = r#"{"args":{"args":{"kind":"Source"},"kind":"SameObject"},"kind":"Not"}"#;
    assert_eq!(
        zone_count("null", "Battlefield", &all_of(&[another, &sub("Goblin"), YOURS])),
        watched(WatchEdge::AnotherEntered, Filter::Subtype("Goblin".into()))
    );
}

/// #4400, CR 603.4, 700.4: with no controller clause the count is every
/// player's, with "an opponent controls" the opponents'; "owned by any player"
/// adds nothing.
#[test]
fn a_filter_of_every_player_or_the_opponents_is_a_watch_by_players() {
    let opp = r#"{"args":{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"},"kind":"ControlledBy"}"#;
    let any_owner = r#"{"args":{"kind":"All"},"kind":"OwnedBy"}"#;
    let by = |who, edge, f| {
        Ok(Num::Expr(Box::new(Expr::WatchedBy {
            who,
            edge,
            filter: Box::new(f),
        })))
    };
    let goblin = Filter::Subtype("Goblin".into());
    let g = sub("Goblin");
    assert_eq!(
        zone_count("\"Battlefield\"", "Graveyard", &g),
        by(PlayerSet::All, WatchEdge::Died, goblin.clone())
    );
    assert_eq!(
        zone_count("\"Battlefield\"", "Graveyard", &all_of(&[&g, any_owner])),
        by(PlayerSet::All, WatchEdge::Died, goblin.clone())
    );
    assert_eq!(
        zone_count("null", "Battlefield", &all_of(&[&g, opp])),
        by(PlayerSet::Opponents(PlayerRef::You), WatchEdge::Entered, goblin.clone())
    );
    // Controlled by you with any owner is the controller's own tally.
    assert_eq!(
        zone_count("\"Battlefield\"", "Graveyard", &all_of(&[&g, YOURS, any_owner])),
        watched(WatchEdge::Died, goblin)
    );
}

/// Every clause outside that list keeps the refusal by name.
#[test]
fn a_watch_with_any_other_clause_refuses() {
    let goblin = sub("Goblin");
    let power = r#"{"args":{"property":"Power","test":{"args":{"comparison":"GreaterOrEqual","value":{"args":3,"kind":"Constant"}},"kind":"Compare"}},"kind":"Property"}"#;
    let owned = r#"{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"OwnedBy"}"#;
    let opp = r#"{"args":{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"},"kind":"ControlledBy"}"#;
    let another = r#"{"args":{"args":{"kind":"Source"},"kind":"SameObject"},"kind":"Not"}"#;
    let two_any = format!(r#"{{"args":[{goblin}],"kind":"AnyOf"}}"#);
    let cases = [
        all_of(&[&goblin, power, YOURS]),
        all_of(&[&goblin, owned]),
        all_of(&[&goblin, opp, YOURS]),
        all_of(&[&goblin, owned, opp]),
        // "Another" is known of your own entries alone, once.
        all_of(&[&goblin, another]),
        all_of(&[&goblin, opp, another]),
        all_of(&[&goblin, YOURS, another, another]),
        all_of(&[YOURS, another]),
        all_of(&[&goblin, YOURS, YOURS]),
        all_of(&[&two_any, &two_any, YOURS]),
        all_of(&[YOURS]),
        all_of(&[opp]),
    ];
    for o in &cases {
        let e = zone_count("null", "Battlefield", o).expect_err(o);
        assert!(e.contains("history zone change"), "{o}: {e}");
    }
    let died = zone_count("\"Battlefield\"", "Graveyard", &all_of(&[&goblin, YOURS, another]));
    assert!(died.is_err(), "another died: {died:?}");
    let ok = all_of(&[&goblin, YOURS]);
    for (from, to) in [("\"Hand\"", "Battlefield"), ("null", "Exile"), ("\"Battlefield\"", "Hand")] {
        assert!(zone_count(from, to, &ok).is_err(), "{from} to {to}");
    }
    assert!(zone_count("null", "Battlefield", &ok).is_ok());
}

/// The real faces that held the refusal lower their history now (Oracle ids:
/// entered 43fea418, d090131d, 0d1c6a82; died e4544369, e5762815; a land
/// 3708eaae; one of four subtypes 5bb06e6f; the commander list's a6e7cbfc,
/// which keeps its Incubate refusal).
#[test]
fn the_real_faces_lose_the_zone_change_refusal() {
    for id in [
        "43fea418", "d090131d", "0d1c6a82", "e4544369", "e5762815", "3708eaae", "5bb06e6f",
        "a6e7cbfc",
    ] {
        let Some(r) = real(id) else { return };
        if let Err(why) = r {
            assert!(
                why.iter().all(|w| !w.contains("history zone change")),
                "{id}: {why:?}"
            );
        }
    }
}

/// The `EventHistory` of the tokens a player created this turn (CR 111.2).
fn created(players: &str, objects: &str, measure: &str, window: &str) -> String {
    format!(
        r#"{{"args":{{"event":{{"Player":{{"event":"CreatesToken","objects":{objects},"players":{players}}}}},"measure":"{measure}","window":"{window}"}},"kind":"EventHistory"}}"#
    )
}

/// CR 111.2, 500.4: the controller's tokens created this turn, of any kind or
/// of tokens, lowers to the tally; every other player set, object kind,
/// measure or window refuses by name.
#[test]
fn tokens_created_lowers_for_the_controller_only() {
    let you = r#"{"args":{"kind":"AbilityController"},"kind":"One"}"#;
    let expect = Ok(Num::Expr(Box::new(Expr::TurnHistory(
        PlayerSet::One(PlayerRef::You),
        History::TokensCreated,
    ))));
    let lower = |s: &str| {
        let v = json::parse(s.as_bytes()).expect("parses");
        lower::filter::number(&v)
    };
    for objects in [r#"{"kind":"Any"}"#, "null", r#"{"kind":"Token"}"#] {
        let n = lower(&created(you, objects, "Occurrences", "ThisTurn"));
        assert_eq!(n.map_err(|_| ()), expect, "{objects}");
    }
    let creature = r#"{"args":"Creature","kind":"CardType"}"#;
    let goblin = r#"{"args":"Goblin","kind":"Subtype"}"#;
    let any = r#"{"kind":"Any"}"#;
    // CR 111.10, 111.2 (#5512): one of the four predefined kinds is a watch of
    // the creator's created tokens of that subtype.
    for name in ["Treasure", "Food", "Clue", "Blood"] {
        let objects = format!(r#"{{"args":"{name}","kind":"Subtype"}}"#);
        let want = Ok(Num::Expr(Box::new(Expr::Watched {
            edge: WatchEdge::Created,
            filter: Box::new(Filter::Subtype(name.into())),
        })));
        let n = lower(&created(you, &objects, "Occurrences", "ThisTurn"));
        assert_eq!(n.map_err(|_| ()), want, "{name}");
        let raw = created(r#"{"kind":"All"}"#, &objects, "Occurrences", "ThisTurn");
        assert!(lower(&raw).is_err(), "{raw}");
    }
    for (players, objects, measure, window) in [
        (you, creature, "Occurrences", "ThisTurn"),
        (you, goblin, "Occurrences", "ThisTurn"),
        (you, any, "TotalAmount", "ThisTurn"),
        (you, any, "Occurrences", "LastTurn"),
        (r#"{"kind":"All"}"#, any, "Occurrences", "ThisTurn"),
        (
            r#"{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"}"#,
            any,
            "Occurrences",
            "ThisTurn",
        ),
    ] {
        let raw = created(players, objects, measure, window);
        assert!(lower(&raw).is_err(), "{raw}");
    }
}

/// CR 602.5b, 603.4, 608.2h, 603.2: the three faces that ask for the count
/// lower (an activation condition, an end step "if", an amount read at
/// resolution); the fourth (ca5ecc26) looks at that many cards (a computed
/// look count, CR 701.20e); the four trigger faces lower to `CreatesToken` (and 0c4e2c90
/// keeps only `StoryCounter`, not `CreatesToken`).
#[test]
fn the_real_faces_read_the_count_and_the_triggers_lower() {
    if let Some(r) = real("ca5ecc26") {
        let l = r.unwrap_or_else(|why| panic!("ca5ecc26: {why:?}"));
        let dbg = format!("{:?}", l.card.abilities);
        assert!(dbg.contains("n: Expr(TurnHistory(One(You), TokensCreated))"), "{dbg}");
    }
    // #5512: the count of the Treasures the controller created this turn is
    // read. Its other ability asks for the mana spent to activate it, which the
    // compiler refuses (CR 602.2b), so the card lowers and is not on.
    if let Some(r) = real("7446c013") {
        let l = r.unwrap_or_else(|why| panic!("7446c013: {why:?}"));
        let dbg = format!("{:?}", l.card.abilities);
        assert!(dbg.contains("ManaSpent"), "{dbg}");
    }
    for id in ["c232d974", "17bd7ef7", "77cf4fb1"] {
        let Some(r) = real(id) else { return };
        let l = r.unwrap_or_else(|why| panic!("{id}: {why:?}"));
        let dbg = format!("{:?}", l.card.abilities);
        assert!(dbg.contains("TokensCreated"), "{id}: {dbg}");
    }
    for id in ["168d5711", "0636b6c3", "2a20530b", "a720f3d3", "0c4e2c90"] {
        let Some(r) = real(id) else { return };
        let l = r.unwrap_or_else(|why| panic!("{id}: {why:?}"));
        let dbg = format!("{:?}", l.card.abilities);
        assert!(dbg.contains("CreatesToken"), "{id}: {dbg}");
    }
}

/// CR 111.2, 603.2, 603.2c: unsupported `FirstEachTurn`/`NthEachTurn` shapes
/// on `CreatesToken` refuse (a token of one kind, the Nth batch), the Nth token
/// of any kind lowers, and `AnyOf` overlap distinguishes enter vs sacrifice.
#[test]
fn creates_token_first_each_turn_and_anyof_refuse_unsound_shapes() {
    use gx_ir::ability::TriggerEvent as E;
    let you = r#"{"args":{"kind":"AbilityController"},"kind":"One"}"#;
    let nth = |objects: &str, n: u8| {
        format!(r#"{{"NthEachTurn":{{"count":"PerPlayer","event":{{"Player":{{"event":"CreatesToken","objects":{objects},"players":{you}}}}},"test":{{"args":{{"comparison":"Equal","value":{{"args":{n},"kind":"Constant"}}}},"kind":"Compare"}}}}}}"#)
    };
    let blood = r#"{"args":"Blood","kind":"Subtype"}"#;
    for raw in [
        format!(r#"{{"FirstEachTurn":{{"Player":{{"event":"CreatesToken","objects":{blood},"players":{you}}}}}}}"#),
        nth(blood, 2),
    ] {
        assert!(lower::ability::trigger_event(&json::parse(raw.as_bytes()).unwrap()).is_err());
    }
    let any = r#"{"kind":"Any"}"#;
    for n in [1, 2, 3] {
        let raw = nth(any, n);
        let got = lower::ability::trigger_event(&json::parse(raw.as_bytes()).unwrap());
        let inner = E::CreatesToken { players: PlayerSet::One(PlayerRef::You), objects: Filter::Any };
        assert_eq!(got, Ok(E::NthEachTurn(Box::new(inner), n)), "{raw}");
    }
    let ct = E::CreatesToken { players: PlayerSet::One(PlayerRef::You), objects: Filter::Token };
    let etb = E::ZoneChange { from: None, to: gx_ir::filter::Zone::Battlefield, objects: Filter::Token };
    let sac = E::Sacrifices { players: PlayerSet::One(PlayerRef::You), objects: Filter::Token };
    assert!(gx_front::lower::anyof::overlap(&ct, &etb));
    assert!(!gx_front::lower::anyof::overlap(&ct, &sac));
}

/// The `CountPlayers` of the opponents `attacker` attacked in `window`
/// (CR 508.6, 500.4), as the release prints it.
fn attacked_by(attacker: &str, window: &str) -> String {
    format!(
        r#"{{"args":{{"args":{{"attacker":{attacker},"window":"{window}"}},"kind":"OpponentsAttackedBy"}},"kind":"CountPlayers"}}"#
    )
}

/// CR 508.6, 500.4: the number of different opponents the controller attacked
/// this turn lowers to `Expr::OpponentsAttacked`; another attacker, another
/// window and the set read as players refuse by the grammar's name.
#[test]
fn opponents_attacked_lowers_for_the_controller_this_turn() {
    let you = r#"{"kind":"AbilityController"}"#;
    let lower = |s: &str| {
        let v = json::parse(s.as_bytes()).expect("parses");
        lower::filter::number(&v)
    };
    let n = lower(&attacked_by(you, "ThisTurn"));
    let want = Num::Expr(Box::new(Expr::OpponentsAttacked(PlayerRef::You)));
    assert_eq!(n.map_err(|_| ()), Ok(want));
    for (who, window) in [
        (r#"{"args":0,"kind":"Bound"}"#, "ThisTurn"),
        (r#"{"kind":"EventSubject"}"#, "ThisTurn"),
        (you, "LastTurn"),
        (you, "ThisCombat"),
    ] {
        let raw = attacked_by(who, window);
        let why = lower(&raw).expect_err(&raw);
        assert!(why.contains("OpponentsAttackedBy"), "{raw}: {why}");
    }
}

/// CR 508.6: the real faces that count the opponents the controller attacked
/// lower to the count; the draw and life-loss pair is one of them.
#[test]
fn the_real_faces_count_the_opponents_attacked() {
    for id in ["2a078705", "2f0bad22", "08c6ca45", "ad645324"] {
        let Some(r) = real(id) else { return };
        match r {
            Ok(l) => {
                let dbg = format!("{:?}", l.card.abilities);
                assert!(dbg.contains("OpponentsAttacked"), "{id}: {dbg}");
            }
            Err(why) => assert!(
                why.iter().all(|w| !w.contains("OpponentsAttackedBy")),
                "{id}: {why:?}"
            ),
        }
    }
}

/// CR 404.1, 603.10a, 500.4: the real faces reading whether a card left your
/// graveyard this turn lower, and unsupported shapes refuse.
#[test]
fn the_real_faces_read_left_graveyard_this_turn() {
    let eh = |m: &str, w: &str, o: &str| {
        format!(r#"{{"kind":"EventHistory","args":{{"event":{{"Object":{{"event":"LeavesGraveyard","objects":{o}}}}},"measure":"{m}","window":"{w}"}}}}"#)
    };
    let lower = |s: &str| lower::filter::number(&json::parse(s.as_bytes()).expect("parses"));
    let owned = r#"{"kind":"OwnedBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}"#;
    let in_gy = r#"{"kind":"InZone","args":{"Players":{"players":{"kind":"One","args":{"kind":"AbilityController"}},"zone":"Graveyard"}}}"#;
    let want = Ok(Num::Expr(Box::new(Expr::TurnHistory(PlayerSet::One(PlayerRef::You), History::LeftGraveyard))));
    assert_eq!(lower(&eh("Occurrences", "ThisTurn", owned)), want);
    assert_eq!(lower(&eh("Occurrences", "ThisTurn", in_gy)), want);
    let opp = r#"{"kind":"OwnedBy","args":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}}"#;
    let creat = format!(r#"{{"kind":"AllOf","args":[{{"kind":"CardType","args":"Creature"}},{owned}]}}"#);
    for raw in [
        eh("TotalAmount", "ThisTurn", owned),
        eh("Occurrences", "LastTurn", owned),
        eh("Occurrences", "ThisTurn", opp),
        eh("Occurrences", "ThisTurn", &creat),
    ] {
        assert!(lower(&raw).is_err(), "{raw} must refuse");
    }
    for id in ["3bed0b60", "51af3da5", "689c41e9", "9e96d12b", "a76adc88"] {
        let Some(r) = real(id) else { return };
        let l = r.unwrap_or_else(|why| panic!("{id}: {why:?}"));
        assert!(format!("{:?}", l.card.abilities).contains("LeftGraveyard"), "{id}");
    }
}

/// CR 121.2, 119.9, 601.2f, 601.2i, 700.4: expanded turn-history shapes
/// (opponent draws/life-gain/creature-entry, zero-occurrence life loss,
/// any-permanent departure, "another spell" in Casting/Spell/Triggered, and
/// "another died/entered" on battlefield triggers) lower cleanly.
#[test]
fn expanded_turn_history_shapes_lower() {
    let lower_cond = |s: &str| lower::flow::condition(&json::parse(s.as_bytes()).expect("parses"));
    let lower_num = |s: &str| lower::filter::number(&json::parse(s.as_bytes()).expect("parses"));
    // Zero occurrences of life loss -> LifeLost == 0 (CR 119.10).
    let no_loss = r#"{"kind":"Compare","args":{"left":{"kind":"EventHistory","args":{"event":{"Player":{"event":"LosesLife","objects":null,"players":{"kind":"One","args":{"kind":"AbilityController"}}}},"measure":"Occurrences","window":"ThisTurn"}},"test":{"kind":"Compare","args":{"comparison":"Equal","value":{"kind":"Constant","args":0}}}}}"#;
    assert_eq!(
        lower_cond(no_loss),
        Ok(Cond::Compare(
            Num::Expr(Box::new(Expr::TurnHistory(
                PlayerSet::One(PlayerRef::You),
                History::LifeLost
            ))),
            Cmp::Eq,
            Num::Fixed(0),
        ))
    );
    // Any permanent left the battlefield this turn -> TurnHistory(All, LeftBattlefield).
    let any_left = r#"{"kind":"EventHistory","args":{"event":{"Object":{"event":"LeavesBattlefield","objects":{"kind":"Any"}}},"measure":"Occurrences","window":"ThisTurn"}}"#;
    assert_eq!(
        lower_num(any_left),
        Ok(Num::Expr(Box::new(Expr::TurnHistory(
            PlayerSet::All,
            History::LeftBattlefield
        ))))
    );
    // Opponent drew >= 3 cards this turn -> OpponentHistory(Draws, Ge, 3).
    let opp_draws = r#"{"kind":"ExistsPlayer","args":{"binding":0,"players":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}},"condition":{"kind":"Compare","args":{"left":{"kind":"EventHistory","args":{"event":{"Player":{"event":"Draws","objects":null,"players":{"kind":"One","args":{"kind":"Bound","args":0}}}},"measure":"Occurrences","window":"ThisTurn"}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":3}}}}}}}"#;
    assert_eq!(
        lower_cond(opp_draws),
        Ok(Cond::OpponentHistory(History::Draws, Cmp::Ge, Num::Fixed(3)))
    );
    // Real faces unlocked across spell/zone/life/event history, Casting(If)
    // opponent-controls-one, and CountPlayers(Matching) rewrites.
    for id in [
        "3f6101a5", "695a84b5", "763882f9", "ef06e10c", "cfc7cef7",
        "259efd92", "25f5cca6", "c8fedb0e", "1bd26692", "41353001", "f86b9a01",
        "90076bf5", "4e215ede", "25a63171", "1abcdddd", "3afe4852", "986a7ad0",
        "7af69a44", "f4964f74",
    ] {
        let Some(r) = real(id) else { return };
        r.unwrap_or_else(|why| panic!("{id}: {why:?}"));
    }
    // Negative: `CastFromGraveyard` + `Not(SameObject(Source))` in Casting(If) is NOT stripped.
    let gy_cast = r#"{"kind":"Casting","args":{"If":{"condition":{"kind":"Compare","args":{"left":{"kind":"EventHistory","args":{"event":{"Spell":{"event":"Cast","players":{"kind":"One","args":{"kind":"AbilityController"}},"spells":{"kind":"AllOf","args":[{"kind":"Cast","args":{"by":null,"from":"Graveyard"}},{"kind":"Not","args":{"kind":"SameObject","args":{"kind":"Source"}}}]}}},"measure":"Occurrences","window":"ThisTurn"}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":1}}}}},"rule":{"ReduceCost":[]}}}}"#;
    let gy_val = json::parse(gy_cast.as_bytes()).expect("parses");
    assert!(lower::ability::ability(&gy_val).is_err(), "graveyard cast-from filter must not be stripped");
    // Negative: `EntersUnderControl` with mismatched event vs history filter is NOT bumped.
    let mismatch = r#"{"kind":"Triggered","args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[]},"event":{"Player":{"event":"EntersUnderControl","objects":{"kind":"AllOf","args":[{"kind":"CardType","args":"Permanent"},{"kind":"ControlledBy","args":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}}]},"players":{"kind":"All"}}},"intervening_if":{"kind":"Compare","args":{"left":{"kind":"EventHistory","args":{"event":{"ZoneChange":{"from":null,"objects":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"EventSubject"}}},{"kind":"Not","args":{"kind":"SameObject","args":{"kind":"EventSubject"}}}]},"to":"Battlefield"}},"measure":"Occurrences","window":"ThisTurn"}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":1}}}}},"limits":{"per_turn":null,"total":null}}}"#;
    let mm_val = json::parse(mismatch.as_bytes()).expect("parses");
    assert!(lower::ability::ability(&mm_val).is_err(), "mismatched EntersUnderControl filter must not be bumped");
}

/// The objects of `parts` that a zone change moved to `to` this turn, counted.
fn moved_this_turn(from: &str, to: &str, parts: &[&str]) -> String {
    format!(
        r#"{{"kind":"EventHistory","args":{{"event":{{"ZoneChange":{{"from":{from},"objects":{},"to":"{to}"}}}},"measure":"Occurrences","window":"ThisTurn"}}}}"#,
        all_of(parts)
    )
}

/// A triggered ability on `event` with the condition `test` and one instruction, or none.
fn trigger(event: &str, test: &str, instruction: &str) -> Value {
    let s = format!(
        r#"{{"kind":"Triggered","args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{instruction}]}},"event":{event},"intervening_if":{test},"limits":{{"per_turn":null,"total":null}}}}}}"#
    );
    json::parse(s.as_bytes()).expect("parses")
}

/// CR 400.7, 603.4: a permanent on the battlefield as the end step begins has not died, so "another" that
/// died is any that died. Of a card in a graveyard that is not so, and "none other" stays refused.
#[test]
fn another_that_died_is_any_that_died_for_a_permanent_as_a_step_begins() {
    let another = r#"{"args":{"args":{"kind":"Source"},"kind":"SameObject"},"kind":"Not"}"#;
    let goblin = sub("Goblin");
    let test = |op: &str, n: u8, parts: &[&str]| {
        let left = moved_this_turn("\"Battlefield\"", "Graveyard", parts);
        format!(
            r#"{{"kind":"Compare","args":{{"left":{left},"test":{{"kind":"Compare","args":{{"comparison":"{op}","value":{{"kind":"Constant","args":{n}}}}}}}}}}}"#
        )
    };
    let end = r#"{"Turn":{"players":{"kind":"One","args":{"kind":"AbilityController"}},"point":"EndStepBegins"}}"#;
    let life = r#"{"kind":"Effect","args":{"operation":{"kind":"GainLife","args":{"amount":{"kind":"Constant","args":1},"players":{"kind":"One","args":{"kind":"AbilityController"}}}},"result":4294967295}}"#;
    let of = |c: &str| trigger(end, c, life);
    let with = of(&test("GreaterOrEqual", 1, &[&goblin, YOURS, another]));
    let plain = of(&test("GreaterOrEqual", 1, &[&goblin, YOURS]));
    let read = lower::ability::ability(&with);
    assert!(read.is_ok(), "{read:?}");
    assert_eq!(read, lower::ability::ability(&plain));
    let none = of(&test("Equal", 0, &[&goblin, YOURS, another]));
    assert!(lower::ability::ability(&none).is_err());
    let yard = Value::Obj(vec![
        ("kind".into(), Value::Str("Scoped".into())),
        (
            "args".into(),
            Value::Obj(vec![
                ("ability".into(), with),
                ("zones".into(), Value::Arr(vec![Value::Str("Graveyard".into())])),
            ]),
        ),
    ]);
    let why = lower::ability::ability(&yard).expect_err("the card itself may have died");
    assert_eq!(why, "shape:another died, of a card elsewhere");
}

/// CR 608.2h: "for each other Goblin that entered" as a Goblin enters is one less than all of them; as
/// another kind enters it is not, and stays refused.
#[test]
fn the_others_like_the_object_that_entered_are_all_less_one() {
    let itself = r#"{"args":{"args":{"kind":"EventSubject"},"kind":"SameObject"},"kind":"Not"}"#;
    let of = |entering: &str| {
        let event = format!(
            r#"{{"Player":{{"event":"EntersUnderControl","objects":{},"players":{{"kind":"All"}}}}}}"#,
            all_of(&[&sub(entering), YOURS])
        );
        let n = moved_this_turn("null", "Battlefield", &[&sub("Goblin"), YOURS, itself]);
        let put = format!(
            r#"{{"kind":"Effect","args":{{"operation":{{"kind":"PutCounters","args":{{"placements":[{{"amount":{n},"kind":{{"PowerToughness":[1,1]}},"recipients":{{"kind":"Objects","args":{{"kind":"One","args":{{"kind":"EventSubject"}}}}}},"selection":null}}]}}}},"result":4294967295}}}}"#
        );
        lower::ability::ability(&trigger(&event, "null", &put))
    };
    let got = format!("{:?}", of("Goblin").expect("lowers"));
    assert!(got.contains("Sub") && got.contains("Entered") && !got.contains("Another"), "{got}");
    assert!(of("Elf").is_err());
}

/// CR 708.3: a permanent is asked whether it entered face down, and only as it entered.
#[test]
fn a_face_down_entry_is_a_watch_and_a_face_down_death_is_not() {
    let down = r#"{"args":"FaceDown","kind":"State"}"#;
    let creature = r#"{"args":"Creature","kind":"CardType"}"#;
    assert_eq!(
        zone_count("null", "Battlefield", &all_of(&[creature, down, YOURS])),
        watched(
            WatchEdge::Entered,
            Filter::AllOf(vec![Filter::Type(CardType::Creature), Filter::FaceDown])
        )
    );
    assert!(zone_count("\"Battlefield\"", "Graveyard", &all_of(&[creature, down, YOURS])).is_err());
}
