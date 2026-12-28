//! CR 305.6, 305.7: a basic land type gives its mana ability and takes it away again, but an ability the card itself
//! prints stays. `gx-view::act_sets::printed_lost` tells the type's ability by its shape, so a face that prints the
//! same one beside the type is refused (#7867), and the faces of the pinned release that do are counted.

gx_alloc::install!();
use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_front::json::Value;
use gx_front::{lower, ogram};
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Effect, Mana};
use gx_ir::filter::CardType;

const REASON: &str = "engine:own mana ability like its land type's (#7867)";
const TYPES: [(&str, Mana, &str); 5] = [
    ("Plains", Mana::W, "White"),
    ("Island", Mana::U, "Blue"),
    ("Swamp", Mana::B, "Black"),
    ("Mountain", Mana::R, "Red"),
    ("Forest", Mana::G, "Green"),
];

fn land(subtype: &str, mana: &[Mana]) -> Card {
    let tap = |m: &Mana| Ability::Activated {
        cost: Cost {
            parts: vec![CostPart::Tap],
        },
        limits: Limits::default(),
        body: Body {
            effects: vec![Effect::AddMana(vec![(*m, 1)])],
            ..Default::default()
        },
    };
    Card {
        types: vec![CardType::Land],
        subtypes: vec![subtype.into()],
        abilities: mana.iter().map(tap).collect(),
        ..Card::default()
    }
}

#[test]
fn a_land_that_prints_its_types_own_mana_ability_is_refused() {
    let st = Subtypes::default();
    for (i, (name, mana, _)) in TYPES.iter().enumerate() {
        let other = TYPES[(i + 1) % 5].1;
        let compile = |c: &Card| layout::compile(c, &st).map(|_| ());
        assert_eq!(compile(&land(name, &[*mana, *mana])), Err(REASON.to_owned()));
        assert_eq!(compile(&land(name, &[*mana])), Ok(()));
        assert_eq!(compile(&land(name, &[*mana, other])), Ok(()));
        assert_eq!(compile(&land("Gate", &[*mana, *mana])), Ok(()));
    }
}

/// Whether the ability `a` of the data is `{T}` for one mana of `color`.
fn taps_for(a: &Value, color: &str) -> bool {
    let args = |v: &Value| v.get("args").cloned();
    let Some(x) = args(a).filter(|_| a.get("kind").and_then(Value::str) == Some("Activated")) else {
        return false;
    };
    let parts = x.get("cost").and_then(|c| c.get("parts")).and_then(Value::arr);
    let body = x.get("body").and_then(|b| b.get("instructions")).and_then(Value::arr);
    let ([part], [act]) = (parts.unwrap_or(&[]), body.unwrap_or(&[])) else {
        return false;
    };
    let amount = args(act)
        .and_then(|v| v.get("operation").and_then(args))
        .and_then(|v| v.get("mana").and_then(|m| m.get("Amount")).cloned());
    part.str() == Some("TapSymbol")
        && amount.is_some_and(|m| {
            m.get("color").and_then(Value::str) == Some(color)
                && m.get("amount").and_then(args).and_then(|n| n.int()) == Some(1)
        })
}

#[test]
fn the_faces_that_print_it_are_counted_and_do_not_compile() {
    let Some(dir) = ogram::default_dir() else {
        println!("census: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let mut found = Vec::new();
    rel.faces(|f, _| {
        let of = f.card.get("characteristics");
        let has = |k: &str, w: &str| {
            let list = of.and_then(|c| c.get(k)).and_then(Value::arr);
            list.is_some_and(|l| l.iter().any(|v| v.str() == Some(w)))
        };
        let abilities = f.card.get("abilities").and_then(Value::arr).unwrap_or(&[]);
        let twice = |t: &str, color: &str| has("subtypes", t) && abilities.iter().any(|a| taps_for(a, color));
        if has("card_types", "Land") && TYPES.iter().any(|(t, _, color)| twice(t, color)) {
            found.push(f.oracle_id.clone());
        }
    })
    .expect("the faces decode");
    println!("census: faces that print the mana ability of their own basic land type: {found:?}");
    assert_eq!(found.len(), 5, "{found:?}");
    let run = lower::census_with_tokens_shared(&rel).expect("the faces decode");
    let st = Subtypes::default();
    for l in run.cards.iter().filter(|l| found.contains(&l.oracle_id)) {
        assert_eq!(layout::compile(&l.card, &st).map(|_| ()), Err(REASON.to_owned()), "{}", l.oracle_id);
    }
}
