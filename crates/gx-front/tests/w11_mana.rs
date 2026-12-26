//! The mana family (`gx_front::lower::mana`): repeated productions of a
//! constant count (CR 106.1, 106.4) and mana with a restriction on how it is
//! spent (CR 106.6, 106.6a) lower; the rest refuse by name. The mana family
//! edits this file alone.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::{ability, families, mana};
use gx_ir::effect::{Effect, Mana};
use gx_ir::keyword::Keyword;
use gx_ir::mana::{ManaMore, ManaRider, ManaWhenSpent, RiderUntil, SpentOn, Use};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn lower(mana: &str, restriction: &str) -> Result<Effect, String> {
    ability::effect(&json(&format!(
        r#"{{"kind":"AddMana","args":{{"players":{{"kind":"One","args":{{"kind":"AbilityController"}}}},
        "restriction":{restriction},"mana":{mana}}}}}"#
    )))
}

fn amount(colour: &str, n: u8) -> String {
    format!(r#"{{"Amount":{{"amount":{{"kind":"Constant","args":{n}}},"color":"{colour}"}}}}"#)
}

fn any_colour() -> String {
    let xs: Vec<String> = ["White", "Blue", "Black", "Red", "Green"]
        .iter()
        .map(|c| amount(c, 1))
        .collect();
    format!(r#"{{"ChooseOne":[{}]}}"#, xs.join(","))
}

fn repeat(choice: &str, n: &str, production: &str) -> String {
    format!(r#"{{"Repeat":{{"amount":{n},"choice":"{choice}","production":{production}}}}}"#)
}

fn constant(n: u8) -> String {
    format!(r#"{{"kind":"Constant","args":{n}}}"#)
}

fn five(amount: u8) -> Effect {
    Effect::AddManaChoice {
        colours: vec![Mana::W, Mana::U, Mana::B, Mana::R, Mana::G],
        amount,
        identity: false,
    }
}

fn more(mana: &[(Mana, u8)], spell: Use, ability: Use) -> Effect {
    Effect::AddManaMore(Box::new(ManaMore {
        mana: mana.to_vec(),
        spell,
        ability,
        spell_subtype: None,
        ability_subtype: None,
        ability_any_zone: false,
        prohibition: false,
        of_chosen: None,
        spell_prop: None,
    }))
}

/// A lone spell subtype's restriction: any spell of it (`Use::Any`), the
/// subtype carried for the compile (CR 205.3, 106.6).
fn more_sub(mana: &[(Mana, u8)], subtype: &str) -> Effect {
    let Effect::AddManaMore(mut m) = more(mana, Use::Any, Use::None) else {
        unreachable!()
    };
    m.spell_subtype = Some(subtype.to_owned());
    Effect::AddManaMore(m)
}

const CREATURE: &str = r#"{"kind":"CardType","args":"Creature"}"#;
const ARTIFACT: &str = r#"{"kind":"CardType","args":"Artifact"}"#;

fn cast(filter: &str) -> String {
    format!(r#"{{"CastSpell":{filter}}}"#)
}

/// Any source's abilities, in any zone (the release's form; permanents only refuses, CR 602.2b).
const ANY_ABILITY: &str = r#"{"ActivateAbility":{"permanents_only":false,"sources":{"kind":"Any"}}}"#;
fn activate(filter: &str) -> String {
    format!(r#"{{"ActivateAbility":{{"permanents_only":true,"sources":{filter}}}}}"#)
}

#[test]
fn mana_registers_its_kinds() {
    assert_eq!(
        mana::KINDS,
        [
            "ManaProduction::Repeat",
            "ManaChoiceTiming::Once",
            "ManaChoiceTiming::EachUnit",
            "ManaUse::CastSpell",
            "ManaUse::ActivateAbility",
            "ManaUse::Either",
            "ManaUse::WhenSpent",
            "ManaUse::SpentOn",
            "ManaUse::Not",
            "ObjectFilter::SharesWithAny",
            "ObjectSet::AnyZone",
            "DistinctProperty::CreatureTypes",
            "Operand::Program",
            "ManaProduction::CouldProduce",
            "ManaUse::Persists",
            "ManaProduction::DifferentColors",
        ]
    );
    let f = families::ALL
        .iter()
        .find(|f| f.name == "mana")
        .expect("the family is registered");
    assert_eq!(f.kinds, mana::KINDS);
    assert_eq!(f.version, mana::VERSION);
    assert!(families::lowered("ManaUse::Either"));
    assert!(families::lowered("ManaProduction::CouldProduce"));
    // M1P-4 lowers a spend-as only beside a top-of-library permission (`lanes::m1p_permit`).
    assert!(families::lowered("SpendAs::AnyColor"));
}

/// CR 106.1, 106.4: "add three mana of any one colour" is one choice of type
/// for all three units; a fixed type is the type's amount.
#[test]
fn a_repeat_made_once_is_one_choice_of_n_units() {
    let m = repeat("Once", &constant(3), &any_colour());
    assert_eq!(lower(&m, "null"), Ok(five(3)));
    let m = repeat("Once", &constant(2), &amount("Green", 1));
    assert_eq!(lower(&m, "null"), Ok(Effect::AddMana(vec![(Mana::G, 2)])));
    // A production of two units per repeat counts both.
    let m = repeat("Once", &constant(3), &amount("Colorless", 2));
    assert_eq!(lower(&m, "null"), Ok(Effect::AddMana(vec![(Mana::C, 6)])));
}

/// CR 106.1: a choice for each unit of the five colours lowers to per-unit
/// `Mana::Any` entries in `AddManaMore` (compiled via `CHOOSE_VALUE`), while a
/// non-five-colour or oversized per-unit choice keeps its refusal.
#[test]
fn a_choice_for_each_unit_lowers_or_refuses() {
    let m = repeat("EachUnit", &constant(2), &any_colour());
    assert_eq!(
        lower(&m, "null"),
        Ok(Effect::AddManaMore(Box::new(ManaMore {
            mana: vec![(Mana::Any, 1), (Mana::Any, 1)],
            spell: Use::Any,
            ability: Use::Any,
            spell_subtype: None,
            ability_subtype: None,
            ability_any_zone: false,
            prohibition: false,
            of_chosen: None,
            spell_prop: None,
        })))
    );
    let two = r#"{"ChooseOne":[{"Amount":{"amount":{"args":1,"kind":"Constant"},"color":"White"}},{"Amount":{"amount":{"args":1,"kind":"Constant"},"color":"Blue"}}]}"#;
    let m = repeat("EachUnit", &constant(2), two);
    assert_eq!(lower(&m, "null"), Err("shape:mana each unit".into()));
    let m = repeat("EachUnit", &constant(1), &any_colour());
    assert_eq!(lower(&m, "null"), Ok(five(1)));
    let m = repeat("EachUnit", &constant(3), &amount("Red", 1));
    assert_eq!(lower(&m, "null"), Ok(Effect::AddMana(vec![(Mana::R, 3)])));
}

#[test]
fn a_count_that_is_not_a_constant_lowers_or_refuses() {
    use gx_ir::value::Value as Num;
    let m = repeat("Once", r#"{"kind":"AnnouncedX"}"#, &amount("Red", 1));
    assert_eq!(
        lower(&m, "null"),
        Ok(Effect::AddManaCounted {
            mana: Mana::R,
            per: 1,
            count: Num::X,
        })
    );
    let m = repeat("Once", r#"{"kind":"LargestSharedGroup"}"#, &amount("Red", 1));
    assert_eq!(lower(&m, "null"), Err("shape:mana repeat amount".into()));
    let m = repeat("Once", &constant(0), &amount("Red", 1));
    assert_eq!(lower(&m, "null"), Err("shape:mana repeat amount".into()));
    let m = repeat("Once", &constant(200), &amount("Red", 2));
    assert_eq!(lower(&m, "null"), Err("shape:mana amount".into()));
}

/// CR 106.6, 106.6a: mana spent only on creature spells, on artifact spells
/// and abilities of artifacts, on non-creature spells, on instants and sorceries.
#[test]
fn a_restriction_of_the_set_lowers() {
    let two = amount("Colorless", 2);
    let c = &[(Mana::C, 2)];
    assert_eq!(
        lower(&two, &cast(CREATURE)),
        Ok(more(c, Use::Creature, Use::None))
    );
    let either = format!(
        r#"{{"Either":[{},{}]}}"#,
        cast(ARTIFACT),
        activate(ARTIFACT)
    );
    assert_eq!(
        lower(&two, &either),
        Ok(more(c, Use::Artifact, Use::Artifact))
    );
    let not = format!(r#"{{"kind":"Not","args":{CREATURE}}}"#);
    assert_eq!(
        lower(&two, &cast(&not)),
        Ok(more(c, Use::NonCreature, Use::None))
    );
    let any_of = format!(
        r#"{{"kind":"AnyOf","args":[{},{}]}}"#,
        r#"{"kind":"CardType","args":"Sorcery"}"#, r#"{"kind":"CardType","args":"Instant"}"#
    );
    assert_eq!(
        lower(&two, &cast(&any_of)),
        Ok(more(c, Use::InstantOrSorcery, Use::None))
    );
    assert_eq!(
        lower(&two, ANY_ABILITY),
        Ok(more(c, Use::None, Use::Any))
    );
    // Repeated, made once, still colourless.
    let r = repeat("Once", &constant(3), &amount("Colorless", 1));
    assert_eq!(
        lower(&r, &cast(CREATURE)),
        Ok(more(&[(Mana::C, 3)], Use::Creature, Use::None))
    );
}

/// CR 106.6, 903.4: "{T}: add {R}. Spend this mana only to cast a creature
/// spell" lowers: a fixed colour with a card-type restriction (the colour
/// identity reads the production, `gx-compile` `layout::produced`).
#[test]
fn a_fixed_colour_with_a_card_type_restriction_lowers() {
    assert_eq!(
        lower(&amount("Red", 1), &cast(CREATURE)),
        Ok(more(&[(Mana::R, 1)], Use::Creature, Use::None))
    );
    let either = format!(
        r#"{{"Either":[{},{}]}}"#,
        cast(ARTIFACT),
        ANY_ABILITY
    );
    assert_eq!(
        lower(&amount("Blue", 1), &either),
        Ok(more(&[(Mana::U, 1)], Use::Artifact, Use::Any))
    );
}

/// CR 106.6, 205.3: "spend this mana only to cast an Angel spell" is any
/// spell of that subtype, whichever card types it has; the subtype travels to
/// the compile, which numbers its class. A fixed colour is allowed with it
/// (the identity reads the production, CR 903.4).
#[test]
fn a_lone_spell_subtype_lowers() {
    let two = amount("Colorless", 2);
    let dragon = r#"{"kind":"Subtype","args":"Dragon"}"#;
    assert_eq!(
        lower(&two, &cast(dragon)),
        Ok(more_sub(&[(Mana::C, 2)], "Dragon"))
    );
    let angel = r#"{"kind":"Subtype","args":"Angel"}"#;
    assert_eq!(
        lower(&amount("White", 1), &cast(angel)),
        Ok(more_sub(&[(Mana::W, 1)], "Angel"))
    );
}

#[test]
fn a_subtype_either_an_ability_refuses_by_shape() {
    // CR 106.6a: a subtype class and an ability class are two restrictions,
    // and the compiled unit's one class word cannot carry both.
    let soldier = r#"{"kind":"Subtype","args":"Soldier"}"#;
    let two = amount("Colorless", 2);
    let subtype_first = format!(r#"{{"Either":[{},{}]}}"#, cast(soldier), activate(CREATURE));
    let ability_first = format!(r#"{{"Either":[{},{}]}}"#, activate(CREATURE), cast(soldier));
    assert_eq!(
        lower(&two, &subtype_first),
        Err("shape:mana restriction".into())
    );
    assert_eq!(
        lower(&two, &ability_first),
        Err("shape:mana restriction".into())
    );
}

#[test]
fn a_restriction_outside_the_set_refuses_by_name() {
    let two = amount("Colorless", 2);
    // A subtype inside a union is not one subtype the compile can class.
    let mixed = format!(
        r#"{{"kind":"AnyOf","args":[{CREATURE},{}]}}"#,
        r#"{"kind":"Subtype","args":"Dragon"}"#
    );
    assert_eq!(
        lower(&two, &cast(&mixed)),
        Err("shape:mana restriction filter".into())
    );
    // Two clauses on one side are a union the set has no member for.
    let both = format!(r#"{{"Either":[{},{}]}}"#, cast(CREATURE), cast(ARTIFACT));
    assert_eq!(lower(&two, &both), Err("shape:mana restriction".into()));
    let spent = r#"{"WhenSpent":{"abilities":false,"body":null}}"#;
    assert_eq!(lower(&two, spent), Err("shape:mana when spent".into()));
    // Persists beside another clause keeps its refusal (`mana_persists.rs` lowers it alone).
    let both = format!(r#"{{"Either":[{{"Persists":"EndOfTurn"}},{}]}}"#, cast(CREATURE));
    assert_eq!(lower(&two, &both), Err("shape:mana persists".into()));
    // A choice of other than the five colours has no ability per type to
    // carry the class.
    let two_colours = format!(
        r#"{{"ChooseOne":[{},{}]}}"#,
        amount("White", 1),
        amount("Blue", 1)
    );
    assert_eq!(
        lower(&two_colours, &cast(CREATURE)),
        Err("shape:mana restricted choice".into())
    );
}

/// "Add one mana of any color. Spend this mana only to cast a Dragon
/// creature spell" (CR 106.1, 106.6, 205.3): one mana of any colour
/// (`Mana::Any`, split into one ability per colour by the compile) for a
/// creature spell of the subtype, both conditions.
#[test]
fn any_colour_for_a_creature_spell_of_one_subtype_lowers() {
    let dragon = r#"{"kind":"Subtype","args":"Dragon"}"#;
    let creature_dragon = format!(r#"{{"kind":"AllOf","args":[{CREATURE},{dragon}]}}"#);
    let want = Effect::AddManaMore(Box::new(ManaMore {
        mana: vec![(Mana::Any, 1)],
        spell: Use::Creature,
        ability: Use::None,
        spell_subtype: Some("Dragon".to_owned()),
        ability_subtype: None,
        ability_any_zone: false,
        prohibition: false,
        of_chosen: None,
        spell_prop: None,
    }));
    assert_eq!(lower(&any_colour(), &cast(&creature_dragon)), Ok(want));
    // The order of the two conditions is not read.
    let reversed = format!(r#"{{"kind":"AllOf","args":[{dragon},{CREATURE}]}}"#);
    assert!(lower(&any_colour(), &cast(&reversed)).is_ok());
    // A fixed colour keeps its symbol beside the two conditions.
    let red = lower(&amount("Red", 1), &cast(&creature_dragon));
    assert!(matches!(red, Ok(Effect::AddManaMore(x)) if x.mana == [(Mana::R, 1)]));
    // Any colour for a card-type restriction prints no symbol either.
    assert_eq!(
        lower(&any_colour(), &cast(CREATURE)),
        Ok(more(&[(Mana::Any, 1)], Use::Creature, Use::None))
    );
}

/// A rider on spending (CR 106.6a) refuses by its own name; the creature type its source
/// chose has its own file (`mana_chosen_type`), and as a rider's spell it still refuses.
#[test]
fn a_chosen_type_rider_and_a_spend_rider_refuse_by_name() {
    let chosen = format!(
        r#"{{"kind":"AllOf","args":[{CREATURE},{}]}}"#,
        r#"{"kind":"Chosen","args":"CreatureType"}"#
    );
    assert_eq!(
        spent_on("Red", 1, r#"[{"kind":"GrantKeyword","args":{"kind":"Haste"}}]"#, &chosen, "EndOfTurn"),
        Err("shape:mana restriction chosen type".into())
    );
    // A change that is not haste is no rider this family knows (CR 106.6).
    let flying = r#"[{"kind":"GrantKeyword","args":{"kind":"Flying"}}]"#;
    assert_eq!(
        spent_on("Red", 1, flying, CREATURE, "EndOfTurn"),
        Err("shape:mana when spent".into())
    );
}

fn spent_on(colour: &str, n: u8, changes: &str, spells: &str, until: &str) -> Result<Effect, String> {
    let r = format!(r#"{{"SpentOn":{{"changes":{changes},"spells":{spells},"until":"{until}"}}}}"#);
    lower(&amount(colour, n), &r)
}

const HASTE: &str = r#"[{"kind":"GrantKeyword","args":{"kind":"Haste"}}]"#;

fn haste_rider(n: u8, sub: Option<&str>, until: RiderUntil) -> Effect {
    Effect::AddManaRider(Box::new(ManaRider {
        mana: vec![(Mana::R, n)],
        spell: Use::Creature,
        spell_subtype: sub.map(str::to_owned),
        keyword: Keyword::Haste,
        until,
    }))
}

/// CR 106.6, 702.10, 611.2a: mana that gives haste to the creature spell it is spent
/// on lowers: a creature spell of one subtype until end of turn (Oracle id
/// 651c967c-8f71-4eb5-b22f-545e55ea050e), any creature spell with no end
/// (32fe7ac4-86f5-44af-9f73-ee8f6a9ce2ba), two units until end of turn
/// (68ac061a-e4a3-46df-9169-62f6a8481584).
#[test]
fn mana_that_gives_haste_to_a_creature_spell_lowers() {
    assert_eq!(
        spent_on("Red", 1, HASTE, &dragon(), "EndOfTurn"),
        Ok(haste_rider(1, Some("Dragon"), RiderUntil::EndOfTurn))
    );
    assert_eq!(
        spent_on("Red", 1, HASTE, CREATURE, "Indefinite"),
        Ok(haste_rider(1, None, RiderUntil::Indefinite))
    );
    assert_eq!(
        spent_on("Red", 2, HASTE, CREATURE, "EndOfTurn"),
        Ok(haste_rider(2, None, RiderUntil::EndOfTurn))
    );
}

/// What stays refused, each by name: another change, a spell filter outside the
/// table, an end it does not know, a colour the source picks.
#[test]
fn a_haste_rider_outside_the_table_refuses_by_name() {
    let by = |r: Result<Effect, String>, s: &str| assert_eq!(r, Err(s.into()));
    let two = r#"[{"kind":"GrantKeyword","args":{"kind":"Haste"}},{"kind":"GrantKeyword","args":{"kind":"Flying"}}]"#;
    by(spent_on("Red", 1, two, CREATURE, "EndOfTurn"), "shape:mana when spent");
    by(spent_on("Red", 1, "[]", CREATURE, "EndOfTurn"), "shape:mana when spent");
    by(spent_on("Red", 1, HASTE, CREATURE, "UntilNextTurn"), "shape:mana when spent");
    by(spent_on("Red", 1, HASTE, r#"{"kind":"Any"}"#, "EndOfTurn"), "shape:mana rider filter");
    by(spent_on("Chosen", 1, HASTE, CREATURE, "EndOfTurn"), "shape:mana restricted colour");
}

/// Mana for another player, or a restriction with no controller, keeps
/// today's refusal.
#[test]
fn another_players_mana_keeps_todays_refusal() {
    let e = json(
        r#"{"kind":"AddMana","args":{"players":{"kind":"All"},"restriction":{"CastSpell":{"kind":"Any"}},
        "mana":{"Amount":{"amount":{"kind":"Constant","args":1},"color":"Colorless"}}}}"#,
    );
    assert_eq!(ability::effect(&e), Err("shape:add mana".into()));
    assert!(mana::production(&json(r#""CouldProduce""#)).is_none());
}

#[test]
fn a_choice_of_one_colour_twice_refuses() {
    let m = format!(
        r#"{{"ChooseOne":[{},{}]}}"#,
        amount("Red", 1),
        amount("Red", 1)
    );
    assert_eq!(lower(&m, "null"), Err("shape:mana choice".into()));
}

#[test]
fn a_choice_of_zero_mana_refuses() {
    let m = format!(
        r#"{{"ChooseOne":[{},{}]}}"#,
        amount("Red", 0),
        amount("Green", 0)
    );
    assert_eq!(lower(&m, "null"), Err("shape:mana choice".into()));
}

#[test]
fn a_choice_of_two_colours_still_lowers() {
    let m = format!(
        r#"{{"ChooseOne":[{},{}]}}"#,
        amount("Red", 1),
        amount("Green", 1)
    );
    assert_eq!(
        lower(&m, "null"),
        Ok(Effect::AddManaChoice {
            colours: vec![Mana::R, Mana::G],
            amount: 1,
            identity: false,
        })
    );
}

#[test]
fn a_repeated_choice_of_one_colour_twice_refuses() {
    let choice = format!(
        r#"{{"ChooseOne":[{},{}]}}"#,
        amount("Red", 1),
        amount("Red", 1)
    );
    let m = repeat("Once", &constant(2), &choice);
    assert_eq!(lower(&m, "null"), Err("shape:mana choice".into()));
}

#[test]
fn a_repeated_choice_of_zero_mana_refuses() {
    let zero_choice = format!(
        r#"{{"ChooseOne":[{},{}]}}"#,
        amount("Red", 0),
        amount("Green", 0)
    );
    let m = repeat("Once", &constant(2), &zero_choice);
    assert_eq!(lower(&m, "null"), Err("shape:mana choice".into()));

    let unit_choice = format!(
        r#"{{"ChooseOne":[{},{}]}}"#,
        amount("Red", 1),
        amount("Green", 1)
    );
    let zero_repeat = repeat("Once", &constant(0), &unit_choice);
    assert_eq!(
        lower(&zero_repeat, "null"),
        Err("shape:mana repeat amount".into())
    );

    let overflow_choice = format!(
        r#"{{"ChooseOne":[{},{}]}}"#,
        amount("Red", 2),
        amount("Green", 2)
    );
    let overflow = repeat("Once", &constant(200), &overflow_choice);
    assert_eq!(lower(&overflow, "null"), Err("shape:mana amount".into()));
}

/// CR 106.6, 205.3: "cast an Angel spell or activate an ability of an Angel"
/// names one subtype twice and lowers to both halves of it; two different
/// subtypes, a lone ability subtype and a subtype beside a card-type use refuse.
#[test]
fn a_spell_subtype_or_its_sources_ability_lowers_both_halves() {
    let angel = r#"{"kind":"Subtype","args":"Angel"}"#;
    let soldier = r#"{"kind":"Subtype","args":"Soldier"}"#;
    let two = amount("Colorless", 2);
    let either = |a: &str, b: &str| format!(r#"{{"Either":[{},{}]}}"#, cast(a), activate(b));
    let mut want = more_sub(&[(Mana::C, 2)], "Angel");
    if let Effect::AddManaMore(m) = &mut want {
        m.ability_subtype = Some("Angel".to_owned());
    }
    assert_eq!(lower(&two, &either(angel, angel)), Ok(want));
    assert_eq!(
        lower(&two, &either(angel, soldier)),
        Err("shape:mana restriction".into())
    );
    assert_eq!(
        lower(&two, &activate(angel)),
        Err("shape:mana restriction".into())
    );
    let both = format!(r#"{{"Either":[{},{}]}}"#, cast(angel), activate(CREATURE));
    assert_eq!(lower(&two, &both), Err("shape:mana restriction".into()));
}

const OPP_LANDS: &str = r#"{"kind":"Zone","args":{"kind":"Permanent","scope":{"Shared":"Battlefield"},
    "filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Land"},
    {"kind":"ControlledBy","args":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}}]}}}"#;

fn could_ability(colors_only: bool, limits: &str, extra: &str) -> Result<gx_ir::ability::Ability, String> {
    let a = json(&format!(
        r#"{{"kind":"Activated","args":{{"origin":"Ordinary","cost":{{"parts":["TapSymbol"]}},
        "limits":{limits},"announcement":{{"modes":null,"targets":[]}},
        "body":{{"instructions":[{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"AddMana","args":{{
        "players":{{"kind":"One","args":{{"kind":"AbilityController"}}}},"restriction":null,
        "mana":{{"CouldProduce":{{"colors_only":{colors_only},"objects":{OPP_LANDS}}}}}}}}}}}}}{extra}]}}}}}}"#
    ));
    ability::ability(&a)
}

const PLAIN: &str = r#"{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false}"#;

/// CR 106.7, 602.5b: "one mana of any colour a land an opponent controls could
/// produce" is a choice of the five colours, the ability gated by the lands
/// read; "any type" adds colourless.
#[test]
fn a_could_produce_mana_ability_is_gated_by_the_permanents_read() {
    use gx_ir::ability::{Ability, ActCond};
    for (colors_only, n) in [(true, 5), (false, 6)] {
        let Ok(Ability::Activated { limits, body, .. }) = could_ability(colors_only, PLAIN, "")
        else {
            panic!("lowers");
        };
        assert!(matches!(limits.cond, Some(ActCond::CouldProduce(_))));
        let [Effect::AddManaChoice { colours, amount: 1, identity: false }] = body.effects.as_slice()
        else {
            panic!("one choice");
        };
        assert_eq!(colours.len(), n);
    }
}

/// Outside an activated ability the gate has no home: refused by name. So is
/// a second gate on the same ability.
#[test]
fn a_could_produce_production_elsewhere_refuses() {
    let e = json(&format!(
        r#"{{"kind":"AddMana","args":{{"players":{{"kind":"One","args":{{"kind":"AbilityController"}}}},
        "restriction":null,"mana":{{"CouldProduce":{{"colors_only":true,"objects":{OPP_LANDS}}}}}}}}}"#
    ));
    assert_eq!(ability::effect(&e), Err("shape:mana could produce".into()));
    let boast = r#"{"activators":null,"condition":null,"keyword":"Boast","modifiers":[],"once":false,"once_each_turn":true,"sorcery":false}"#;
    assert_eq!(
        could_ability(true, boast, "").err(),
        Some("shape:mana could produce".into())
    );
}

/// CR 607.2, 106.1: "add {B} or one mana of the chosen colour" is a choice of
/// the fixed type and the colour the source chose, of equal amounts; the
/// chosen colour is one member, once, never alone.
#[test]
fn a_fixed_colour_or_the_chosen_colour_lowers() {
    let pair = |a: &str, b: &str| format!(r#"{{"ChooseOne":[{},{}]}}"#, amount(a, 1), amount(b, 1));
    let lowered = lower(&pair("Black", "Chosen"), "null");
    assert_eq!(
        lowered,
        Ok(Effect::AddManaChoice {
            colours: vec![Mana::B, Mana::Chosen],
            amount: 1,
            identity: false,
        })
    );
    let twice = pair("Chosen", "Chosen");
    assert_eq!(lower(&twice, "null"), Err("shape:mana choice".into()));
    let unequal = format!(
        r#"{{"ChooseOne":[{},{}]}}"#,
        amount("Black", 2),
        amount("Chosen", 1)
    );
    assert_eq!(lower(&unequal, "null"), Err("shape:mana choice".into()));
}

fn spent(abilities: bool, op: &str, spells: &str) -> String {
    let body = format!(r#"{{"kind":"Effect","args":{{"result":4294967295,"operation":{op}}}}}"#);
    format!(
        r#"{{"WhenSpent":{{"abilities":{abilities},"this_turn":false,"spells":{spells},
        "body":{{"kind":"Program","args":{{"instructions":[{body}]}}}}}}}}"#
    )
}

fn gain(n: u8, players: &str) -> String {
    let (n, p) = (constant(n), players);
    format!(r#"{{"kind":"GainLife","args":{{"amount":{n},"players":{p}}}}}"#)
}

const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;

fn draw() -> String {
    let n = constant(1);
    format!(r#"{{"kind":"Draw","args":{{"amount":{n},"players":{YOU}}}}}"#)
}

fn dragon() -> String {
    format!(r#"{{"kind":"AllOf","args":[{CREATURE},{{"kind":"Subtype","args":"Dragon"}}]}}"#)
}

/// CR 106.6, 603.7a: a fixed production whose units make a trigger when spent on
/// a creature spell of one subtype (Oracle id 13b96709-0e88-476b-9485-956e682bb818),
/// its body the controller's own effects.
#[test]
fn mana_that_makes_a_trigger_when_spent_lowers() {
    let got = lower(&amount("Green", 1), &spent(false, &gain(2, YOU), &dragon()));
    let Ok(Effect::AddManaWhenSpent(w)) = got else {
        panic!("expected a rider, got {got:?}")
    };
    let ManaWhenSpent { mana, spells, body, .. } = *w;
    assert_eq!((mana, spells), (vec![(Mana::G, 1)], SpentOn::CreatureSubtype("Dragon".into())));
    assert!(matches!(body.effects.as_slice(), [Effect::GainLife(..)]));
}

/// The riders the family keeps refused, each by its own name.
#[test]
fn a_rider_outside_the_table_refuses_by_name() {
    let (m, by) = (amount("Green", 1), "shape:mana when spent");
    assert_eq!(lower(&m, &spent(true, &gain(2, YOU), &dragon())), Err(by.into()));
    let all = spent(false, &gain(2, r#"{"kind":"All"}"#), &dragon());
    assert_eq!(lower(&m, &all), Err(by.into()));
    assert_eq!(
        lower(&m, &spent(false, &gain(2, YOU), r#"{"kind":"Any"}"#)),
        Err("shape:mana rider filter".into())
    );
}

/// The spell filter "a creature spell sharing a creature type with a commander
/// you own" (CR 903.3, 205.3m), with the property and the owner as parameters.
fn shares(property: &str, owner: &str, state: &str) -> String {
    format!(
        r#"{{"kind":"AllOf","args":[{CREATURE},{{"kind":"SharesWithAny","args":{{"property":"{property}",
        "with":{{"kind":"AnyZone","args":{{"kind":"AllOf","args":[{{"kind":"State","args":"{state}"}},
        {{"kind":"OwnedBy","args":{owner}}}]}}}}}}}}]}}"#
    )
}

/// CR 106.6, 903.3, 205.3m (Oracle id b473e293-59e3-4e04-acf2-622604aeb25f): the rider's
/// filter lowers to the one kind; a different property, owner or state does not.
#[test]
fn a_rider_for_a_type_shared_with_your_commander_lowers_or_refuses() {
    let (m, by) = (amount("Green", 1), "shape:mana rider filter");
    let rider = |spells: &str| lower(&m, &spent(false, &gain(2, YOU), spells));
    let Ok(Effect::AddManaWhenSpent(w)) = rider(&shares("CreatureTypes", YOU, "Commander")) else {
        panic!("expected a rider")
    };
    assert_eq!(w.spells, SpentOn::SharesCommanderType);
    let opp = r#"{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}"#;
    for bad in [
        shares("Name", YOU, "Commander"),
        shares("CreatureTypes", opp, "Commander"),
        shares("CreatureTypes", YOU, "Tapped"),
    ] {
        assert_eq!(rider(&bad), Err(by.into()), "{bad}");
    }
}

/// CR 106.6, 202.3 (Oracle id 4bda947d-493f-47a0-b0d2-516a6ef6b2c0): the rider's filter "a
/// spell of mana value 6 or more" lowers to the one kind; another comparison or a
/// property that is not the mana value does not.
#[test]
fn a_rider_for_a_mana_value_lowers_or_refuses() {
    let (m, by) = (amount("Green", 1), "shape:mana rider filter");
    let rider = |spells: &str| lower(&m, &spent(false, &draw(), spells));
    let value = |property: &str, cmp: &str| {
        format!(
            r#"{{"kind":"Property","args":{{"property":"{property}","test":{{"kind":"Compare",
            "args":{{"comparison":"{cmp}","value":{{"kind":"Constant","args":6}}}}}}}}}}"#
        )
    };
    let Ok(Effect::AddManaWhenSpent(w)) = rider(&value("ManaValue", "GreaterOrEqual")) else {
        panic!("expected a rider")
    };
    assert_eq!(w.spells, SpentOn::ManaValueAtLeast(6));
    for bad in [value("ManaValue", "Equal"), value("Power", "GreaterOrEqual")] {
        assert_eq!(rider(&bad), Err(by.into()), "{bad}");
    }
}

