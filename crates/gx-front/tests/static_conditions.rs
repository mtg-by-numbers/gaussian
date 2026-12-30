//! The negation of a static's condition (CR 611.3a, 508.1c, 509.1b): "can't
//! attack unless you control ..." lowers to `StaticCond::Not` over the one
//! condition that lowers today, and a negated union of conditions or a negated
//! test of another player keeps the refusal `Condition::Not`.
//! Invented JSON only (no card text, no card names).

gx_alloc::install!();

use gx_front::json;
use gx_front::lower::{ability, statics};
use gx_ir::ability::Ability;
use gx_ir::arith::History;
use gx_ir::filter::{CardType, Filter};
use gx_ir::statics::StaticCond;
use gx_ir::value::Cmp;

/// "This creature can't attack" (CR 508.1c).
const CANT_ATTACK: &str = r#"{"kind":"Rule","args":{"Prohibit":{"Attack":"Any"}}}"#;
/// The affected subject: the ability's own source.
const SCOPE_SELF: &str = r#"{"Objects":{"kind":"One","args":{"kind":"Source"}}}"#;
/// "You": the ability's controller.
const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;

/// A `Not` around `inner`.
fn not(inner: &str) -> String {
    format!(r#"{{"kind":"Not","args":{inner}}}"#)
}

/// A count of the permanents `filter` accepts that you control, at least `n`.
fn you_control(filter: &str, n: i32) -> String {
    format!(
        r#"{{"kind":"Compare","args":{{"left":{{"kind":"CountObjects","args":{{"kind":"Zone","args":{{"scope":{{"Players":{{"zone":"Battlefield","players":{YOU}}}}},"kind":"Permanent","filter":{filter}}}}}}},"test":{{"kind":"Compare","args":{{"comparison":"GreaterOrEqual","value":{{"kind":"Constant","args":{n}}}}}}}}}}}"#
    )
}

/// The one static of a `Conditional` over `condition` whose change is `change`.
fn lower(condition: &str, change: &str) -> Result<gx_ir::statics::StaticAbility, String> {
    let text = format!(
        r#"{{"kind":"WithPresentation","args":{{"ability":{{"kind":"Conditional","args":{{"condition":{condition},"then":[{{"kind":"Static","args":{{"kind":"Ordinary","affected":{SCOPE_SELF},"changes":[{change}]}}}}],"otherwise":[]}}}}}}}}"#
    );
    let v = json::parse(text.as_bytes()).expect("valid json");
    match ability::ability(&v) {
        Ok(Ability::Static(s)) => Ok(s),
        Ok(other) => panic!("expected a static ability, got {other:?}"),
        Err(e) => Err(e),
    }
}

/// The condition `lower` gives, or its refusal.
fn cond(condition: &str, change: &str) -> Result<StaticCond, String> {
    lower(condition, change).map(|s| s.cond.expect("a condition"))
}

const CREATURE: &str = r#"{"kind":"CardType","args":"Creature"}"#;
const ARTIFACT: &str = r#"{"kind":"CardType","args":"Artifact"}"#;
const OTHER: &str = r#"{"kind":"Not","args":{"kind":"SameObject","args":{"kind":"Source"}}}"#;

/// CR 508.1c, 611.3a: "can't attack unless you control three or more
/// creatures" is the restriction under the negated count of one card type.
#[test]
fn not_a_count_of_one_type() {
    let c = not(&you_control(
        &format!(r#"{{"kind":"AllOf","args":[{CREATURE}]}}"#),
        3,
    ));
    assert_eq!(
        cond(&c, CANT_ATTACK),
        Ok(StaticCond::Not(Box::new(StaticCond::ControlsAtLeast(
            CardType::Creature,
            3
        ))))
    );
}

/// CR 611.3a, 109.4: "another artifact" with the source itself an artifact
/// keeps its exclusion inside the negated count.
#[test]
fn not_a_count_that_leaves_the_source_out() {
    let f = format!(r#"{{"kind":"AllOf","args":[{ARTIFACT},{OTHER}]}}"#);
    let c = not(&you_control(&f, 2));
    let got = statics::with_self_types(vec![CardType::Artifact], || cond(&c, CANT_ATTACK));
    match got {
        Ok(StaticCond::Not(inner)) => {
            assert!(matches!(*inner, StaticCond::ControlsWhere { n: 2, .. }));
        }
        other => panic!("expected a negated gate, got {other:?}"),
    }
}

/// CR 611.3a: the power-four reading is the lift it was, not a negation.
#[test]
fn the_power_lift_stays() {
    let f = format!(
        r#"{{"kind":"AllOf","args":[{CREATURE},{OTHER},{{"kind":"Property","args":{{"property":"Power","test":{{"kind":"Compare","args":{{"comparison":"GreaterOrEqual","value":{{"kind":"Constant","args":4}}}}}}}}}}]}}"#
    );
    assert_eq!(
        cond(&not(&you_control(&f, 1)), CANT_ATTACK),
        Ok(StaticCond::NoOtherPower(4))
    );
}

/// A negated life test, one level.
#[test]
fn not_life_at_least() {
    let life = r#"{"kind":"Compare","args":{"left":{"kind":"PlayerNumber","args":{"number":"Life","player":{"kind":"AbilityController"}}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":10}}}}}"#.to_owned();
    assert_eq!(
        cond(&not(&life), CANT_ATTACK),
        Ok(StaticCond::Not(Box::new(StaticCond::LifeAtLeast(10))))
    );
}

/// CR 611.3a: a negation of a negation is the condition, one of a union of conditions is not the
/// union, and one of a test that does not lower keeps the kind refusal.
#[test]
fn the_other_negations() {
    let count = you_control(&format!(r#"{{"kind":"AllOf","args":[{CREATURE}]}}"#), 2);
    let union = format!(r#"{{"kind":"AnyOf","args":[{count},{count}]}}"#);
    let twice = not(&not(&count));
    let opp = r#"{"kind":"ExistsPlayer","args":{"players":{"kind":"Opponents"},"test":{"kind":"Anything"}}}"#;
    let two = || StaticCond::ControlsAtLeast(CardType::Creature, 2);
    let neither = StaticCond::Not(Box::new(StaticCond::Any(vec![two(), two()])));
    let one = StaticCond::Not(Box::new(two()));
    for (inner, want) in [
        (union, Ok(neither)),
        (twice, Ok(one)),
        (opp.to_owned(), Err("Condition::Not".to_owned())),
    ] {
        assert_eq!(cond(&not(&inner), CANT_ATTACK), want, "{inner}");
    }
}

/// A `Compare` of `left` with a constant.
fn compare(left: &str, comparison: &str, n: i32) -> String {
    format!(
        r#"{{"kind":"Compare","args":{{"left":{left},"test":{{"kind":"Compare","args":{{"comparison":"{comparison}","value":{{"kind":"Constant","args":{n}}}}}}}}}}}"#
    )
}

/// A count of the cards `filter` accepts in the controller's `zone`.
fn cards_in(zone: &str, filter: &str) -> String {
    format!(
        r#"{{"kind":"CountObjects","args":{{"kind":"Zone","args":{{"scope":{{"Players":{{"zone":"{zone}","players":{YOU}}}}},"kind":"Card","filter":{filter}}}}}}}"#
    )
}

/// The different values of `property` among the cards in the controller's graveyard.
fn yard_distinct(property: &str, filter: &str) -> String {
    format!(
        r#"{{"kind":"CountDistinct","args":{{"objects":{{"kind":"Zone","args":{{"scope":{{"Players":{{"zone":"Graveyard","players":{YOU}}}}},"kind":"Card","filter":{filter}}}}},"property":"{property}"}}}}"#
    )
}

const ANY: &str = r#"{"kind":"Any"}"#;
/// A pump of `+1/+1`, so the tests read the gate of a static that is not a restriction.
const PUMP: &str = r#"{"kind":"Pump","args":{"power":{"kind":"Constant","args":1},"toughness":{"kind":"Constant","args":1}}}"#;

/// CR 205.2a, 709.4, 611.3a: "four or more card types among cards in your
/// graveyard" (Oracle id 08adacab-96c3-4532-8ab3-0c8064fa4150).
#[test]
fn four_card_types_in_your_graveyard() {
    let c = compare(&yard_distinct("CardTypes", ANY), "GreaterOrEqual", 4);
    assert_eq!(cond(&c, PUMP), Ok(StaticCond::YardTypesAtLeast(4)));
}

/// Another property or a narrowed graveyard keeps its refusal.
#[test]
fn card_types_in_another_set_stay_refused() {
    let c = compare(&yard_distinct("Colors", ANY), "GreaterOrEqual", 2);
    assert_eq!(cond(&c, PUMP), Err("Condition::Compare".to_owned()));
    let narrowed = compare(&yard_distinct("CardTypes", CREATURE), "GreaterOrEqual", 4);
    assert_eq!(
        cond(&narrowed, PUMP),
        Err("shape:static card types".to_owned())
    );
}

/// CR 121.2, 500.4: "you have drawn two or more cards this turn" is the seat's draw tally.
#[test]
fn two_cards_drawn_this_turn() {
    let draws = format!(
        r#"{{"kind":"EventHistory","args":{{"event":{{"Player":{{"event":"Draws","objects":null,"players":{YOU}}}}},"measure":"Occurrences","window":"ThisTurn"}}}}"#
    );
    let c = compare(&draws, "GreaterOrEqual", 2);
    assert_eq!(
        cond(&c, PUMP),
        Ok(StaticCond::TurnHistory(History::Draws, 2))
    );
}

/// CR 402.1, 611.3a: "no cards in hand" and "at most one card in hand" are the
/// negation of the hand at least one and at least two.
#[test]
fn at_most_so_many_cards_in_hand() {
    let hand = cards_in("Hand", ANY);
    let want = |k| Ok(StaticCond::Not(Box::new(StaticCond::HandAtLeast(k))));
    assert_eq!(cond(&compare(&hand, "Equal", 0), PUMP), want(1));
    assert_eq!(cond(&compare(&hand, "LessOrEqual", 1), PUMP), want(2));
    assert_eq!(
        cond(&compare(&hand, "GreaterOrEqual", 3), PUMP),
        Ok(StaticCond::HandAtLeast(3))
    );
    // Another seat's hand stays refused.
    let theirs = hand.replace(YOU, r#"{"kind":"Opponents"}"#);
    assert!(cond(&compare(&theirs, "LessOrEqual", 1), PUMP).is_err());
}

/// CR 105.1, 611.3a: the most common colour among all permanents, or tied for it; without the tie, and among
/// the permanents of one player, it refuses.
#[test]
fn a_colour_that_is_the_most_common_among_all_permanents() {
    let most = |tied: bool, filter: &str| {
        format!(
            r#"{{"kind":"MostCommonColor","args":{{"color":{{"kind":"Vocabulary","args":{{"family":"Color","form":"Green"}}}},"objects":{{"kind":"Zone","args":{{"kind":"Permanent","scope":{{"Shared":"Battlefield"}},"filter":{filter}}}}},"tied":{tied}}}}}"#
        )
    };
    let any = r#"{"kind":"Any"}"#;
    let yours = r#"{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}"#;
    let green = StaticCond::MostCommonColour(gx_ir::filter::Colour::G);
    assert_eq!(cond(&most(true, any), PUMP), Ok(green));
    assert!(cond(&most(false, any), PUMP).is_err());
    assert!(cond(&most(true, yours), PUMP).is_err());
}

/// CR 105.2, 611.3a: a colour that as many of a set have as there are in it; shared by two of them, or by at
/// least so many, it refuses.
#[test]
fn a_colour_that_all_permanents_of_a_set_share() {
    let set = |f: &str| {
        format!(
            r#"{{"kind":"Zone","args":{{"kind":"Permanent","scope":{{"Shared":"Battlefield"}},"filter":{{"kind":"{f}"}}}}}}"#
        )
    };
    let all = |amount: &str, objects: &str, is: &str| {
        format!(
            r#"{{"kind":"SubsetMeets","args":{{"amount":{amount},"comparison":"{is}","constraints":[{{"CommonProperty":"Colors"}}],"objects":{objects}}}}}"#
        )
    };
    let count = format!(r#"{{"kind":"CountObjects","args":{}}}"#, set("Any"));
    let every = StaticCond::ShareColour(Box::new(Filter::Any));
    assert_eq!(cond(&all(&count, &set("Any"), "Equal"), PUMP), Ok(every));
    let two = r#"{"kind":"Constant","args":2}"#;
    assert!(cond(&all(two, &set("Any"), "Equal"), PUMP).is_err());
    assert!(cond(&all(&count, &set("Any"), "GreaterOrEqual"), PUMP).is_err());
}

/// CR 700.5, 611.3a: "devotion less than five" is the negation of at least five,
/// over the named colours; another seat's permanents refuse.
#[test]
fn devotion_less_than_a_number() {
    let count = |who: &str| {
        format!(
            r#"{{"kind":"CountManaSymbols","args":{{"colors":["White","Green"],"objects":{{"kind":"Zone","args":{{"kind":"Permanent","scope":{{"Shared":"Battlefield"}},"filter":{{"kind":"ControlledBy","args":{{"kind":"One","args":{{"kind":"{who}"}}}}}}}}}}}}}}"#
        )
    };
    let mine = count("AbilityController");
    assert_eq!(
        cond(&compare(&mine, "Less", 5), PUMP),
        Ok(StaticCond::Not(Box::new(StaticCond::DevotionAtLeast(
            0b1_0001, 5
        ))))
    );
    assert_eq!(
        cond(&compare(&mine, "GreaterOrEqual", 7), PUMP),
        Ok(StaticCond::DevotionAtLeast(0b1_0001, 7))
    );
    assert!(cond(&compare(&count("ActivePlayer"), "Less", 5), PUMP).is_err());
    // A bound the flag cannot hold refuses.
    assert!(cond(&compare(&mine, "Less", 128), PUMP).is_err());
}

/// CR 119.1, 611.3a: "at most five life" is the negation of at least six life.
#[test]
fn at_most_so_much_life() {
    let life =
        r#"{"kind":"PlayerNumber","args":{"number":"Life","player":{"kind":"AbilityController"}}}"#;
    assert_eq!(
        cond(&compare(life, "LessOrEqual", 5), PUMP),
        Ok(StaticCond::Not(Box::new(StaticCond::LifeAtLeast(6))))
    );
    // A bound the flag cannot hold refuses.
    assert!(cond(&compare(life, "LessOrEqual", 127), PUMP).is_err());
}

/// CR 611.3a: an `otherwise` branch whose condition already lowers to
/// `StaticCond::Not(inner)` collapses `Not(Not(inner))` back to `inner`.
#[test]
fn otherwise_collapses_double_negation() {
    let no_hand = compare(&cards_in("Hand", ANY), "Equal", 0);
    let item = format!(
        r#"{{"kind":"Static","args":{{"kind":"Ordinary","affected":{SCOPE_SELF},"changes":[{PUMP}]}}}}"#
    );
    let text = format!(
        r#"{{"kind":"Conditional","args":{{"condition":{no_hand},"then":[{item}],"otherwise":[{item}]}}}}"#
    );
    let v = json::parse(text.as_bytes()).expect("valid json");
    let list = statics::conditional_list(&v)
        .expect("splits")
        .expect("lowers");
    let [Ability::Static(a), Ability::Static(b)] = list.as_slice() else {
        panic!("expected two statics, got {list:?}");
    };
    assert_eq!(
        a.cond,
        Some(StaticCond::Not(Box::new(StaticCond::HandAtLeast(1))))
    );
    assert_eq!(b.cond, Some(StaticCond::HandAtLeast(1)));
}

/// A `Compare` of `left`, at least `n`.
fn least(left: &str, n: i32) -> String {
    format!(
        r#"{{"kind":"Compare","args":{{"left":{left},"test":{{"kind":"Compare","args":{{"comparison":"GreaterOrEqual","value":{{"kind":"Constant","args":{n}}}}}}}}}}}"#
    )
}

/// The cards in exile that `filter` accepts, whoever owns them.
fn in_exile(filter: &str) -> String {
    format!(
        r#"{{"kind":"Zone","args":{{"scope":{{"Shared":"Exile"}},"kind":"Card","filter":{filter}}}}}"#
    )
}

/// CR 406.1, 611.3a: "unless there are seven or more cards in exile" counts every card there, and a kind of
/// card is counted by its filter.
#[test]
fn the_cards_in_exile_are_counted_for_every_player() {
    let count = |f: &str| format!(r#"{{"kind":"CountObjects","args":{}}}"#, in_exile(f));
    let any = not(&least(&count(r#"{"kind":"Any"}"#), 7));
    let want = StaticCond::Not(Box::new(StaticCond::ExileAtLeast {
        filter: Box::new(Filter::Any),
        n: 7,
    }));
    assert_eq!(cond(&any, CANT_ATTACK), Ok(want));
    let kind = cond(&not(&least(&count(CREATURE), 7)), CANT_ATTACK);
    let of = StaticCond::ExileAtLeast {
        filter: Box::new(Filter::Type(CardType::Creature)),
        n: 7,
    };
    assert_eq!(kind, Ok(StaticCond::Not(Box::new(of))));
}

/// CR 607.2a, 401.3, 611.3a: three cards exiled with the source are counted by their link, and "no cards in your
/// library" is the negation of one card there. A kind of card in a library is known to nobody and refused.
#[test]
fn the_linked_cards_and_a_library_are_counted() {
    let count = |set: &str| format!(r#"{{"kind":"CountObjects","args":{set}}}"#);
    let with = in_exile(r#"{"kind":"ExiledWith","args":{"kind":"Source"}}"#);
    let three = cond(&least(&count(&with), 3), CANT_ATTACK);
    assert!(matches!(three, Ok(StaticCond::LinkedAtLeast { n: 3, .. })), "{three:?}");
    let library = |f: &str| {
        count(&format!(
            r#"{{"kind":"Zone","args":{{"scope":{{"Players":{{"zone":"Library","players":{{"kind":"One","args":{{"kind":"AbilityController"}}}}}}}},"kind":"Card","filter":{f}}}}}"#
        ))
    };
    let none = not(&least(&library(r#"{"kind":"Any"}"#), 1));
    let want = StaticCond::Not(Box::new(StaticCond::LibraryAtLeast(1)));
    assert_eq!(cond(&none, CANT_ATTACK), Ok(want));
    assert!(cond(&least(&library(CREATURE), 1), CANT_ATTACK).is_err());
}

/// CR 607.2a, 205.2a: "four or more card types among cards exiled with this creature"; of all the cards in
/// exile, or of the names of those, the refusal stays.
#[test]
fn the_card_types_of_the_linked_cards_are_counted() {
    let types = |f: &str, p: &str| {
        let of = in_exile(f);
        format!(r#"{{"kind":"CountDistinct","args":{{"objects":{of},"property":"{p}"}}}}"#)
    };
    let with = r#"{"kind":"ExiledWith","args":{"kind":"Source"}}"#;
    let got = cond(&least(&types(with, "CardTypes"), 4), CANT_ATTACK);
    assert!(
        matches!(got, Ok(StaticCond::LinkedTypes { n: 4, .. })),
        "{got:?}"
    );
    for (f, p) in [(r#"{"kind":"Any"}"#, "CardTypes"), (with, "Names")] {
        assert!(
            cond(&least(&types(f, p), 4), CANT_ATTACK).is_err(),
            "{f} {p}"
        );
    }
}

/// CR 208.1, 303.4: "its toughness is greater than its power" compares the two sizes of one object, the
/// host; its toughness with the source's power is another test.
#[test]
fn the_sizes_of_the_host_are_compared_with_each_other() {
    const HOST: &str = r#"{"kind":"AttachedTo","args":{"kind":"Source"}}"#;
    let than = |of: &str| {
        format!(
            r#"{{"kind":"ObjectMatches","args":{{"object":{HOST},"filter":{{"kind":"Property","args":{{"property":"Toughness","test":{{"kind":"Compare","args":{{"comparison":"Greater","value":{{"kind":"ObjectProperty","args":{{"object":{of},"property":"Power","information":"CurrentOrLastKnown"}}}}}}}}}}}}}}}}"#
        )
    };
    let below = Filter::PowerVsToughness(Cmp::Lt);
    let want = StaticCond::HostMatches(Box::new(below));
    assert_eq!(cond(&than(HOST), CANT_ATTACK), Ok(want.clone()));
    assert_ne!(cond(&than(r#"{"kind":"Source"}"#), CANT_ATTACK), Ok(want));
}
