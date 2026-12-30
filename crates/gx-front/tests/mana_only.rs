//! How mana may be spent (CR 106.6, 118.12) lowers to one `gx_ir::mana::Only`: its filters are those every other
//! reader makes, whatever they are; the compile refuses what the engine can't test.

gx_alloc::install!();

use gx_front::json::parse;
use gx_front::lower::ability;
use gx_ir::effect::{Effect, Mana};
use gx_ir::filter::{CardType, Filter, Supertype};
use gx_ir::keyword::Keyword;
use gx_ir::mana::{ManaMore, Only, Purpose, Sources};

const ARTIFACT: &str = r#"{"kind":"CardType","args":"Artifact"}"#;
const CREATURE: &str = r#"{"kind":"CardType","args":"Creature"}"#;
const CHOSEN: &str = r#"{"kind":"Chosen","args":"CreatureType"}"#;

fn lower(restriction: &str) -> Result<Only, String> {
    let one = r#"{"Amount":{"amount":{"kind":"Constant","args":1},"color":"Colorless"}}"#;
    let you = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
    let e = format!(
        r#"{{"kind":"AddMana","args":{{"players":{you},"restriction":{restriction},"mana":{one}}}}}"#
    );
    match ability::effect(&parse(e.as_bytes()).expect("sample JSON parses"))? {
        Effect::AddManaMore(m) => {
            let ManaMore { mana, only } = *m;
            assert_eq!(mana, [(Mana::C, 1)]);
            Ok(only.expect("a restriction is kept"))
        }
        e => panic!("{e:?}"),
    }
}