/// CR 106.1, 106.6, 903.4f (Oracle id b473e293-59e3-4e04-acf2-622604aeb25f): one mana of
/// the commander's identity with a rider lowers to one unit of any colour, flagged.
#[test]
fn identity_mana_with_a_rider_lowers_flagged() {
    let id = r#""CommanderIdentity""#;
    let got = lower(id, &spent(false, &gain(2, YOU), &dragon()));
    let Ok(Effect::AddManaWhenSpent(w)) = got else {
        panic!("expected a rider, got {got:?}")
    };
    assert_eq!((w.mana, w.identity), (vec![(Mana::Any, 1)], true));
    // Any colour of its own is still refused, and fixed mana is no identity.
    let by = Err("shape:mana rider colour".to_owned());
    assert_eq!(lower(&any_colour(), &spent(false, &gain(2, YOU), &dragon())), by);
    let fixed = lower(&amount("Green", 1), &spent(false, &gain(2, YOU), &dragon()));
    assert!(matches!(fixed, Ok(Effect::AddManaWhenSpent(w)) if !w.identity));
}

fn counters_on_source() -> &'static str {
    r#"{"kind":"CountCounters","args":{"information":"CurrentOrLastKnown","kind":{"Named":"ChargeCounter"},"recipients":{"kind":"Objects","args":{"kind":"One","args":{"kind":"Source"}}}}}"#
}

