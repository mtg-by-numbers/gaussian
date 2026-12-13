//! Snow mana symbol `{S}` lowering (CR 107.4h, 202.3; issue #3944).

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::cost::{CostPart, ManaCost};
use gx_front::json::parse;
use gx_front::lower::ability::{cost, mana_cost};
use gx_front::lower::{self, LOWERED};
use gx_front::ogram::{self, Release};

/// A snow artifact creature costing `{S}`.
const SNOW_SPELL_ID: &str = "29b925e9-1e98-471c-9b23-e0372ac86485";
/// A snow creature with a `{S}` activated pump ability.
const SNOW_ACTIVATE_ID: &str = "1bbcfbad-c4c5-4818-b73c-26d83f7fa22c";
/// A snow creature with a `{S}` regeneration ability.
const SNOW_REGEN_ID: &str = "89f87341-c18f-4dc7-ba2e-81305383231e";
/// A snow artifact costing `{S}`.
const SNOW_ARTIFACT_ID: &str = "ec463bde-dadf-4044-8e41-71338fd4d62f";

fn release() -> Option<Release> {
    let Some(dir) = ogram::default_dir() else {
        println!("snow_mana: SKIP: {}", ogram::ABSENT);
        return None;
    };
    Some(Release::open(&dir).expect("the pinned release checks"))
}

#[test]
fn snow_symbol_lowers_in_mana_cost() {
    let syms = parse(br#"["Snow"]"#).unwrap();
    let mc = mana_cost(&syms).expect("ManaSymbol::Snow should lower");
    assert_eq!(
        mc,
        ManaCost {
            snow: 1,
            ..ManaCost::default()
        }
    );
    assert_eq!(mc.value(), 1);
    assert_eq!(mc.colour_mask(), 0);
}

#[test]
fn mixed_cost_with_snow_pips_counts_mv_and_preserves_colours() {
    let syms = parse(br#"[{"Generic":2},{"Color":"Blue"},"Snow","Snow"]"#).unwrap();
    let mc = mana_cost(&syms).expect("mixed snow mana cost lowers");
    assert_eq!(mc.generic, 2);
    assert_eq!(mc.pips, [0, 1, 0, 0, 0, 0]);
    assert_eq!(mc.snow, 2);
    assert_eq!(mc.value(), 5);
    assert_eq!(mc.colour_mask(), 1 << 1);
}

#[test]
fn snow_symbol_lowers_in_activated_cost_part() {
    let raw = parse(br#"{"parts":[{"Mana":["Snow"]},"TapSymbol"]}"#).unwrap();
    let c = cost(&raw).expect("activated cost with {S} should lower");
    assert_eq!(
        c.parts,
        vec![
            CostPart::Mana(ManaCost {
                snow: 1,
                ..ManaCost::default()
            }),
            CostPart::Tap,
        ]
    );
}

#[test]
fn snow_symbol_is_listed_as_lowered() {
    assert!(LOWERED.contains(&"ManaSymbol::Snow"));
}

#[test]
fn sample_snow_oracle_cards_lower_snow_pips() {
    let Some(rel) = release() else { return };
    let verdicts = lower::verdicts_shared(&rel).expect("verdicts");
    for id in [
        SNOW_SPELL_ID,
        SNOW_ACTIVATE_ID,
        SNOW_REGEN_ID,
        SNOW_ARTIFACT_ID,
    ] {
        let reasons = verdicts.get(id).cloned().unwrap_or_default();
        assert!(
            !reasons.iter().any(|r| r == "ManaSymbol::Snow"),
            "{id} still refused with ManaSymbol::Snow: {reasons:?}"
        );
    }
    let lowered = lower::cached_shared(&rel).expect("cached");
    let find = |id: &str| {
        lowered
            .iter()
            .find(|l| l.oracle_id == id)
            .unwrap_or_else(|| panic!("{id} should lower"))
    };

    let spell = find(SNOW_SPELL_ID);
    let spell_cost = spell.card.cost.expect("snow spell has mana cost");
    assert_eq!(spell_cost.snow, 1);
    assert_eq!(spell_cost.value(), 1);
    assert_eq!(spell_cost.colour_mask(), 0);

    let act = find(SNOW_ACTIVATE_ID);
    let has_snow_act = act.card.abilities.iter().any(|a| {
        matches!(a, Ability::Activated { cost, .. }
            if cost.parts.iter().any(|p| matches!(p, CostPart::Mana(m) if m.snow == 1)))
    });
    assert!(
        has_snow_act,
        "{SNOW_ACTIVATE_ID} should have a {{S}} activated ability"
    );
}
