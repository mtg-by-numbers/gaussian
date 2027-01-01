//! The player-rule family (`gx_front::lower::player_rule`): a static whose
//! subject is its controller lowers to the four player rules of CR 402.2,
//! 305.2, 601.3e and 702.11c, and to nothing else. The samples are written by
//! hand in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::change::Change;
use gx_front::ir::filter::{
    CardType, Filter as IrFilter, PlayerRef, PlayerSet, Relation, Zone as IrZone,
};
use gx_front::ir::rule::{Activated, Loyalty, Rule};
use gx_front::ir::statics::Scope;
use gx_front::json::{Value, parse};
use gx_front::lower::{player_rule};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// The arguments of a player-subject static: the subject, then its changes.
fn statics(affected: &str, changes: &[&str]) -> Value {
    json(&format!(
        r#"{{"kind":"Ordinary","affected":{affected},"changes":[{}]}}"#,
        changes.join(",")
    ))
}

/// "You", the static's controller.
const YOU: &str = r#"{"Players":{"kind":"One","args":{"kind":"AbilityController"}}}"#;

/// "Your opponents".
const OPPONENTS: &str = r#"{"Players":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}}"#;

fn player_rule_change(rule: &str) -> String {
    format!(r#"{{"kind":"PlayerRule","args":{rule}}}"#)
}

fn lower(v: &Value) -> Result<Ability, String> {
    match player_rule::ability(v) {
        Some(r) => r,
        None => panic!("the family does not claim {v:?}"),
    }
}

/// The one static's changes, and its subject.
fn lowered(v: &Value) -> (Scope, Vec<Change>) {
    match lower(v) {
        Ok(Ability::Static(s)) => (s.scope, s.changes),
        other => panic!("not a static: {other:?}"),
    }
}

fn changes(v: &Value) -> Vec<Change> {
    lowered(v).1
}

fn refused(v: &Value) -> String {
    lower(v).err().unwrap_or_default()
}

fn seat_rule(rule: Rule) -> Change {
    Change::Rule(Box::new(rule))
}

/// CR 402.2: "you have no maximum hand size".
#[test]
fn unlimited_hand_size_lowers_to_the_seat() {
    let v = statics(YOU, &[&player_rule_change(r#"{"HandSize":"Unlimited"}"#)]);
    let (scope, changes) = lowered(&v);
    assert_eq!(scope, Scope::Players(PlayerSet::One(PlayerRef::You)));
    assert_eq!(changes, vec![seat_rule(Rule::NoMaxHandSize)]);
}

/// CR 305.2: one more land each turn.
#[test]
fn an_additional_land_lowers_to_its_count() {
    let v = statics(
        YOU,
        &[&player_rule_change(
            r#"{"AdditionalLandPlays":{"Exactly":{"kind":"Constant","args":2}}}"#,
        )],
    );
    assert_eq!(changes(&v), vec![seat_rule(Rule::ExtraLands(2))]);
}

/// CR 601.3e, 702.8a: "you may cast creature spells as though they had flash"
/// carries the spell filter the timing test reads.
#[test]
fn a_flash_grant_carries_its_spell_filter() {
    let v = statics(
        YOU,
        &[&player_rule_change(
            r#"{"SpellTiming":{"spells":{"kind":"CardType","args":"Creature"},"timing":"Flash"}}"#,
        )],
    );
    match changes(&v).as_slice() {
        [Change::FlashFor(f)] => assert_eq!(
            **f,
            IrFilter::Type(gx_front::ir::filter::CardType::Creature)
        ),
        other => panic!("not a flash grant: {other:?}"),
    }
}

/// CR 702.11c: "you have hexproof".
#[test]
fn player_hexproof_lowers_to_the_seat() {
    let v = statics(
        YOU,
        &[&player_rule_change(r#"{"GrantKeyword":"Hexproof"}"#)],
    );
    assert_eq!(changes(&v), vec![seat_rule(Rule::Hexproof)]);
}

/// Two rules on one static word are two rules.
#[test]
fn a_static_may_carry_several_rules() {
    let v = statics(
        YOU,
        &[
            &player_rule_change(r#"{"HandSize":"Unlimited"}"#),
            &player_rule_change(r#"{"GrantKeyword":"Hexproof"}"#),
        ],
    );
    assert_eq!(
        changes(&v),
        vec![seat_rule(Rule::NoMaxHandSize), seat_rule(Rule::Hexproof)]
    );
}

/// CR 402.2, 613.11: a hand size that is set keeps its number.
#[test]
fn a_hand_size_that_is_set_keeps_its_number() {
    let v = statics(
        YOU,
        &[&player_rule_change(
            r#"{"HandSize":{"Set":{"kind":"Constant","args":20}}}"#,
        )],
    );
    let twenty = Rule::HandSizeIs(gx_ir::value::Value::Fixed(20));
    assert_eq!(changes(&v), vec![seat_rule(twenty)]);
}

/// CR 402.2: a hand size reduced by a number is a change of it; zero is none.
#[test]
fn a_changed_hand_size_lowers_to_its_number() {
    let by = |n: i32| {
        let c = format!(r#"{{"HandSize":{{"Adjust":{{"kind":"Constant","args":{n}}}}}}}"#);
        statics(OPPONENTS, &[&player_rule_change(&c)])
    };
    assert_eq!(changes(&by(-2)), vec![seat_rule(Rule::HandSizeBy(-2))]);
    assert_eq!(refused(&by(0)), "shape:hand size");
    assert_eq!(refused(&by(300)), "shape:hand size");
}

/// CR 614.1, 120.3a: the least life damage leaves you with is a number.
#[test]
fn a_life_floor_is_a_constant() {
    let of = |n: &str| {
        let c = format!(r#"{{"DamageLifeFloor":{n}}}"#);
        statics(YOU, &[&player_rule_change(&c)])
    };
    let seven = of(r#"{"kind":"Constant","args":7}"#);
    assert_eq!(changes(&seven), vec![seat_rule(Rule::DamageFloor(7))]);
    assert_eq!(refused(&of(r#"{"kind":"Constant","args":300}"#)), "shape:life floor");
}

/// What the rules change for a player: unspent mana (CR 106.4), damage (CR 120.3a), radiation (CR 122.1i), a
/// surveil (CR 701.25b), a vote (CR 701.38d). A surveil bonus of 0 is none.
#[test]
fn what_a_rule_changes_for_its_player_is_one_rule_each() {
    use gx_front::ir::filter::Colour;
    let of = |rule: &str| statics(YOU, &[&player_rule_change(rule)]);
    let bonus = |n: u32| of(&format!(r#"{{"SurveilBonus":{{"kind":"Constant","args":{n}}}}}"#));
    for (v, rule) in [
        (of(r#"{"UnspentManaBecomes":null}"#), Rule::ManaBecomes(None)),
        (of(r#"{"UnspentManaBecomes":"Black"}"#), Rule::ManaBecomes(Some(Colour::B))),
        (of(r#""DamageDoesNotCauseLifeLoss""#), Rule::DamageFloor(0)),
        (of(r#"{"Unique":"RadiationGainsLife"}"#), Rule::RadiationGainsLife),
        (bonus(2), Rule::SurveilMore(2)),
        (of(r#"{"AdditionalVote":{"optional":true}}"#), Rule::AdditionalVote(true)),
        (of(r#"{"AdditionalVote":{"optional":false}}"#), Rule::AdditionalVote(false)),
        (of(r#"{"Prohibit":"SearchLibraries"}"#), Rule::CantSearch),
        (of(r#"{"Prohibit":"BecomeMonarch"}"#), Rule::CantBecomeMonarch),
    ] {
        assert_eq!(changes(&v), vec![seat_rule(rule)]);
    }
    assert_eq!(refused(&bonus(0)), "shape:surveil bonus");
    assert_eq!(refused(&of(r#"{"AdditionalVote":{"optional":null}}"#)), "shape:additional vote");
}

/// CR 106.4, 119.3: a player loses life for the mana they lose; another number, another effect or other mana refuses.
#[test]
fn a_rule_has_lost_mana_cost_life() {
    let of = |mana: &str, what: &str, n: &str| {
        let c = format!(
            r#"{{"AsManaEmpties":{{"mana":{{"kind":"Vocabulary","args":{{"family":"UnspentMana","form":"{mana}"}}}},"then":{{"kind":"List","args":[{{"kind":"Program","args":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"{what}","args":{{"amount":{{"kind":"Game","args":"{n}"}},"players":{{"kind":"One","args":{{"kind":"Prior","args":"That"}}}}}}}},"result":1}}}}]}}}}]}}}}}}"#
        );
        statics(YOU, &[&player_rule_change(&c)])
    };
    let good = of("AnyUnspentMana", "LoseLife", "ManaLostThisWay");
    assert_eq!(changes(&good), vec![seat_rule(Rule::ManaCostsLife)]);
    for (mana, what, n) in [
        ("SomeUnspentMana", "LoseLife", "ManaLostThisWay"),
        ("AnyUnspentMana", "GainLife", "ManaLostThisWay"),
        ("AnyUnspentMana", "LoseLife", "DamageDealtThisWay"),
    ] {
        assert_eq!(refused(&of(mana, what, n)), "shape:as unspent mana is lost");
    }
}

/// CR 121.2, 701.20a: the first card drawn in each turn, or in each turn of the player alone, is revealed, or may
/// be; turns of anybody else refuse.
#[test]
fn a_rule_reveals_the_first_card_of_every_turn_or_of_ones_own() {
    let of = |turns: &str, may: bool| {
        let c = format!(r#"{{"RevealDraws":{{"first_during":{turns},"optional":{may}}}}}"#);
        statics(YOU, &[&player_rule_change(&c)])
    };
    let one = |who: &str| format!(r#"{{"kind":"{who}","args":{{"kind":"AbilityController"}}}}"#);
    let all = r#"{"kind":"All"}"#.to_string();
    for (turns, own_turn) in [(all, false), (one("One"), true)] {
        for may in [false, true] {
            let rule = Rule::RevealFirstDraw { own_turn, may };
            assert_eq!(changes(&of(&turns, may)), vec![seat_rule(rule)]);
        }
    }
    assert_eq!(refused(&of(&one("OpponentsOf"), false)), "shape:whose turns a drawn card is revealed in");
}

/// CR 508.1d: a player attacks with at least one creature; another number or other creatures refuse.
#[test]
fn a_rule_has_a_player_attack_with_one_creature() {
    let of = |n: u8, who: &str, whom: &str| {
        let c = format!(
            r#"{{"MustAttack":{{"attackers":{{"kind":"CardType","args":"{who}"}},"count":["GreaterOrEqual",{{"kind":"Constant","args":{n}}}],"defenders":{whom}}}}}"#
        );
        statics(YOU, &[&player_rule_change(&c)])
    };
    let mine = r#"{"PlayersAndPlaneswalkers":{"kind":"One","args":{"kind":"AbilityController"}}}"#;
    for (whom, you) in [(r#""Any""#, false), (mine, true)] {
        let rule = Rule::AttacksWithOne { you };
        assert_eq!(changes(&of(1, "Creature", whom)), vec![seat_rule(rule)]);
        assert_eq!(refused(&of(2, "Creature", whom)), "shape:who must attack");
        assert_eq!(refused(&of(1, "Artifact", whom)), "shape:who must attack");
    }
}

/// CR 502.3: "can't untap more than one land" is a number and what it counts.
#[test]
fn an_untap_limit_is_a_constant_of_some_permanents() {
    let of = |n: u32| {
        let c = format!(
            r#"{{"UntapLimit":{{"amount":{{"kind":"Constant","args":{n}}},"permanents":{{"kind":"CardType","args":"Land"}}}}}}"#
        );
        statics(OPPONENTS, &[&player_rule_change(&c)])
    };
    let lands = IrFilter::Type(CardType::Land);
    assert_eq!(changes(&of(1)), vec![seat_rule(Rule::UntapLimit(1, lands))]);
    assert_eq!(refused(&of(300)), "shape:untap limit");
}

/// CR 614.17, 701.21a: "you can't sacrifice [permanents]" is a rule over those you control; a ban on paying some
/// costs alone with them refuses.
#[test]
fn a_ban_on_sacrifices_is_over_what_the_player_controls() {
    use gx_front::ir::filter::{ObjSet, Relation, Zone};
    use gx_front::ir::rule::Happening;
    let ban = |who: &str, paying: &str| {
        let c = format!(
            r#"{{"Prohibit":{{"Sacrifice":{{"objects":{{"kind":"CardType","args":"Land"}},"paying":{paying}}}}}}}"#
        );
        statics(who, &[&player_rule_change(&c)])
    };
    let (scope, rules) = lowered(&ban(YOU, "null"));
    assert_eq!(rules, vec![seat_rule(Rule::CantHappen(Happening::Sacrificed))]);
    let yours = [
        IrFilter::Controller(Relation::You),
        IrFilter::Type(CardType::Land),
    ];
    let lands = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: IrFilter::AllOf(yours.to_vec()),
    };
    assert_eq!(scope, Scope::Objects(lands));
    let theirs = lowered(&ban(OPPONENTS, "null")).0;
    let Scope::Objects(ObjSet::Zone { filter, .. }) = theirs else {
        panic!("{theirs:?}")
    };
    let of = [
        IrFilter::Controller(Relation::Opponent),
        IrFilter::Type(CardType::Land),
    ];
    assert_eq!(filter, IrFilter::AllOf(of.to_vec()));
    assert_eq!(refused(&ban(YOU, r#""Mana""#)), "shape:sacrifice ban on a cost");
    // CR 509.1b: the creatures a player can't block with can't block.
    let block = r#"{"Prohibit":{"BlockWith":{"kind":"CardType","args":"Artifact"}}}"#;
    let v = statics(OPPONENTS, &[&player_rule_change(block)]);
    assert_eq!(changes(&v), vec![seat_rule(Rule::CantBlock)]);
}

/// CR 305.2, 101.2: "can't play lands" is any land from anywhere; a ban from one zone refuses.
#[test]
fn a_ban_on_land_plays_is_of_any_land_from_anywhere() {
    let ban = |from: &str| {
        let c = format!(r#"{{"Prohibit":{{"PlayLand":{{"filter":"Any","from":{from}}}}}}}"#);
        statics(YOU, &[&player_rule_change(&c)])
    };
    assert_eq!(changes(&ban("null")), vec![seat_rule(Rule::CantPlayLands)]);
    assert_eq!(refused(&ban(r#"["Graveyard"]"#)), "shape:land ban");
}

/// CR 609.4, 702.11c: "your opponents can be the targets ... as though they didn't have hexproof" is a rule of
/// yours; shroud, the spells of everybody, and a rule about other players refuse.
#[test]
fn hexproof_passed_over_is_a_rule_of_whoever_targets() {
    let of = |keyword: &str, sources: &str| {
        player_rule_change(&format!(
            r#"{{"TargetableDespite":{{"keyword":"{keyword}","sources":{sources}}}}}"#
        ))
    };
    let you = r#"{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}"#;
    let foes = r#"{"Players":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}}"#;
    let rule = of("Hexproof", you);
    assert_eq!(changes(&statics(foes, &[&rule])), vec![seat_rule(Rule::DespiteHexproof)]);
    assert_eq!(refused(&statics(YOU, &[&rule])), "shape:player rule players");
    for other in [of("Shroud", you), of("Hexproof", r#"{"kind":"Any"}"#)] {
        assert_eq!(refused(&statics(foes, &[&other])), "RuleChange::TargetableDespite");
    }
}

/// CR 602.5, 605.1a, 606.1: a ban on activating is of all but mana abilities, of loyalty abilities, of
/// cycling or of every ability; one that asks for `{T}` in the cost refuses.
#[test]
fn a_ban_on_activating_says_whether_it_stops_mana_abilities() {
    let ban = |which: &str| {
        let c = format!(r#"{{"Prohibit":{{"Activate":{which}}}}}"#);
        statics(YOU, &[&player_rule_change(&c)])
    };
    let any = |of| vec![seat_rule(Rule::CantActivateSome(of, IrFilter::Any))];
    assert_eq!(changes(&ban(r#"{"Not":"Mana"}"#)), any(Activated::NotMana));
    assert_eq!(changes(&ban(r#"{"Is":"Loyalty"}"#)), any(Activated::Loyalty));
    assert_eq!(changes(&ban(r#""Cycling""#)), any(Activated::Cycling));
    let lands = r#"{"Of":{"kind":"CardType","args":"Land"}}"#;
    let of = changes(&ban(&format!(r#"{{"All":[{lands},{{"Not":"Mana"}}]}}"#)));
    let lands_only = Rule::CantActivateSome(Activated::NotMana, IrFilter::Type(CardType::Land));
    assert_eq!(of, vec![seat_rule(lands_only)]);
    let every = Rule::CantActivateSome(Activated::Every, IrFilter::Type(CardType::Land));
    assert_eq!(changes(&ban(lands)), vec![seat_rule(every)]);
    assert_eq!(refused(&ban(r#"{"Not":{"Is":"Loyalty"}}"#)), "shape:activation ban");
}

/// A land-play count that is not a positive constant is no rule.
#[test]
fn another_land_play_count_refuses() {
    let v = statics(
        YOU,
        &[&player_rule_change(r#"{"AdditionalLandPlays":"Any"}"#)],
    );
    assert_eq!(refused(&v), "shape:additional land plays");
}

/// A timing other than flash is not this family's (CR 601.3e).
#[test]
fn another_timing_refuses() {
    let v = statics(
        YOU,
        &[&player_rule_change(
            r#"{"SpellTiming":{"spells":{"kind":"Any"},"timing":"Sorcery"}}"#,
        )],
    );
    assert_eq!(refused(&v), "shape:spell timing");
}

/// A keyword granted to a seat other than hexproof has no reader.
#[test]
fn another_player_keyword_refuses() {
    let v = statics(
        YOU,
        &[&player_rule_change(r#"{"GrantKeyword":"Protection"}"#)],
    );
    assert_eq!(refused(&v), "shape:player keyword");
}

/// CR 109.5, 102.3: a rule names its players, you, your opponents or every player; the engine tells
/// no other player from these.
#[test]
fn a_rule_keeps_the_players_it_names() {
    let change = player_rule_change(r#"{"HandSize":"Unlimited"}"#);
    let of = |who: &str| statics(who, &[&change]);
    let foes = PlayerSet::Opponents(PlayerRef::You);
    assert_eq!(lowered(&of(OPPONENTS)).0, Scope::Players(foes));
    let all = lowered(&of(r#"{"Players":{"kind":"All"}}"#)).0;
    assert_eq!(all, Scope::Players(PlayerSet::All));
    let active = r#"{"Players":{"kind":"One","args":{"kind":"ActivePlayer"}}}"#;
    assert_eq!(refused(&of(active)), "shape:player rule players");
}

/// A player rule the family does not lower keeps today's refusal
/// (`super::statics`), so the family never claims the static.
#[test]
fn an_unread_player_rule_is_not_claimed() {
    let v = statics(
        YOU,
        &[&player_rule_change(
            r#"{"Prohibit":{"CastSpell":{"filter":{"kind":"Any"},"from":null}}}"#,
        )],
    );
    assert!(player_rule::ability(&v).is_none());
}

/// A static with no change is no rule at all.
#[test]
fn a_static_with_no_change_is_not_claimed() {
    let v = statics(YOU, &[]);
    assert!(player_rule::ability(&v).is_none());
}

/// CR 121.2b: "can't draw more than one card each turn" is a limit on the players' own draws; one of
/// no card, of a number that isn't printed or on another act refuses.
#[test]
fn a_limit_of_draws_a_turn_keeps_its_number() {
    let of = |who: &str, action: &str, amount: &str| {
        let rule = player_rule_change(&format!(
            r#"{{"LimitPerTurn":{{"action":{action},"amount":{amount}}}}}"#
        ));
        gx_front::lower::statics::ability(&statics(who, &[&rule]))
    };
    let limit = |action: &str, amount: &str| of(OPPONENTS, action, amount);
    let one = r#"{"kind":"Constant","args":1}"#;
    let got = format!("{:?}", limit(r#""Draw""#, one));
    assert!(got.contains("NoDraws(1)"), "{got}");
    let all = r#"{"Players":{"kind":"All"}}"#;
    assert!(of(all, r#""Draw""#, one).is_ok());
    for (action, amount) in [
        (r#""Draw""#, r#"{"kind":"Constant","args":0}"#),
        (r#""Draw""#, r#"{"kind":"EventAmount"}"#),
        (r#""GainLife""#, one),
    ] {
        assert!(limit(action, amount).is_err(), "{action} {amount}");
    }
}

/// CR 101.2, 119.7, 121.3: "players can't draw cards" and "can't gain life", every change a bare
/// ban; a limit beside the action, or a change that is no ban, refuses.
#[test]
fn players_cannot_gain_life_or_draw() {
    let cant = |action: &str| format!(r#"{{"kind":"PlayerRule","args":{{"Prohibit":{action}}}}}"#);
    let (draw, gain) = (cant(r#""Draw""#), cant(r#""GainLife""#));
    let all = r#"{"Players":{"kind":"All"}}"#;
    assert!(gx_front::lower::statics::ability(&statics(all, &[&draw, &gain])).is_ok());
    assert!(gx_front::lower::statics::ability(&statics(all, &[&gain])).is_ok());
    let limited = cant(r#"{"Draw":{"over":1}}"#);
    assert!(gx_front::lower::statics::ability(&statics(all, &[&limited])).is_err());
    let control = r#"{"kind":"SetController"}"#;
    assert!(gx_front::lower::statics::ability(&statics(all, &[&draw, control])).is_err());
}

/// CR 118.9, 601.2b: a cost paid rather than the mana cost of the spells named: nothing, the parts of an
/// alternative cost, or life for the spell's mana value; how often and in whose turns stay beside it, and a term
/// that is no such thing refuses.
#[test]
fn a_cost_instead_keeps_its_cost_its_spells_and_its_terms() {
    use gx_front::ir::change::GivenCost;
    use gx_front::ir::cost::CostPart;
    let of = |modifier: &str| {
        let rule = player_rule_change(&format!(
            r#"{{"SpellCost":{{"modifier":{modifier},"spells":{{"kind":"CardType","args":"Enchantment"}}}}}}"#
        ));
        statics(YOU, &[&rule])
    };
    let got = |modifier: &str| match changes(&of(modifier)).as_slice() {
        [
            Change::CostInstead {
                cost,
                spells,
                once,
                your_turn,
                first: false,
            },
        ] => {
            assert_eq!(**spells, IrFilter::Type(CardType::Enchantment));
            (cost.clone(), *once, *your_turn)
        }
        other => panic!("not one cost: {other:?}"),
    };
    let life = |of: &str, what: &str| {
        format!(
            r#"{{"Alternate":{{"kind":"Cost","args":{{"parts":[{{"Life":{{"kind":"ObjectProperty","args":{{"information":"CurrentOrLastKnown","object":{{"kind":"{of}"}},"property":"{what}"}}}}}}]}}}}}}"#
        )
    };
    let turn = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
    let during = |cost: &str, during: &str, limit: &str| {
        format!(r#"{{"AlternateDuring":{{"cost":{cost},"during":{during},"limit":{limit}}}}}"#)
    };
    let value = life("Scoped", "ManaValue");
    assert_eq!(
        got(&during(&value, turn, r#"{"EachTurn":1}"#)),
        (GivenCost::LifeOfManaValue, true, true)
    );
    let (cost, once, your_turn) = got(r#"{"Alternate":{"cost":"Free"}}"#);
    assert!(matches!(cost, GivenCost::Parts(c) if c.parts.is_empty()));
    assert!(!once && !your_turn);
    let mana = r#"{"Alternate":{"kind":"Cost","args":{"parts":[{"Mana":[{"Generic":1}]}]}}}"#;
    let (cost, ..) = got(&format!(r#"{{"Alternate":{{"cost":{mana}}}}}"#));
    assert!(matches!(cost, GivenCost::Parts(c) if matches!(c.parts[..], [CostPart::Mana(_)])));

    for bad in [
        during(&value, turn, r#"{"EachTurn":2}"#),
        during(&value, r#"{"kind":"All"}"#, "null"),
        during(&life("Scoped", "Power"), turn, "null"),
        during(&life("Source", "ManaValue"), turn, "null"),
        format!(r#"{{"Alternate":{{"cost":{mana},"other":1}}}}"#),
    ] {
        assert!(!refused(&of(&bad)).is_empty(), "{bad}");
    }
}

/// CR 118.9, 601.2a, 202.3: a cost paid rather than the mana cost of what is cast from the hand, or from there and
/// the top of the library; `{0}` is no cost at all and `{X}` for the mana value is generic mana. One spell cast from
/// the hand each turn "by paying" a cost is the same rule.
#[test]
fn a_cost_instead_reads_the_zone_its_spell_is_cast_from() {
    use gx_front::ir::change::GivenCost;
    let you = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
    let cards = |zone: &str| {
        format!(
            r#"{{"kind":"Zone","args":{{"kind":"Card","filter":{{"kind":"Any"}},"scope":{{"Players":{{"players":{you},"zone":"{zone}"}}}}}}}}"#
        )
    };
    let got = |rule: &str| match changes(&statics(YOU, &[&player_rule_change(rule)])).as_slice() {
        [
            Change::CostInstead {
                cost,
                spells,
                once,
                your_turn,
                first: false,
            },
        ] => (cost.clone(), (**spells).clone(), *once, *your_turn),
        other => panic!("not one cost: {other:?}"),
    };
    let own = |more: Vec<IrFilter>| {
        let mut all = vec![
            IrFilter::CastFrom(IrZone::Hand),
            IrFilter::Owner(Relation::You),
        ];
        all.extend(more);
        IrFilter::AllOf(all)
    };
    let top = format!(
        r#"{{"kind":"Take","args":{{"count":{{"kind":"Constant","args":1}},"from":"Top","objects":{}}}}}"#,
        cards("Library")
    );
    let both = |a: &str, b: &str| {
        format!(
            r#"{{"SpellCost":{{"modifier":{{"Alternate":{{"cost":"Free"}}}},"spells":{{"kind":"InSet","args":{{"kind":"Union","args":[{a},{b}]}}}}}}}}"#
        )
    };
    let (_, spells, ..) = got(&both(&cards("Hand"), &top));
    assert_eq!(
        spells,
        IrFilter::AnyOf(vec![own(vec![]), IrFilter::CastFrom(IrZone::Library)])
    );
    let of = |cost: &str| {
        format!(
            r#"{{"SpellCost":{{"modifier":{{"Alternate":{{"cost":{{"Alternate":{cost}}}}}}},"spells":{{"kind":"CardType","args":"Enchantment"}}}}}}"#
        )
    };
    let zero = |n: u8| {
        format!(
            r#"{{"kind":"List","args":[{{"kind":"Term","args":{{"family":"ManaSymbol","form":"ManaCostGeneric","operands":[{{"kind":"Integer","args":{n}}}]}}}}]}}"#
        )
    };
    let x = |mana: &str, what: &str| {
        format!(
            r#"{{"kind":"Cost","args":{{"parts":[{{"ManaWithX":{{"mana":[{mana}],"x":{{"kind":"Earlier","args":{{"measure":{{"Of":"{what}"}},"what":"It"}}}}}}}}]}}}}"#
        )
    };
    let (cost, ..) = got(&of(&zero(0)));
    assert!(matches!(cost, GivenCost::Parts(c) if c.parts.is_empty()));
    let (cost, ..) = got(&of(&x(r#""X""#, "ManaValue")));
    assert_eq!(cost, GivenCost::ManaOfManaValue);
    let cast = |zone: &str, count: &str, cost: &str| {
        format!(
            r#"{{"SpecialAction":{{"body":{{"kind":"Program","args":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"PlayCards","args":{{"action":"CastSpell","actor":{you},"cards":{},"count":{{"{count}":{{"kind":"Constant","args":1}}}},"terms":{{"cost":{cost}}}}}}}}}}}]}}}},"during":{you},"instant_speed":false,"limit":{{"EachTurn":1}}}}}}"#,
            cards(zone)
        )
    };
    let life =
        r#"{"Alternate":{"kind":"Cost","args":{"parts":["LifeEqualToOwnManaValue"]}}}"#;
    assert_eq!(
        got(&cast("Hand", "Exactly", life)),
        (GivenCost::LifeOfManaValue, own(vec![]), true, true)
    );
    for bad in [
        both(&cards("Graveyard"), &top),
        both(&cards("Hand"), &cards("Library")),
        of(&zero(1)),
        of(&x(r#""X","Blue""#, "ManaValue")),
        of(&x(r#""X""#, "Power")),
        cast("Hand", "Exactly", r#""Normal""#),
        cast("Hand", "UpTo", life),
        cast("Graveyard", "Exactly", life),
    ] {
        assert!(
            !refused(&statics(YOU, &[&player_rule_change(&bad)])).is_empty(),
            "{bad}"
        );
    }
}

/// CR 302.6, 609.4: the abilities of some permanents as though those had haste are read whole; the same freedom of
/// loyalty abilities alone, or another freedom of every ability, refuses.
#[test]
fn abilities_as_though_their_creature_had_haste() {
    let of = r#"{"kind":"AbilityOf","args":{"kind":"CardType","args":"Creature"}}"#;
    let grant = |abilities: &str, grant: &str| {
        statics(
            YOU,
            &[&player_rule_change(&format!(
                r#"{{"ActivationGrant":{{"abilities":{abilities},"grant":"{grant}"}}}}"#
            ))],
        )
    };
    let rule = Rule::LoyaltyMay(Loyalty::AsThoughHaste, IrFilter::Type(CardType::Creature));
    assert_eq!(changes(&grant(of, "AsThoughHaste")), vec![seat_rule(rule)]);
    let loyal = format!(r#"{{"kind":"AllOf","args":[{{"kind":"OnStack","args":"Loyalty"}},{of}]}}"#);
    assert_eq!(refused(&grant(&loyal, "AsThoughHaste")), "shape:activation grant");
    assert_eq!(refused(&grant(of, "InstantSpeed")), "shape:activation grant");
}

/// CR 609.4: "[creatures] with hexproof can be the targets ... as though they didn't have hexproof" says the same
/// of all of them; the test falls only for that rule.
#[test]
fn a_test_for_hexproof_says_nothing_where_hexproof_is_passed_over() {
    let of = |tests: &str| {
        format!(
            r#"{{"Objects":{{"kind":"Zone","args":{{"filter":{{"kind":"AllOf","args":[{tests}]}},"kind":"Permanent","scope":{{"Shared":"Battlefield"}}}}}}}}"#
        )
    };
    let (creature, hexproof) = (
        r#"{"kind":"CardType","args":"Creature"}"#,
        r#"{"kind":"HasKeywordFamily","args":"Hexproof"}"#,
    );
    let you = r#"{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}"#;
    let despite = format!(
        r#"{{"kind":"Rule","args":{{"TargetableDespite":{{"keyword":"Hexproof","sources":{you}}}}}}}"#
    );
    let read = |tests: &str, change: &str| {
        gx_front::lower::statics::ability(&statics(&of(tests), &[change]))
    };
    let both = format!("{creature},{hexproof}");
    let plain = r#"{"kind":"CardType","args":"Creature"},{"kind":"CardType","args":"Creature"}"#;
    let Ok(Ability::Static(with)) = read(&both, &despite) else {
        panic!("a rule about creatures with hexproof");
    };
    let Ok(Ability::Static(without)) = read(plain, &despite) else {
        panic!("a rule about creatures");
    };
    let filter = |s: &Scope| match s {
        Scope::Objects(gx_front::ir::filter::ObjSet::Zone { filter, .. }) => filter.clone(),
        other => panic!("not permanents: {other:?}"),
    };
    let one = IrFilter::Type(CardType::Creature);
    assert_eq!(filter(&with.scope), one);
    let twice = IrFilter::AllOf(vec![one.clone(), one]);
    let permanent = IrFilter::AllOf(vec![IrFilter::Permanent, twice]);
    assert_eq!(filter(&without.scope), permanent);
    // Any other change keeps the test (CR 702.11a).
    let Ok(Ability::Static(kept)) = read(&both, r#"{"kind":"Rule","args":"LegendRuleExempt"}"#)
    else {
        panic!("a rule about creatures with hexproof");
    };
    assert!(format!("{:?}", filter(&kept.scope)).contains("Hexproof"));
}

/// CR 704.5i: planeswalkers that stay with loyalty 0 are a rule of their own beside what the same static gives them.
/// CR 510.1a: a power read as positive is a rule only with the condition that the power is below 0.
#[test]
fn rules_asked_of_one_permanent_stand_alone() {
    let walkers = r#"{"Objects":{"kind":"Zone","args":{"kind":"Permanent","scope":{"Shared":"Battlefield"},"filter":{"kind":"CardType","args":"Planeswalker"}}}}"#;
    let unique = |r: &str| format!(r#"{{"kind":"Rule","args":{{"Unique":"{r}"}}}}"#);
    let stays = unique("SurvivesZeroLoyalty");
    let one = gx_front::lower::statics::ability(&statics(walkers, &[&stays]));
    let Ok(Ability::Static(s)) = one else {
        panic!("a rule about planeswalkers: {one:?}");
    };
    assert_eq!(s.changes, vec![seat_rule(Rule::KeepsAtZeroLoyalty)]);

    let itself = r#"{"Objects":{"kind":"One","args":{"kind":"Source"}}}"#;
    let positive = unique("AssignsAsThoughPowerPositive");
    let when = |cmp: &str, n: i32| {
        let text = format!(
            r#"{{"condition":{{"kind":"Compare","args":{{"left":{{"kind":"ObjectProperty","args":{{"information":"CurrentOrLastKnown","object":{{"kind":"Source"}},"property":"Power"}}}},"test":{{"kind":"Compare","args":{{"comparison":"{cmp}","value":{{"kind":"Constant","args":{n}}}}}}}}}}},"otherwise":[],"then":[{{"kind":"Static","args":{{"affected":{itself},"changes":[{positive}],"kind":"Ordinary"}}}}]}}"#
        );
        let x = gx_front::json::parse(text.as_bytes()).expect("json");
        gx_front::lower::statics::conditional(&x)
    };
    let Ok(Ability::Static(s)) = when("Less", 0) else {
        panic!("a rule about its own power");
    };
    assert_eq!((s.changes, s.cond), (vec![seat_rule(Rule::PositivePower)], None));
    assert_eq!(when("Less", 2), Err("shape:assigned as a positive power".to_owned()));
}

/// CR 609.4: hexproof of permanents is passed over for your own spells and abilities or for everybody's; that of a player
/// for yours alone (CR 702.11c).
#[test]
fn hexproof_is_passed_over_for_you_or_for_everybody() {
    let creatures = r#"{"Objects":{"kind":"Zone","args":{"kind":"Permanent","scope":{"Shared":"Battlefield"},"filter":{"kind":"CardType","args":"Creature"}}}}"#;
    let of = |by: &str| {
        format!(r#"{{"TargetableDespite":{{"keyword":"Hexproof","sources":{by}}}}}"#)
    };
    let of_objects = |by: &str| {
        let c = format!(r#"{{"kind":"Rule","args":{}}}"#, of(by));
        match gx_front::lower::statics::ability(&statics(creatures, &[&c])) {
            Ok(Ability::Static(s)) => s.changes,
            other => panic!("a rule about creatures: {other:?}"),
        }
    };
    let you = r#"{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}"#;
    let any = r#"{"kind":"Any"}"#;
    assert_eq!(of_objects(you), vec![seat_rule(Rule::DespiteHexproof)]);
    assert_eq!(of_objects(any), vec![seat_rule(Rule::DespiteHexproofByAll)]);
    let opponents = r#"{"Players":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}}"#;
    let players = player_rule_change(&of(any));
    assert_eq!(refused(&statics(opponents, &[&players])), "RuleChange::TargetableDespite");
}

/// CR 603.2, 702.21a: ward abilities of permanents that don't trigger are a rule about the permanents; of another keyword,
/// or with an event named, the static keeps its refusal.
#[test]
fn ward_that_does_not_trigger_is_a_rule_of_the_permanents() {
    let read = |family: &str, cause: &str| {
        let text = format!(
            r#"{{"kind":"TriggerRule","args":{{"abilities":{{"kind":"AllOf","args":[{{"kind":"OnStack","args":"Triggered"}},{{"kind":"HasKeywordFamily","args":"{family}"}},{{"kind":"AbilityOf","args":{{"kind":"CardType","args":"Creature"}}}}]}},"cause":{cause},"rule":"DoesntTrigger"}}}}"#
        );
        gx_front::lower::ability::ability(&json(&text))
    };
    let Ok(Ability::Static(s)) = read("Ward", "null") else {
        panic!("a rule about creatures");
    };
    assert_eq!(s.changes, vec![seat_rule(Rule::NoWardTriggers)]);
    assert!(read("Prowess", "null").is_err());
    let enters = r#"{"ZoneChange":{"from":null,"objects":{"kind":"CardType","args":"Creature"},"to":"Battlefield"}}"#;
    assert!(read("Ward", enters).is_err());
}

/// CR 509.1a: the player who attacks may be the one who chooses how creatures block; no other rule of the
/// family is said of them.
#[test]
fn the_attacking_player_chooses_the_blocks_and_nothing_else() {
    let attacker = r#"{"Players":{"kind":"One","args":{"kind":"AttackingPlayer"}}}"#;
    let how = |of: &str| {
        player_rule_change(&format!(r#"{{"Decides":{{"HowCreaturesBlock":{of}}}}}"#))
    };
    let every = how(r#"{"kind":"CardType","args":"Creature"}"#);
    let (scope, got) = lowered(&statics(attacker, &[&every]));
    assert!(matches!(scope, Scope::Players(PlayerSet::One(p)) if p != PlayerRef::You));
    assert_eq!(got, vec![seat_rule(Rule::DecidesBlocks)]);
    let hand = player_rule_change(r#"{"HandSize":"Unlimited"}"#);
    assert_eq!(refused(&statics(attacker, &[&hand])), "shape:player rule players");
    assert_eq!(refused(&statics(attacker, &[&every, &hand])), "shape:player rule players");
}

/// CR 305.1, 601.3: one land, or one spell, each turn out of every graveyard; without the limit, or from the
/// opponents' alone, it refuses.
#[test]
fn a_land_and_a_spell_each_turn_out_of_every_graveyard() {
    let permit = |action: &str, players: &str, limit: &str| {
        player_rule_change(&format!(
            r#"{{"PlayPermission":{{"action":"{action}","cards":{{"kind":"Zone","args":{{"filter":{{"kind":"Any"}},"kind":"Card","scope":{{"Players":{{"players":{players},"zone":"Graveyard"}}}}}}}},"filter":{{"kind":"Any"}},"origins":["Graveyard"],"terms":{{"cost":"Normal","flash":false,"into_exile":false,"limit":{limit},"may_look":false}}}}}}"#
        ))
    };
    let all = r#"{"kind":"All"}"#;
    let once = r#"{"EachTurn":1}"#;
    let got = changes(&statics(
        YOU,
        &[&permit("PlayLand", all, once), &permit("CastSpell", all, once)],
    ));
    let uses: Vec<_> = got
        .iter()
        .map(|c| match c {
            Change::PlayFromYards { lands, .. } => *lands,
            other => panic!("another change: {other:?}"),
        })
        .collect();
    assert_eq!(uses, vec![true, false]);
    for wrong in [permit("CastSpell", all, "null"), permit("CastSpell", all, r#"{"EachTurn":2}"#)] {
        assert!(lower(&statics(YOU, &[&wrong])).is_err());
    }
}

/// CR 508.1c, 802.3a: that only the next opponent on the chosen side can be attacked is a rule about every creature;
/// of the players alone, or of some players, it refuses.
#[test]
fn an_attack_goes_only_to_the_nearest_opponent() {
    let near = r#"{"kind":"One","args":{"kind":"InChosenDirection","args":{"among":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}}}}"#;
    let rule = |of: &str| player_rule_change(&format!(r#"{{"AttackOnly":{{"{of}":{near}}}}}"#));
    let all = r#"{"Players":{"kind":"All"}}"#;
    let both = rule("PlayersAndPlaneswalkers");
    let (scope, got) = lowered(&statics(all, &[&both]));
    assert!(matches!(scope, Scope::Objects(_)));
    assert_eq!(got, vec![seat_rule(Rule::AttackNearest)]);
    assert_eq!(refused(&statics(YOU, &[&both])), "shape:player rule players");
    assert!(player_rule::ability(&statics(all, &[&rule("Players")])).is_none());
}

/// CR 116.2k, 702.170a: the top card of the library has plot for its mana cost, and may be plotted from there;
/// another cost, keyword or zone refuses.
#[test]
fn the_top_card_of_the_library_is_plotted() {
    let top = r#"{"Objects":{"kind":"Take","args":{"count":{"kind":"Constant","args":1},"from":"Top","objects":{"kind":"Zone","args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{"players":{"kind":"One","args":{"kind":"AbilityController"}},"zone":"Library"}}}}}}}"#;
    let plot = |mechanic: &str, cost: &str| {
        format!(
            r#"{{"kind":"GrantAbility","args":{{"kind":"Mechanic","args":{{"amount":null,"cost":{{"parts":[{cost}]}},"filter":null,"mechanic":"{mechanic}"}}}}}}"#
        )
    };
    let own = r#"{"ManaCostOf":{"kind":"Source"}}"#;
    let (scope, got) = lowered(&statics(top, &[&plot("Plot", own)]));
    assert_eq!(scope, Scope::Players(PlayerSet::One(PlayerRef::You)));
    assert_eq!(got, vec![seat_rule(Rule::PlotsTop(None))]);
    assert!(lower(&statics(top, &[&plot("Plot", r#"{"Mana":[{"Generic":2}]}"#)])).is_err());
    assert!(gx_front::lower::player_rule::ability(&statics(top, &[&plot("Foretell", own)])).is_none());
    let access = |keyword: &str, from: &str| {
        player_rule_change(&format!(
            r#"{{"KeywordAccess":{{"cards":{{"kind":"CardType","args":"Creature"}},"during":null,"from":"{from}","keyword":"{keyword}"}}}}"#
        ))
    };
    let of = Rule::PlotsTop(Some(IrFilter::Type(CardType::Creature)));
    assert_eq!(changes(&statics(YOU, &[&access("Plot", "Library")])), vec![seat_rule(of)]);
    for wrong in [access("Foretell", "Library"), access("Plot", "Hand")] {
        assert_eq!(refused(&statics(YOU, &[&wrong])), "shape:keyword access");
    }
}

/// CR 118.9, 102.1: the first spell of each player in their own turn is every player's rule for that spell alone; the
/// second spell, or a set of other players, is none.
#[test]
fn a_cost_for_the_first_spell_of_each_turn_is_every_players() {
    let who = |least: u8, first: &str| {
        format!(
            r#"{{"Players":{{"kind":"Intersection","args":[{{"kind":"One","args":{{"kind":"{first}"}}}},{{"kind":"Matching","args":{{"binding":0,"condition":{{"kind":"Not","args":{{"kind":"Compare","args":{{"left":{{"kind":"EventHistory","args":{{"event":{{"Spell":{{"event":"Cast","players":{{"kind":"One","args":{{"kind":"Bound","args":0}}}},"spells":{{"kind":"Any"}}}}}},"measure":"Occurrences","window":"ThisTurn"}}}},"test":{{"kind":"Compare","args":{{"comparison":"GreaterOrEqual","value":{{"kind":"Constant","args":{least}}}}}}}}}}}}}}}}}]}}}}"#
        )
    };
    let free = player_rule_change(
        r#"{"SpellCost":{"modifier":{"Alternate":{"cost":"Free","limit":null}},"spells":{"kind":"Any"}}}"#,
    );
    let Ok(Ability::Static(s)) =
        gx_front::lower::statics::by_family(&statics(&who(1, "Active"), &[&free]))
    else {
        panic!("a rule of every player");
    };
    assert_eq!(s.scope, Scope::Players(PlayerSet::All));
    assert!(matches!(
        s.changes.as_slice(),
        [Change::CostInstead { once: false, your_turn: true, first: true, .. }]
    ));
    for bad in [who(2, "Active"), who(1, "AbilityController")] {
        assert!(!refused(&statics(&bad, &[&free])).is_empty(), "{bad}");
    }
}