fn property_of_source(property: &str) -> String {
    format!(
        r#"{{"kind":"ObjectProperty","args":{{"information":"CurrentOrLastKnown","property":"{property}","object":{{"kind":"Source"}}}}}}"#
    )
}

/// CR 106.4, 122.1, 208.1: an amount read from the source's counters, its
/// power or the greatest power of a set is a counted amount, read when the
/// ability resolves.
#[test]
fn an_amount_read_from_the_source_or_a_set_lowers() {
    use gx_ir::arith::Expr;
    use gx_ir::effect::Counter;
    use gx_ir::filter::{ObjRef, Prop};
    use gx_ir::value::Value as Num;
    let counted = |n: Num| Effect::AddManaCounted { mana: Mana::C, per: 1, count: n };
    let m = repeat("Once", counters_on_source(), &amount("Colorless", 1));
    assert_eq!(
        lower(&m, "null"),
        Ok(counted(Num::Expr(Box::new(Expr::CountersOn(Some(Counter::Charge), ObjRef::Source)))))
    );
    let m = repeat("Once", &property_of_source("Power"), &amount("Colorless", 1));
    assert_eq!(
        lower(&m, "null"),
        Ok(counted(Num::Expr(Box::new(Expr::Of(Prop::Power, ObjRef::Source)))))
    );
}

