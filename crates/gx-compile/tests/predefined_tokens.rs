//! The predefined tokens of CR 111.10 as the pinned release makes them from real
//! cards (a recipe whose words are `Rules`), lowered and compiled, against what
//! 111.10a to 111.10x say: cost, effect, sorcery speed (only Map, Junk and
//! Mutagen have it) and the restriction on mana (Powerstone, Vibranium). Incubator
//! (111.10i) has no such recipe in the release, and neither it nor Lander (111.10u)
//! has a sorcery-speed rule. Needs the release; without it the test prints why.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::tokens;
use gx_front::json::Value;
use gx_front::lower::ability::effects_of;
use gx_front::ogram;
use gx_ir::ability::Ability;
use gx_ir::cost::CostPart;
use gx_ir::effect::Effect;
use gx_ir::tokens::{CreateTokens, TokenFace};
use std::collections::BTreeMap;

/// One printed ability: the cost as `generic mana`, `T`, `S` (sacrifice this),
/// `D` (discard a card); whether it is sorcery-speed; words its lowered form
/// holds. A cost of `-` is a static, keyword or trigger.
type Ab = (&'static str, bool, &'static [&'static str]);
/// (token name, card type, colours, abilities) from the rule text.
type Want = (&'static str, &'static str, &'static str, &'static [Ab]);

const ANY5: &str = "AddManaChoice { colours: [W, U, B, R, G], amount: 1";
const ROLE: &str = "Enchant";
const WANT: &[Want] = &[
    ("Treasure Token", "Artifact", "[]", &[("T S", false, &[ANY5])]), // 111.10a
    ("Food Token", "Artifact", "[]", &[("2 T S", false, &["GainLife(One(You), Fixed(3))"])]), // b
    ("Gold Token", "Artifact", "[]", &[("S", false, &[ANY5])]),       // c
    ("Walker", "Creature", "[B]", &[]),                               // d
    ("Shard Token", "Enchantment", "[]", &[("2 S", false, &["Scry(You, Fixed(1))", "Draw"])]), // e
    ("Clue Token", "Artifact", "[]", &[("2 S", false, &["Draw(One(You), Fixed(1))"])]), // f
    ("Blood Token", "Artifact", "[]", &[("1 T D S", false, &["Draw(One(You), Fixed(1))"])]), // g
    ("Powerstone Token", "Artifact", "[]", &[("T", false, &["mana: [(C, 1)]", "spell: Artifact", "prohibition: true"])]), // h
    ("Cursed", "Enchantment", "[]", &[("-", false, &[ROLE]), ("-", false, &["SetBasePt(1, 1)"])]), // j
    ("Monster", "Enchantment", "[]", &[("-", false, &[ROLE]), ("-", false, &["Fixed(1)", "GrantKeyword(Trample)"])]), // k
    ("Royal", "Enchantment", "[]", &[("-", false, &[ROLE]), ("-", false, &["Fixed(1)", "GrantKeyword(Ward("])]), // m
    ("Sorcerer", "Enchantment", "[]", &[("-", false, &[ROLE]), ("-", false, &["Fixed(1)", "GrantAbility(Triggered { event: Attacks", "Scry(You, Fixed(1))"])]), // n
    ("Virtuous", "Enchantment", "[]", &[("-", false, &[ROLE]), ("-", false, &["PumpExpr", "Type(Enchantment), Controller(You)"])]), // p
    ("Wicked", "Enchantment", "[]", &[("-", false, &[ROLE]), ("-", false, &["Pump { power: Fixed(1)"]), ("-", false, &["Triggered", "from: Some(Battlefield), to: Graveyard", "LoseLife(Opponents(You), Fixed(1))"])]), // q
    ("Young Hero", "Enchantment", "[]", &[("-", false, &[ROLE]), ("-", false, &["GrantAbility(Triggered { event: Attacks", "Compare(Toughness, Le, Fixed(3))", "AddCounters", "PlusOne"])]), // r
    ("Map Token", "Artifact", "[]", &[("1 T S", true, &["Explore(Target(0))", "Controller(You)"])]), // s
    ("Junk Token", "Artifact", "[]", &[("T S", true, &["ExilePlayable", "n: Fixed(1)", "until: ThisTurn"])]), // t
    ("Lander Token", "Artifact", "[]", &[("2 T S", false, &["Search", "Basic", "tapped: true", "Shuffle"])]), // u
    ("Mutagen Token", "Artifact", "[]", &[("1 T S", true, &["AddCounters", "PlusOne", "Fixed(1)"])]), // v
    ("Vibranium Token", "Artifact", "[]", &[("-", false, &["Indestructible"]), ("T", false, &["mana: [(C, 1)]", "spell: Artifact", "prohibition: true"])]), // w
    ("Heartwood Token", "Artifact", "[R, G]", &[("T", false, &["AddManaChoice { colours: [R, G], amount: 1"])]), // x
];

fn made(e: &Effect) -> Option<&CreateTokens> {
    match e {
        Effect::CreateTokens(k)
        | Effect::CreateTokensTapped(k)
        | Effect::CreateTokensAttached(k, ..)
        | Effect::CreateTokensAttacking(k, ..)
        | Effect::CreateTokensSized(k, ..)
        | Effect::CreateTokensBlocking(k, ..) => Some(k),
        _ => None,
    }
}

/// Every `CreateTokens` effect object of a card's reading.
fn creates<'a>(v: &'a Value, out: &mut Vec<&'a Value>) {
    match v {
        Value::Obj(m) => {
            if v.get("kind").and_then(Value::str) == Some("CreateTokens") {
                out.push(v);
            }
            m.iter().for_each(|(_, c)| creates(c, out));
        }
        Value::Arr(a) => a.iter().for_each(|c| creates(c, out)),
        _ => {}
    }
}

/// The cost of an activated ability in `WANT`'s notation.
fn cost_text(parts: &[CostPart]) -> String {
    let p: Vec<String> = parts
        .iter()
        .map(|p| match p {
            CostPart::Mana(m) => m.generic.to_string(),
            CostPart::Tap => "T".into(),
            CostPart::Sacrifice { .. } => "S".into(),
            CostPart::Discard { .. } => "D".into(),
            other => format!("{other:?}"),
        })
        .collect();
    p.join(" ")
}

/// Each release recipe the rules define, by name, from the first card that makes it.
fn release_tokens() -> Option<BTreeMap<String, TokenFace>> {
    let Some(dir) = ogram::default_dir() else {
        println!("predefined-tokens: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let mut out = BTreeMap::new();
    rel.faces(|f, _| {
        let mut found = Vec::new();
        creates(&f.card, &mut found);
        for c in found {
            let toks = c.get("args").and_then(|a| a.get("tokens")).and_then(Value::arr).unwrap_or(&[]);
            let Ok(es) = effects_of(c) else { continue };
            let ks: Vec<&CreateTokens> = es.iter().filter_map(made).collect();
            if ks.len() != toks.len() {
                continue;
            }
            for (k, t) in ks.iter().zip(toks) {
                if t.get("words").and_then(Value::str) == Some("Rules") {
                    out.entry(k.face.name()).or_insert_with(|| k.face.clone());
                }
            }
        }
    })
    .expect("the faces decode");
    Some(out)
}

#[test]
fn every_predefined_token_the_release_makes_plays_as_111_10_says() {
    let Some(have) = release_tokens() else { return };
    let st = Subtypes::default();
    for (name, ty, colours, abs) in WANT {
        let f = have.get(*name).unwrap_or_else(|| panic!("{name}: no release recipe"));
        assert_eq!(format!("{:?}", f.types), format!("[{ty}]"), "{name} type");
        assert_eq!(format!("{:?}", f.colours), *colours, "{name} colours");
        assert_eq!(f.abilities.len(), abs.len(), "{name} abilities: {:?}", f.abilities);
        let mut activated = Vec::new();
        for (a, (cost, sorcery, has)) in f.abilities.iter().zip(*abs) {
            let dbg = format!("{a:?}");
            for h in *has {
                assert!(dbg.contains(h), "{name}: {h} not in {dbg}");
            }
            if let Ability::Activated { cost: c, limits, .. } = a {
                assert_eq!(cost_text(&c.parts), *cost, "{name} cost");
                assert_eq!(limits.sorcery, *sorcery, "{name} sorcery speed");
                assert!(!limits.once && !limits.once_each_turn && limits.cond.is_none(), "{name}");
                // "Add one mana of any colour" compiles to a row for each colour.
                let rows = dbg
                    .split_once("AddManaChoice { colours: [")
                    .map_or(1, |(_, r)| r.split(']').next().unwrap_or("").split(',').count());
                let mana = dbg.contains("AddMana");
                activated.extend((0..rows).map(|_| (cost_text(&c.parts), *sorcery, mana)));
            } else {
                assert_eq!(*cost, "-", "{name} is no activated ability");
            }
        }
        // The compiled row plays the same: its activated abilities in order.
        let row = tokens::face(f, &st).unwrap_or_else(|e| panic!("{name}: {e}")).row;
        assert_eq!(row.abilities.len(), activated.len(), "{name} compiled abilities");
        for (r, (cost, sorcery, mana)) in row.abilities.iter().zip(&activated) {
            let generic = cost.split(' ').find_map(|p| p.parse::<u8>().ok()).unwrap_or(0);
            assert_eq!(r.cost[gx_prog::spell::GENERIC], generic, "{name} compiled cost");
            assert_eq!(r.tap, cost.contains('T'), "{name} compiled tap");
            assert_eq!(r.sorcery, *sorcery, "{name} compiled sorcery speed");
            assert_eq!(r.mana, *mana, "{name} compiled mana ability");
        }
    }
}
