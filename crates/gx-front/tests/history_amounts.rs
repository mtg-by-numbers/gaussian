//! A this-turn history read as an amount (CR 119.3, 120.3a): the life one
//! target player lost, the life lost by every player, and the damage dealt to
//! the controller or to one target lower to that player's tally,
//! `Expr::TurnHistory`. Another measure, window, recipient, source or event
//! kind refuses by shape.

gx_alloc::install!();

use gx_front::json;
use gx_front::lower;
use gx_ir::arith::{Expr, History, Together, WatchEdge};
use gx_ir::filter::{CardType, Filter, ObjRef, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::value::Value as Num;

const TARGET: &str = r#"{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"}"#;
const OPPONENTS: &str = r#"{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"}"#;
const YOU: &str = r#"{"args":{"kind":"AbilityController"},"kind":"One"}"#;

/// A life event of `players` as the release spells it.
fn life(event: &str, players: &str) -> String {
    format!(
        r#"{{"args":{{"event":{{"Player":{{"event":"{event}","objects":null,"players":{players}}}}},"measure":"TotalAmount","window":"ThisTurn"}},"kind":"EventHistory"}}"#
    )
}

/// All damage dealt to `players` as the release spells it.
fn damage(players: &str) -> String {
    format!(
        r#"{{"args":{{"event":{{"Damage":{{"grouping":"SourceRecipient","kind":"Any","recipients":{{"Players":{players}}},"source_kind":"Any","sources":{{"kind":"Any"}},"subject":"Recipient"}}}},"measure":"TotalAmount","window":"ThisTurn"}},"kind":"EventHistory"}}"#
    )
}

fn lower(s: &str) -> Result<Num, String> {
    lower::filter::number(&json::parse(s.as_bytes()).expect("parses"))
}

fn tally(who: PlayerSet, h: History) -> Num {
    Num::Expr(Box::new(Expr::TurnHistory(who, h)))
}

/// CR 119.3: a target's life lost, and every player's, are tallies.
#[test]
fn life_lost_by_a_target_or_by_all_lowers_to_the_tally() {
    assert_eq!(
        lower(&life("LosesLife", TARGET)),
        Ok(tally(PlayerSet::One(PlayerRef::Target(0)), History::LifeLost))
    );
    assert_eq!(
        lower(&life("LosesLife", r#"{"kind":"All"}"#)),
        Ok(tally(PlayerSet::All, History::LifeLost))
    );
    assert_eq!(
        lower(&life("GainsLife", YOU)),
        Ok(tally(PlayerSet::One(PlayerRef::You), History::LifeGained))
    );
}

/// CR 120.3a: damage dealt to the controller or a target is `DamageTaken`.
#[test]
fn damage_dealt_to_a_player_lowers_to_the_tally() {
    for (p, r) in [(YOU, PlayerRef::You), (TARGET, PlayerRef::Target(0))] {
        assert_eq!(
            lower(&damage(p)),
            Ok(tally(PlayerSet::One(r), History::DamageTaken))
        );
    }
}

/// CR 102.2, 102.3, 119.3, 120.3a: what "your opponents" lost or were dealt is
/// every seat's tally less the controller's own.
#[test]
fn the_opponents_total_is_every_seat_less_the_controllers() {
    let every = |h| tally(PlayerSet::All, h);
    let own = |h| tally(PlayerSet::One(PlayerRef::You), h);
    let less = |h| Ok(Num::Expr(Box::new(Expr::Sub(every(h), own(h)))));
    assert_eq!(
        lower(&life("LosesLife", OPPONENTS)),
        less(History::LifeLost)
    );
    assert_eq!(
        lower(&life("GainsLife", OPPONENTS)),
        less(History::LifeGained)
    );
    assert_eq!(lower(&damage(OPPONENTS)), less(History::DamageTaken));
    // Opponents of a chosen player are not the controller's.
    let of_target = OPPONENTS.replace("AbilityController", "EventSubject");
    assert!(lower(&life("LosesLife", &of_target)).is_err());
    assert!(lower(&damage(&of_target)).is_err());
}

/// Every other measure, window, source or recipient refuses.
#[test]
fn every_other_shape_refuses() {
    let d = damage(YOU);
    for (from, to) in [
        (r#""TotalAmount""#, r#""Occurrences""#),
        (r#""ThisTurn""#, r#""ThisGame""#),
        (r#""source_kind":"Any""#, r#""source_kind":"Permanent""#),
        (r#""sources":{"kind":"Any"}"#, r#""sources":{"kind":"Source"}"#),
        (r#""Players""#, r#""Objects""#),
    ] {
        assert!(d.contains(from), "{from}");
        assert!(lower(&d.replacen(from, to, 1)).is_err(), "{to} must refuse");
    }
    let l = life("LosesLife", TARGET);
    assert!(lower(&l.replacen("TotalAmount", "Occurrences", 1)).is_err());
    assert!(lower(&l.replacen(r#""objects":null"#, r#""objects":{"kind":"Any"}"#, 1)).is_err());
    assert!(lower(&life("LosesLife", r#"{"kind":"OpponentsOf"}"#)).is_err());
}

/// CR 120.3, 510.2, 608.2h: combat or other damage to a player is a watch over its source, any
/// source or one of a kind; a source the watch does not know by its characteristics refuses.
#[test]
fn damage_of_one_kind_is_a_watch_of_its_source() {
    use gx_ir::filter::Colour;
    let of = |kind: &str, source: &str| {
        let d = damage(YOU)
            .replace(r#""kind":"Any","recipients""#, &format!(r#""kind":"{kind}","recipients""#))
            .replace(r#""sources":{"kind":"Any"}"#, &format!(r#""sources":{source}"#));
        lower(&d)
    };
    let watch = |edge, filter| {
        let filter = Box::new(filter);
        Ok(Num::Expr(Box::new(Expr::Watched { edge, filter })))
    };
    let red = r#"{"args":"Red","kind":"Color"}"#;
    assert_eq!(of("Combat", r#"{"kind":"Any"}"#), watch(WatchEdge::CombatDamage, Filter::Any));
    assert_eq!(of("Noncombat", red), watch(WatchEdge::NoncombatDamage, Filter::Colour(Colour::R)));
    assert!(of("Any", red).is_err(), "the kept tally asks nothing of the source");
    assert!(of("Combat", r#"{"kind":"Source"}"#).is_err());
}

/// CR 120.2b: noncombat damage by the sources you controlled, to anything, is a watch of its own; another
/// player's sources, combat damage or damage to players alone refuse.
#[test]
fn noncombat_damage_by_your_sources_is_a_watch_of_their_controller() {
    use gx_ir::filter::Colour;
    const EVENT: &str = r#"{"Damage":{"grouping":"SourceRecipient","kind":"Noncombat","recipients":"Any","source_kind":"Any","sources":{"args":[{"args":"Red","kind":"Color"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"}],"kind":"AllOf"},"subject":"Source"}}"#;
    let red = watch(WatchEdge::NoncombatDealtBy, Filter::Colour(Colour::R));
    assert_eq!(counted(EVENT, "TotalAmount"), num(red));
    assert!(counted(EVENT, "Occurrences").is_err());
    for (from, to) in [
        (r#""kind":"Noncombat""#, r#""kind":"Combat""#),
        (r#""recipients":"Any""#, r#""recipients":{"Players":{"kind":"All"}}"#),
        (r#"{"args":{"kind":"AbilityController"},"kind":"One"}"#, r#"{"kind":"All"}"#),
    ] {
        assert!(EVENT.contains(from), "{from}");
        let other = EVENT.replacen(from, to, 1);
        assert!(counted(&other, "TotalAmount").is_err(), "{to} must refuse");
    }
}

/// CR 116.2b, 608.2c: the permanents a player turned face up are a watch of its own; of a quality it refuses.
#[test]
fn permanents_you_turned_face_up_are_a_watch() {
    let types = ["Artifact", "Battle", "Creature", "Enchantment", "Land", "Planeswalker"];
    let event = |n: usize| {
        let of = types[..n].iter().map(|t| format!(r#"{{"args":"{t}","kind":"CardType"}}"#));
        let of = of.collect::<Vec<_>>().join(",");
        format!(
            r#"{{"Player":{{"event":"TurnsFaceUp","objects":{{"args":[{of}],"kind":"AnyOf"}},"players":{{"args":{{"kind":"AbilityController"}},"kind":"One"}}}}}}"#
        )
    };
    let any = watch(WatchEdge::TurnedUp, Filter::Any);
    assert_eq!(counted(&event(6), "Occurrences"), num(any));
    assert!(counted(&event(5), "Occurrences").is_err());
}

/// `event` counted this turn by `measure`, as the release spells it.
fn counted(event: &str, measure: &str) -> Result<Num, String> {
    lower(&format!(
        r#"{{"args":{{"event":{event},"measure":"{measure}","window":"ThisTurn"}},"kind":"EventHistory"}}"#
    ))
}

const CREATURE: &str = r#"{"args":"Creature","kind":"CardType"}"#;

fn watch(edge: WatchEdge, filter: Filter) -> Expr {
    let filter = Box::new(filter);
    Expr::Watched { edge, filter }
}

fn num(e: Expr) -> Result<Num, String> {
    Ok(Num::Expr(Box::new(e)))
}

/// CR 122.6, 109.4: the counters a player put on objects are a watch for that player, "you
/// control" asked of the object as you put them; any other clause refuses.
#[test]
fn counters_put_are_a_watch_for_the_player_who_puts_them() {
    let put = |by: &str, kind: &str, objects: &str| {
        format!(
            r#"{{"Batch":{{"count":null,"event":{{"Counters":{{"by":{by},"change":"Put","kind":{kind},"objects":{objects}}}}},"including":null,"per":"Subject"}}}}"#
        )
    };
    let plus = r#"{"PowerToughness":[1,1]}"#;
    let yours = format!(r#"{{"args":[{CREATURE},{{"args":{YOU},"kind":"ControlledBy"}}],"kind":"AllOf"}}"#);
    let creature = Filter::Type(CardType::Creature);
    let all = "TotalAmount";
    assert_eq!(
        counted(&put(YOU, "null", CREATURE), all),
        num(watch(WatchEdge::CountersPut, creature.clone()))
    );
    let mine = Filter::AllOf(vec![creature, Filter::Controller(Relation::You)]);
    assert_eq!(
        counted(&put(YOU, plus, &yours), all),
        num(watch(WatchEdge::PlusOnePut, mine))
    );
    let theirs = yours.replace(YOU, OPPONENTS);
    for (e, measure) in [
        (put("null", "null", CREATURE), all),
        (put(YOU, r#"{"PowerToughness":[-1,-1]}"#, CREATURE), all),
        (put(YOU, plus, &theirs), all),
        (put(OPPONENTS, plus, &yours), all),
        (put(YOU, plus, r#"{"kind":"Any"}"#), all),
        (put(YOU, plus, CREATURE), "Occurrences"),
        (put(YOU, plus, CREATURE).replace("Subject", "Whole"), all),
        (put(YOU, plus, CREATURE).replace("Put", "Removed"), all),
    ] {
        assert!(counted(&e, measure).is_err(), "{e} {measure}");
    }
}

/// CR 400.3, 400.7: an object put from one zone into another is a watch for its owner; "any of"
/// adds up only events of which no one is two.
#[test]
fn a_move_between_two_zones_is_a_watch_for_the_owner() {
    let went = |from: &str, to: &str, objects: &str| {
        format!(r#"{{"ZoneChange":{{"from":{from},"objects":{objects},"to":"{to}"}}}}"#)
    };
    let owned = format!(r#"{{"args":{YOU},"kind":"OwnedBy"}}"#);
    let card = r#"{"args":{"kind":"Token"},"kind":"Not"}"#;
    let no_token = Filter::Not(Box::new(Filter::Token));
    let of = |parts: &[&str]| format!(r#"{{"args":[{}],"kind":"AllOf"}}"#, parts.join(","));
    let n = "Occurrences";
    let edge = |from, to| WatchEdge::Moved { from, to };
    let (hand, library) = (r#""Hand""#, r#""Library""#);
    let bf = r#""Battlefield""#;
    let e = went(bf, "Graveyard", &of(&[CREATURE, &owned, card]));
    let f = Filter::AllOf(vec![Filter::Type(CardType::Creature), no_token.clone()]);
    let died = edge(Some(Zone::Battlefield), Zone::Graveyard);
    assert_eq!(counted(&e, n), num(watch(died, f)));
    let who = PlayerSet::All;
    let filter = Box::new(no_token);
    let exiled = edge(None, Zone::Exile);
    let any = Expr::WatchedBy { who, edge: exiled, filter };
    assert_eq!(counted(&went("null", "Exile", card), n), num(any));
    let either = |a: &str, b: &str| format!(r#"{{"AnyOf":[{a},{b}]}}"#);
    let (h, l) = (went(hand, "Graveyard", &owned), went(library, "Graveyard", &owned));
    let from = |z| Num::Expr(Box::new(watch(edge(Some(z), Zone::Graveyard), Filter::Any)));
    let sum = Expr::Add(from(Zone::Hand), from(Zone::Library));
    assert_eq!(counted(&either(&h, &l), n), num(sum));
    let sacrificed = format!(r#"{{"Player":{{"event":"Sacrifices","objects":null,"players":{YOU}}}}}"#);
    for e in [
        either(&h, &h),
        either(&went("null", "Exile", card), &went(hand, "Exile", card)),
        either(&sacrificed, &h),
        went(hand, "Hand", &owned),
        went(library, "Graveyard", &of(&[CREATURE, &owned])),
        went(bf, "Hand", &of(&[&owned, &format!(r#"{{"args":{YOU},"kind":"ControlledBy"}}"#)])),
        went(r#""Stack""#, "Exile", &owned),
    ] {
        assert!(counted(&e, n).is_err(), "{e}");
    }
}

/// CR 701.22d, 701.25d: a scry and a surveil are each their own watch, "or" their sum.
#[test]
fn a_scry_or_a_surveil_is_a_watch() {
    let did = |e: &str| format!(r#"{{"Player":{{"event":"{e}","objects":null,"players":{YOU}}}}}"#);
    let n = "Occurrences";
    let one = |e| watch(e, Filter::Any);
    assert_eq!(counted(&did("Surveils"), n), num(one(WatchEdge::Surveilled)));
    let both = format!(r#"{{"AnyOf":[{},{}]}}"#, did("Scries"), did("Surveils"));
    let part = |e| Num::Expr(Box::new(one(e)));
    let sum = Expr::Add(part(WatchEdge::Scried), part(WatchEdge::Surveilled));
    assert_eq!(counted(&both, n), num(sum));
    assert!(counted(&did("Scries"), "TotalAmount").is_err());
}

/// CR 120.3, 608.2h: the damage dealt to one permanent is a number of that permanent, by any source,
/// by a player's or by others of a name; its number of events, another window or a set of permanents
/// refuse.
#[test]
fn damage_dealt_to_a_permanent_is_its_own_sum() {
    let me = r#"{"args":{"kind":"Source"},"kind":"SameObject"}"#;
    let of = |to: &str, sources: &str| {
        damage(YOU)
            .replacen(&format!(r#"{{"Players":{YOU}}}"#), &format!(r#"{{"Objects":{to}}}"#), 1)
            .replacen(r#""sources":{"kind":"Any"}"#, &format!(r#""sources":{sources}"#), 1)
    };
    let dealt = |by, from| Ok(Num::Expr(Box::new(Expr::DealtTo { to: ObjRef::Source, by, from: Box::new(from) })));
    let any = r#"{"kind":"Any"}"#;
    assert_eq!(lower(&of(me, any)), dealt(None, Filter::Any));
    let mine = format!(r#"{{"args":{YOU},"kind":"ControlledBy"}}"#);
    assert_eq!(lower(&of(me, &mine)), dealt(Some(PlayerRef::You), Filter::Any));
    let name = r#"{"args":"Test Card","kind":"Name"}"#;
    let others = format!(r#"{{"args":[{name},{{"args":{me},"kind":"Not"}}],"kind":"AllOf"}}"#);
    let not = Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)));
    let named = Filter::AllOf(vec![Filter::Named("Test Card".into()), not]);
    assert_eq!(lower(&of(me, &others)), dealt(None, named));
    let theirs = format!(r#"{{"args":{OPPONENTS},"kind":"ControlledBy"}}"#);
    let one = of(me, any);
    for wrong in [
        of(me, &theirs),
        of(CREATURE, any),
        of(me, r#"{"kind":"Source"}"#),
        one.replacen("TotalAmount", "Occurrences", 1),
        one.replacen("ThisTurn", "ThisGame", 1),
        one.replacen(r#""kind":"Any","recipients""#, r#""kind":"Combat","recipients""#, 1),
        one.replacen(r#""kind":"Any","recipients""#, r#""kind":"Excess","recipients""#, 1),
    ] {
        assert!(lower(&wrong).is_err(), "{wrong}");
    }
}

/// CR 120.4, 109.5, 608.2h: how many sources of yours dealt damage this turn, and the most one of them
/// dealt, are numbers of your sources; another player's, one kind of recipient or an earlier turn refuse.
#[test]
fn the_sources_of_damage_are_counted_or_the_most_of_one_read() {
    let mine = format!(r#"{{"args":{YOU},"kind":"ControlledBy"}}"#);
    let of = |measure: &str| {
        damage(YOU)
            .replacen(&format!(r#"{{"Players":{YOU}}}"#), r#""Any""#, 1)
            .replacen(r#""sources":{"kind":"Any"}"#, &format!(r#""sources":{mine}"#), 1)
            .replacen(r#""subject":"Recipient""#, r#""subject":"Source""#, 1)
            .replacen("TotalAmount", measure, 1)
    };
    let by = |combat, from, most| Ok(Num::Expr(Box::new(Expr::DealtBy { combat, from: Box::new(from), most })));
    let (number, most) = (of("DistinctSources"), of("MostFromOneSource"));
    assert_eq!(lower(&number), by(false, Filter::Any, false));
    assert_eq!(lower(&most), by(false, Filter::Any, true));
    let creature = format!(r#"{{"args":[{CREATURE},{mine}],"kind":"AllOf"}}"#);
    let combat = number
        .replacen(r#""recipients":"Any""#, r#""recipients":{"Players":{"kind":"All"}}"#, 1)
        .replacen(r#""kind":"Any","recipients""#, r#""kind":"Combat","recipients""#, 1)
        .replacen(&mine, &creature, 1);
    assert_eq!(lower(&combat), by(true, Filter::Type(CardType::Creature), false));
    let one = |from: &str, to: &str| number.replacen(from, to, 1);
    for wrong in [
        one("DistinctSources", "TotalAmount"),
        one("ThisTurn", "ThisGame"),
        one(r#""kind":"Any","recipients""#, r#""kind":"Combat","recipients""#),
        one(&mine, r#"{"kind":"Any"}"#),
        one(&mine, &mine.replace(YOU, OPPONENTS)),
        one(r#""subject":"Source""#, r#""subject":"Recipient""#),
    ] {
        assert!(lower(&wrong).is_err(), "{wrong}");
    }
}

/// CR 601.2i, 202.3, 205.2a: "the spells you've cast this turn", where "you" is said of the spells: their
/// number, total or greatest mana value, or card types. Any other measure, window, caster or player refuses.
#[test]
fn what_the_spells_you_cast_this_turn_come_to_is_read_by_its_measure() {
    let mine = format!(r#"{{"args":{{"by":{YOU},"from":null}},"kind":"Cast"}}"#);
    let of = |measure: &str| {
        format!(
            r#"{{"args":{{"event":{{"Spell":{{"event":"Cast","players":{{"kind":"All"}},"spells":{{"args":[{CREATURE},{mine}],"kind":"AllOf"}}}}}},"measure":{measure},"window":"ThisTurn"}},"kind":"EventHistory"}}"#
        )
    };
    let cast = |edge| Ok(Num::Expr(Box::new(Expr::Watched { edge, filter: Box::new(Filter::Type(CardType::Creature)) })));
    let total = of(r#"{"Property":["ManaValue","Sum"]}"#);
    assert_eq!(lower(&of(r#""Occurrences""#)), cast(WatchEdge::Cast));
    assert_eq!(lower(&total), cast(WatchEdge::CastOf(Together::TotalValue)));
    let greatest = of(r#"{"Property":["ManaValue","Maximum"]}"#);
    assert_eq!(lower(&greatest), cast(WatchEdge::CastOf(Together::GreatestValue)));
    let types = of(r#"{"Distinct":"CardTypes"}"#);
    assert_eq!(lower(&types), cast(WatchEdge::CastOf(Together::CardTypes)));
    let any = total.replacen(&format!("[{CREATURE},{mine}]"), &format!("[{mine}]"), 1);
    assert!(matches!(lower(&any), Ok(Num::Expr(e)) if matches!(&*e, Expr::Watched { filter, .. } if **filter == Filter::Any)));
    for wrong in [
        total.replacen("Sum", "Minimum", 1),
        total.replacen("ManaValue", "Power", 1),
        types.replacen("CardTypes", "Colors", 1),
        total.replacen("ThisTurn", "LastTurn", 1),
        total.replacen(r#""event":"Cast""#, r#""event":"Copied""#, 1),
        total.replacen(r#""players":{"kind":"All"}"#, &format!(r#""players":{OPPONENTS}"#), 1),
        total.replacen(YOU, OPPONENTS, 1),
    ] {
        assert!(lower(&wrong).is_err(), "{wrong}");
    }
}