/// Any lowered expression (toughness, mana value, etc.) lowers to a counted
/// mana production; a colour for each unit of a counted read is its own effect.
#[test]
fn any_lowered_amount_produces_counted_mana() {
    use gx_ir::arith::Expr;
    use gx_ir::filter::{ObjRef, Prop};
    use gx_ir::value::Value as Num;
    let counted = |p: Prop| Effect::AddManaCounted {
        mana: Mana::C,
        per: 1,
        count: Num::Expr(Box::new(Expr::Of(p, ObjRef::Source))),
    };
    let m = repeat("Once", &property_of_source("Toughness"), &amount("Colorless", 1));
    assert_eq!(lower(&m, "null"), Ok(counted(Prop::Toughness)));
    let m = repeat("Once", &property_of_source("ManaValue"), &amount("Colorless", 1));
    assert_eq!(lower(&m, "null"), Ok(counted(Prop::ManaValue)));
    let m = repeat("EachUnit", counters_on_source(), &any_colour());
    assert!(matches!(
        lower(&m, "null"),
        Ok(Effect::AddManaCountedEach { colours, .. }) if colours.len() == 5
    ));
}

/// CR 106.1: two or three mana of different colours is one effect that picks
/// no colour twice (not free picks of any colour); four is a choice among the
/// five sets of four; a count outside 2 to 5 refuses by name.
#[test]
fn mana_of_different_colours_never_lowers_free_picks() {
    let m = |n: u8| format!(r#"{{"DifferentColors":{n}}}"#);
    assert_eq!(lower(&m(2), "null"), Ok(Effect::AddManaDifferent(2)));
    assert_eq!(lower(&m(3), "null"), Ok(Effect::AddManaDifferent(3)));
    let Ok(Effect::ChooseAmong(arms)) = lower(&m(4), "null") else {
        panic!("four of five is a choice among the sets");
    };
    assert_eq!(arms.len(), 5);
    assert_eq!(
        lower(&m(6), "null"),
        Err("shape:mana different colours".to_owned())
    );
}

/// CR 106.1, 106.6: two or three mana of different colours that may pay only
/// one kind of spell keeps its one pick and carries the restriction; a count
/// outside 2 or 3 refuses by name.
#[test]
fn restricted_mana_of_different_colours_keeps_its_pick() {
    let walker = cast(r#"{"kind":"CardType","args":"Planeswalker"}"#);
    let m = |n: u8| format!(r#"{{"DifferentColors":{n}}}"#);
    for n in [2u8, 3] {
        let Ok(Effect::AddManaDifferentMore(x)) = lower(&m(n), &walker) else {
            panic!("{n} different colours, restricted");
        };
        assert_eq!(x.mana, vec![(Mana::Any, 1); usize::from(n)]);
        assert_eq!((x.spell, x.ability), (Use::Planeswalker, Use::None));
    }
    assert_eq!(
        lower(&m(4), &walker),
        Err("shape:mana different colours".to_owned())
    );
}
