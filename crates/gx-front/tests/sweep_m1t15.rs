//! The M1T-15 sweep through `lower::judge` (the census path), on the
//! release's own JSON for each Oracle id named beside it: "sacrifice any
//! number of other permanents, then draw that many cards" (183891b0, CR
//! 701.21a, 608.2d).

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;
use gx_ir::filter::{ObjSet, PlayerRef, PlayerSet, Zone};

/// 183891b0 without its third ability (a trigger of the source's own leaving
/// that reads the object it became, which another brief lowers): its keyword
/// and the enters trigger that sacrifices any number of other permanents, then
/// draws that many cards.
const ANY: &str = r#"{"abilities":[{"args":{"kind":"Menace"},"kind":"Keyword"},{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"operation":{"args":{"choose":"AnyNumber","objects":{"args":{"filter":{"args":{"args":{"kind":"Source"},"kind":"SameObject"},"kind":"Not"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"Sacrifice"},"result":0},"kind":"Effect"},{"args":{"operation":{"args":{"amount":{"args":{"args":{"phase":"Before","result":0},"kind":"Transition"},"kind":"CountObjects"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"Draw"},"result":4294967295},"kind":"Effect"}]},"event":{"ZoneChange":{"from":null,"objects":{"args":{"kind":"Source"},"kind":"SameObject"},"to":"Battlefield"}},"intervening_if":null,"limits":{"per_turn":null,"total":null}},"kind":"Triggered"}],"characteristics":{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":3},{"Color":"Black"},{"Color":"Black"}],"power_toughness":[5,6],"subtypes":["Zombie","God"],"supertypes":["Legendary"]}}"#;

fn face_rec(card: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        card: json::parse(card.as_bytes()).expect("sample JSON parses"),
    }
}

/// The census verdict of the face, or `None` with no release.
fn judge(card: &str) -> Option<Result<lower::Lowered, Vec<String>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("sweep_m1t15: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    Some(lower::judge(&schema, &face_rec(card)))
}

/// The effects of the face's first triggered ability.
fn first_trigger(card: &str) -> Option<Vec<Effect>> {
    let l = judge(card)?.expect("the face lowers through the census");
    l.card.abilities.iter().find_map(|a| match a {
        Ability::Triggered { body, .. } => Some(Some(body.effects.clone())),
        _ => None,
    })?
}

/// CR 701.21a, 608.2d: the controller sacrifices any number of other
/// permanents they choose on resolution; the draw counts those sacrificed
/// (CR 608.2c).
#[test]
fn sacrifice_any_number_then_draw_that_many_lowers() {
    let Some(e) = first_trigger(ANY) else { return };
    let [Effect::SacrificeAny { players, set }, Effect::Draw(_, _)] = e.as_slice() else {
        panic!("a sacrifice of any number then a draw, got {e:?}");
    };
    assert_eq!(*players, PlayerSet::One(PlayerRef::You));
    assert!(
        matches!(
            set,
            ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                ..
            }
        ),
        "{set:?}"
    );
}

/// CR 701.21a: any other chooser keeps the refusal of "any number".
#[test]
fn another_chooser_keeps_the_refusal() {
    let each = ANY.replacen(
        r#""players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"Sacrifice""#,
        r#""players":{"kind":"All"}},"kind":"Sacrifice""#,
        1,
    );
    assert_ne!(each, ANY);
    let Some(r) = judge(&each) else { return };
    assert!(r.is_err(), "lowered");
}