fn cast(f: &str) -> String {
    format!(r#"{{"CastSpell":{f}}}"#)
}

fn activate(sources: &str, permanents_only: bool) -> String {
    format!(r#"{{"ActivateAbility":{{"permanents_only":{permanents_only},"sources":{sources}}}}}"#)
}

fn either(a: &str, b: &str) -> String {
    format!(r#"{{"Either":[{a},{b}]}}"#)
}

fn spells(f: Filter) -> Only {
    Only {
        spells: Some(f),
        ..Only::default()
    }
}

/// The filter of the spells, whichever: a property, a supertype, an "or", the type its source chose.
#[test]
fn the_spells_are_any_filter() {
    assert_eq!(lower(&cast(r#"{"kind":"Colorless"}"#)), Ok(spells(Filter::Colourless)));
    let multi = r#"{"kind":"Property","args":{"property":"ColorCount","test":{"kind":"Compare","args":{"comparison":"Greater","value":{"kind":"Constant","args":1}}}}}"#;
    assert_eq!(lower(&cast(multi)), Ok(spells(Filter::Multicoloured)));
    let devoid = cast(r#"{"kind":"HasKeyword","args":{"kind":"Devoid"}}"#);
    assert_eq!(lower(&devoid), Ok(spells(Filter::Keyword(Keyword::Devoid))));
    let legendary = cast(r#"{"kind":"Supertype","args":"Legendary"}"#);
    assert_eq!(lower(&legendary), Ok(spells(Filter::Supertype(Supertype::Legendary))));
    let both = cast(&format!(r#"{{"kind":"AllOf","args":[{CREATURE},{CHOSEN}]}}"#));
    let of_type = Filter::AllOf(vec![Filter::Type(CardType::Creature), Filter::ChosenType]);
    assert_eq!(lower(&both), Ok(spells(of_type)));
}

/// CR 101.2, 106.6: "and that spell can't be countered" beside a limit is part of it; anything else there, or a mark on
/// some of those spells alone, is refused.
#[test]
fn a_limit_may_make_its_spell_uncounterable() {
    let legendary = cast(r#"{"kind":"Supertype","args":"Legendary"}"#);
    let gives = |form: &str, of: &str| {
        let term = format!(
            r#"{{"kind":"Term","args":{{"family":"SpellEffect","form":"{form}","operands":[]}}}}"#
        );
        format!(r#"{{"All":[{legendary},{{"SpentGives":{{"effects":[{term}],"spells":{of}}}}}]}}"#)
    };
    let any = r#"{"kind":"Any"}"#;
    let want = Only {
        uncounterable: true,
        ..spells(Filter::Supertype(Supertype::Legendary))
    };
    assert_eq!(lower(&gives("CantBeCountered", any)), Ok(want));
    for (form, of) in [("CantBeCountered", CREATURE), ("Other", any)] {
        assert_eq!(lower(&gives(form, of)), Err("shape:mana when spent".into()), "{form}");
    }
}

/// CR 109.2, 109.2c: `permanents_only` is whether the sources are those on the battlefield.
#[test]
fn the_sources_of_abilities_have_their_zone() {
    for here in [true, false] {
        let want = Only {
            spells: Some(Filter::Type(CardType::Artifact)),
            abilities: Some(Sources {
                of: Filter::Type(CardType::Artifact),
                any_zone: !here,
            }),
            ..Only::default()
        };
        let (a, b) = (cast(ARTIFACT), activate(ARTIFACT, here));
        assert_eq!(lower(&either(&a, &b)), Ok(want.clone()));
        assert_eq!(lower(&either(&b, &a)), Ok(want));
    }
    let any = lower(&activate(r#"{"kind":"Any"}"#, false)).expect("lowers");
    assert!(any.spells.is_none());
    let any_source = Sources {
        of: Filter::Any,
        any_zone: true,
    };
    assert_eq!(any.abilities, Some(any_source));
}

/// CR 118.12: "can't be spent to cast a nonartifact spell" says which spells it can't, and is not "only artifact
/// spells"; a ban of any other spell or of abilities lowers alike.
#[test]
fn a_ban_names_what_it_bans() {
    let nonartifact = format!(r#"{{"kind":"Not","args":{ARTIFACT}}}"#);
    let ban = lower(&format!(r#"{{"Not":{}}}"#, cast(&nonartifact))).expect("lowers");
    let of = Filter::Not(Box::new(Filter::Type(CardType::Artifact)));
    assert!(ban.not && ban.spells == Some(of) && ban.abilities.is_none());
    assert!(!lower(&cast(&nonartifact)).expect("lowers").not);
    let abilities = lower(&format!(r#"{{"Not":{}}}"#, activate(ARTIFACT, true))).expect("lowers");
    assert!(abilities.not && abilities.spells.is_none() && abilities.abilities.is_some());
}

/// The other costs mana is made for, each by its own name.
#[test]
fn a_purpose_is_a_cost_of_its_own() {
    let purpose = |p: &str| lower(&format!(r#"{{"Purpose":{p}}}"#)).map(|o| o.purposes);
    let colourless = r#"{"CostContaining":{"kind":"Term","args":{"family":"ManaSymbol","form":"ManaCostC","operands":[]}}}"#;
    let creature = format!(r#"{{"TurnFaceUp":{CREATURE}}}"#);
    for (p, want) in [
        (r#""XCost""#, Purpose::XCost),
        (r#""CumulativeUpkeep""#, Purpose::CumulativeUpkeep),
        (r#""Foretell""#, Purpose::Foretell),
        (r#""DisturbCost""#, Purpose::Disturb),
        (r#""ClassLevel""#, Purpose::ClassLevel),
        (r#""UnlockDoor""#, Purpose::UnlockDoor),
        (r#"{"AbilityKeyword":"Equip"}"#, Purpose::Equip),
        (r#"{"AbilityKeyword":"PowerUp"}"#, Purpose::PowerUp),
        (colourless, Purpose::CostWithColourless),
        (&creature, Purpose::TurnFaceUp(Filter::Type(CardType::Creature))),
    ] {
        assert_eq!(purpose(p), Ok(vec![want]), "{p}");
    }
    for p in [r#""Cycling""#, r#"{"AbilityKeyword":"Cycling"}"#] {
        assert_eq!(purpose(p), Err("shape:mana purpose".into()), "{p}");
    }
}

/// Two clauses of one kind, and a member nobody reads.
#[test]
fn a_restriction_with_no_place_refuses() {
    let refused = Err("shape:mana restriction".to_owned());
    assert_eq!(lower(&either(&cast(CREATURE), &cast(ARTIFACT))), refused);
    let twice = either(&activate(CREATURE, true), &activate(CREATURE, true));
    assert_eq!(lower(&twice), refused);
    assert_eq!(lower(r#"{"Not":{"Not":null}}"#), refused);
}
