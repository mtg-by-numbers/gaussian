//! Tests of the stand-in picker.

use super::*;

fn cand(id: &str, primary: usize, mv: u8, id_bits: u8, role: u16, avoid: bool) -> Cand {
    Cand {
        id: id.to_owned(),
        name: id.to_owned(),
        primary: Some(primary),
        mana_value: mv,
        identity: id_bits,
        produces: 0,
        typed: false,
        basic: false,
        legend: primary == 1,
        legal: true,
        role,
        avoid,
    }
}

#[test]
fn classifies_functional_roles_and_avoids_hate_and_parasitic_tribal() {
    let (r, av) = classify_role_and_avoid(Some(6), "", "Exile target creature.", 0);
    assert_ne!(r & role::REMOVAL, 0);
    assert!(!av);

    let (r, av) = classify_role_and_avoid(
        Some(5),
        "",
        "Islands don't untap during their controllers' untap steps.",
        0,
    );
    assert_eq!(r & role::AURA, 0);
    assert!(av);

    let (r, av) = classify_role_and_avoid(Some(7), "", "Exile all multicolored permanents.", 0);
    assert_ne!(r & role::WIPE, 0);
    assert!(av);

    let (r, av) = classify_role_and_avoid(Some(1), "Sliver", "All Slivers have haste.", 0);
    assert!(av);
    assert_eq!(r, 0);

    let (r, av) = classify_role_and_avoid(Some(5), "Aura", "Enchant creature", 0);
    assert_ne!(r & role::AURA, 0);
    assert!(!av);

    let (r, av) = classify_role_and_avoid(Some(0), "", "{T}: Add one mana of any color.", 5);
    assert_ne!(r & role::FIXING_LAND, 0);
    assert!(!av);
}

#[test]
fn pick_prefers_clean_role_matched_stand_in_over_lower_uuid_hate_or_wrong_role() {
    let stock = Stock {
        cands: vec![
            // Lowest UUID: symmetrical hate enchantment at exact MV 3
            cand("0001-hate", 5, 3, 0b10000, 0, true),
            // Next lowest UUID: Aura enchantment at exact MV 3
            cand("0002-aura", 5, 3, 0b10000, role::AURA, false),
            // Clean non-Aura enchantment at MV 4
            cand("0003-clean-ench", 5, 4, 0b10000, 0, false),
            // Lowest UUID instant: 1MV pump (no role)
            cand("0004-pump", 6, 1, 0b00001, 0, false),
            // 2MV targeted removal instant
            cand("0005-removal", 6, 2, 0b00001, role::REMOVAL, false),
        ],
        facts: BTreeMap::new(),
    };
    let used = BTreeSet::new();

    // Non-Aura 3MV enchantment avoids hate (0001) and Aura (0002) -> picks 0003.
    let want_ench = Facts {
        primary: Some(5),
        mana_value: 3,
        identity: 0b10000,
        role: 0,
        avoid: false,
    };
    assert_eq!(
        pick(&stock, want_ench, 0b10000, false, &used).map(|c| c.id.as_str()),
        Some("0003-clean-ench")
    );

    // 1MV targeted removal prefers 2MV removal (0005) over 1MV pump (0004).
    let want_rem = Facts {
        primary: Some(6),
        mana_value: 1,
        identity: 0b00001,
        role: role::REMOVAL,
        avoid: false,
    };
    assert_eq!(
        pick(&stock, want_rem, 0b00001, false, &used).map(|c| c.id.as_str()),
        Some("0005-removal")
    );
}

#[test]
fn pick_falls_back_to_avoid_candidate_when_no_clean_alternative_exists() {
    let stock = Stock {
        cands: vec![cand("0001-only-option", 1, 3, 0b00111, 0, true)],
        facts: BTreeMap::new(),
    };
    let used = BTreeSet::new();
    let want = Facts {
        primary: Some(1),
        mana_value: 3,
        identity: 0b00111,
        role: 0,
        avoid: false,
    };
    assert_eq!(
        pick(&stock, want, 0b00111, true, &used).map(|c| c.id.as_str()),
        Some("0001-only-option")
    );
}
