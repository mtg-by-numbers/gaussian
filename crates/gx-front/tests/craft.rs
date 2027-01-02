//! Craft (CR 702.167a, 702.167b, 602.5d): `gx-front::lower::lanes::craft`.

gx_alloc::install!();

use gx_front::fields;
use gx_front::json::{Value, parse};
use gx_front::lower::ability::ability;
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};
use gx_ir::ability::Ability;
use gx_ir::cost::{CostPart, ManaCost, Many};
use gx_ir::effect::{Destination, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::library::{Chosen, Dest, Library};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn pip(form: &str) -> String {
    format!(
        r#"{{"args":{{"family":"ManaSymbol","form":"{form}","operands":[]}},"kind":"Term"}}"#
    )
}

fn generic(n: u32) -> String {
    format!(
        r#"{{"args":{{"family":"ManaSymbol","form":"ManaCostGeneric","operands":[{{"args":{n},"kind":"Integer"}}]}},"kind":"Term"}}"#
    )
}

/// A craft ability: `cost` terms, `count` JSON, a materials term of `form`
/// naming vocabulary `family`/`name`.
fn craft(cost: &[String], count: &str, form: &str, family: &str, name: &str) -> Value {
    json(&format!(
        r#"{{"args":{{"ability":{{"args":{{"cost":{{"args":[{}],"kind":"List"}},"count":{count},"materials":{{"args":{{"family":"Craftable","form":"{form}","operands":[{{"args":{{"family":"{family}","form":"{name}"}},"kind":"Vocabulary"}}]}},"kind":"Term"}}}},"kind":"Craft"}},"label":null,"reminder":true}},"kind":"WithPresentation"}}"#,
        cost.join(",")
    ))
}

/// The material set of filter `f`: your permanents but the source, and your graveyard.
fn materials(f: Filter) -> ObjSet {
    let zone = |zone, filter| ObjSet::Zone {
        zone,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter,
    };
    let other = Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)));
    ObjSet::Union(vec![
        zone(Zone::Battlefield, Filter::AllOf(vec![f.clone(), other])),
        zone(Zone::Graveyard, f),
    ])
}

/// The lowered activated ability of `v`, reading every field of it.
fn lowered(v: &Value) -> Ability {
    let (res, ledger) = fields::armed(v, || ability(v));
    assert!(
        ledger.unread(v).is_empty(),
        "unread fields: {:?}",
        ledger.unread(v)
    );
    res.expect("craft lowers")
}

/// CR 702.167a, 602.5d, 712.11a: "Craft with one artifact {2}{W}" costs the
/// mana, this permanent and one artifact of yours or in your graveyard (never
/// the source), at sorcery speed, and returns the source card transformed.
#[test]
fn craft_one_artifact_lowers_to_exile_self_and_material_then_return_transformed() {
    let cost = [generic(2), pip("ManaCostW")];
    let v = craft(&cost, "null", "IsCardtype", "CardType", "Artifact");
    let Ability::Activated { cost, limits, body } = lowered(&v) else {
        panic!("expected an activated ability");
    };
    assert!(limits.sorcery, "craft is sorcery speed (CR 602.5d)");
    let mana = ManaCost {
        generic: 2,
        pips: [1, 0, 0, 0, 0, 0],
        ..ManaCost::default()
    };
    let art = Filter::Type(CardType::Artifact);
    assert_eq!(
        cost.parts,
        vec![
            CostPart::Mana(mana),
            CostPart::Move {
                set: ObjSet::One(ObjRef::Source),
                count: 1,
                to: Destination::Exile,
            },
            CostPart::Move {
                set: materials(art),
                count: 1,
                to: Destination::Exile,
            },
        ]
    );
    let [Effect::Library(put)] = body.effects.as_slice() else {
        panic!("expected one library effect, got {:?}", body.effects);
    };
    assert_eq!(
        **put,
        Library::Put {
            from: Chosen::Set(ObjSet::Zone {
                zone: Zone::Exile,
                players: None,
                filter: Filter::SameObject(ObjRef::SourceCard),
            }),
            to: Dest::BattlefieldTurned(gx_ir::library::Turned::Transformed),
            tapped: false,
            controller: PlayerRef::OwnerOf(ObjRef::SourceCard),
        }
    );
}

/// CR 601.2b, 702.167a: "craft with four or more" announces how many, four at least; any other comparison
/// refuses by shape.
#[test]
fn craft_with_four_or_more_announces_its_materials() {
    let of = |op: &str| {
        let count = format!(r#"["{op}",{{"args":4,"kind":"Constant"}}]"#);
        craft(&[generic(3)], &count, "IsCardtype", "CardType", "Artifact")
    };
    let Ability::Activated { cost, .. } = lowered(&of("GreaterOrEqual")) else {
        panic!("expected an activated ability");
    };
    let one = CostPart::Move {
        set: materials(Filter::Type(CardType::Artifact)),
        count: 1,
        to: Destination::Exile,
    };
    let many = CostPart::Announced {
        many: Many::Least(4),
        part: Box::new(one),
    };
    assert_eq!(cost.parts.last(), Some(&many));
    let less = ability(&of("LessOrEqual"));
    assert_eq!(less.expect_err("must refuse"), "shape:craft count");
}

/// CR 702.167a: the real craft cards of the release lower.
#[test]
fn real_craft_cards_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("craft: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let index = Index::open(&rel).expect("lowered cache index");
    for id in [
        "2420828e-b886-42d3-81ba-8ee81b6e1eb8",
        "3feedc63-173e-4713-8e96-8f1c9576055f",
        "7cad43df-31c9-47b5-bc05-4a0f6544b396",
        "1ac3e4bc-1678-4280-a071-3dbc8ef4a2bf",
    ] {
        let card = index.lower_one(id).expect("lowers").expect("a card");
        let dbg = format!("{:?}", card.card.abilities);
        assert!(
            dbg.contains("BattlefieldTurned(Transformed)"),
            "{id}: expected a transformed return in {dbg}"
        );
    }
}
