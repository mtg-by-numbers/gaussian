//! The format rows equal the docs, both ways:
//!
//! - every rule-map row of `docs/rules/*.md` homed in `gx-prog::format` (or the
//!   format table) and not `deferred` or `definition` is in `format::BUILT` or
//!   `format::NOT_BUILT`, and every listed cell is such a row;
//! - every row's cites are CR ids at the pin (`tools/spike/cr-ids.txt`);
//! - every row equals the implemented-table below, row for row and column for
//!   column. 13 and 15 give the columns but no numbers; this table is the one
//!   the handoff gives the docs, and the check moves to the doc once it lands.

gx_alloc::install!();

use gx_prog::format::{
    BUILT, FIELDS, FORMATS, FormatId, FreeMulligan, Multiplayer, NOT_BUILT, format,
};

const RULE_DOCS: &[(&str, &str)] = &[
    (
        "100-105-general.md",
        include_str!("../../../docs/rules/100-105-general.md"),
    ),
    (
        "106-mana.md",
        include_str!("../../../docs/rules/106-mana.md"),
    ),
    (
        "107-108-numbers-cards.md",
        include_str!("../../../docs/rules/107-108-numbers-cards.md"),
    ),
    (
        "109-111-objects-permanents-tokens.md",
        include_str!("../../../docs/rules/109-111-objects-permanents-tokens.md"),
    ),
    (
        "112-spells.md",
        include_str!("../../../docs/rules/112-spells.md"),
    ),
    (
        "113-abilities.md",
        include_str!("../../../docs/rules/113-abilities.md"),
    ),
    (
        "114-emblems.md",
        include_str!("../../../docs/rules/114-emblems.md"),
    ),
    (
        "115-targets.md",
        include_str!("../../../docs/rules/115-targets.md"),
    ),
    (
        "116-117-special-actions-priority.md",
        include_str!("../../../docs/rules/116-117-special-actions-priority.md"),
    ),
    (
        "118-costs.md",
        include_str!("../../../docs/rules/118-costs.md"),
    ),
    (
        "119-life.md",
        include_str!("../../../docs/rules/119-life.md"),
    ),
    (
        "120-damage.md",
        include_str!("../../../docs/rules/120-damage.md"),
    ),
    (
        "121-drawing.md",
        include_str!("../../../docs/rules/121-drawing.md"),
    ),
    (
        "122-123-counters-stickers.md",
        include_str!("../../../docs/rules/122-123-counters-stickers.md"),
    ),
    (
        "200-213-parts-of-a-card.md",
        include_str!("../../../docs/rules/200-213-parts-of-a-card.md"),
    ),
    (
        "300-310-card-types.md",
        include_str!("../../../docs/rules/300-310-card-types.md"),
    ),
    (
        "311-315-nontraditional-card-types.md",
        include_str!("../../../docs/rules/311-315-nontraditional-card-types.md"),
    ),
    (
        "400-408-zones.md",
        include_str!("../../../docs/rules/400-408-zones.md"),
    ),
    (
        "500-505-turn-beginning-main.md",
        include_str!("../../../docs/rules/500-505-turn-beginning-main.md"),
    ),
    (
        "506-combat-phase.md",
        include_str!("../../../docs/rules/506-combat-phase.md"),
    ),
    (
        "507-508-declare-attackers.md",
        include_str!("../../../docs/rules/507-508-declare-attackers.md"),
    ),
    (
        "509-declare-blockers.md",
        include_str!("../../../docs/rules/509-declare-blockers.md"),
    ),
    (
        "510-511-combat-damage.md",
        include_str!("../../../docs/rules/510-511-combat-damage.md"),
    ),
    (
        "512-514-ending-phase.md",
        include_str!("../../../docs/rules/512-514-ending-phase.md"),
    ),
    (
        "600-601-casting.md",
        include_str!("../../../docs/rules/600-601-casting.md"),
    ),
    (
        "602-activating.md",
        include_str!("../../../docs/rules/602-activating.md"),
    ),
    (
        "603-triggered-abilities.md",
        include_str!("../../../docs/rules/603-triggered-abilities.md"),
    ),
    (
        "604-static-abilities.md",
        include_str!("../../../docs/rules/604-static-abilities.md"),
    ),
    (
        "605-606-mana-loyalty-abilities.md",
        include_str!("../../../docs/rules/605-606-mana-loyalty-abilities.md"),
    ),
    (
        "607-linked-abilities.md",
        include_str!("../../../docs/rules/607-linked-abilities.md"),
    ),
    (
        "608-resolving.md",
        include_str!("../../../docs/rules/608-resolving.md"),
    ),
    (
        "609-610-effects.md",
        include_str!("../../../docs/rules/609-610-effects.md"),
    ),
    (
        "611-612-continuous-and-text.md",
        include_str!("../../../docs/rules/611-612-continuous-and-text.md"),
    ),
    (
        "613-layers.md",
        include_str!("../../../docs/rules/613-layers.md"),
    ),
    (
        "614-616-replacement-prevention.md",
        include_str!("../../../docs/rules/614-616-replacement-prevention.md"),
    ),
    (
        "700-general.md",
        include_str!("../../../docs/rules/700-general.md"),
    ),
    (
        "701-choices-and-faces.md",
        include_str!("../../../docs/rules/701-choices-and-faces.md"),
    ),
    (
        "701-counters-and-marks.md",
        include_str!("../../../docs/rules/701-counters-and-marks.md"),
    ),
    (
        "701-information.md",
        include_str!("../../../docs/rules/701-information.md"),
    ),
    (
        "701-moving-cards.md",
        include_str!("../../../docs/rules/701-moving-cards.md"),
    ),
    (
        "702-a-combat-damage.md",
        include_str!("../../../docs/rules/702-a-combat-damage.md"),
    ),
    (
        "702-a-costs.md",
        include_str!("../../../docs/rules/702-a-costs.md"),
    ),
    (
        "702-a-evasion.md",
        include_str!("../../../docs/rules/702-a-evasion.md"),
    ),
    (
        "702-a-replacement.md",
        include_str!("../../../docs/rules/702-a-replacement.md"),
    ),
    (
        "702-a-static.md",
        include_str!("../../../docs/rules/702-a-static.md"),
    ),
    (
        "702-a-triggered.md",
        include_str!("../../../docs/rules/702-a-triggered.md"),
    ),
    (
        "702-a-zone-permissions.md",
        include_str!("../../../docs/rules/702-a-zone-permissions.md"),
    ),
    (
        "702-b-activated.md",
        include_str!("../../../docs/rules/702-b-activated.md"),
    ),
    (
        "702-b-costs.md",
        include_str!("../../../docs/rules/702-b-costs.md"),
    ),
    (
        "702-b-faces.md",
        include_str!("../../../docs/rules/702-b-faces.md"),
    ),
    (
        "702-b-multiplayer.md",
        include_str!("../../../docs/rules/702-b-multiplayer.md"),
    ),
    (
        "702-b-state.md",
        include_str!("../../../docs/rules/702-b-state.md"),
    ),
    (
        "702-b-statics.md",
        include_str!("../../../docs/rules/702-b-statics.md"),
    ),
    (
        "702-b-triggers.md",
        include_str!("../../../docs/rules/702-b-triggers.md"),
    ),
    (
        "702-b-zones.md",
        include_str!("../../../docs/rules/702-b-zones.md"),
    ),
    (
        "703-704-turn-and-state-based-actions.md",
        include_str!("../../../docs/rules/703-704-turn-and-state-based-actions.md"),
    ),
    (
        "705-706-coins-and-dice.md",
        include_str!("../../../docs/rules/705-706-coins-and-dice.md"),
    ),
    (
        "707-copying.md",
        include_str!("../../../docs/rules/707-copying.md"),
    ),
    (
        "708-face-down.md",
        include_str!("../../../docs/rules/708-face-down.md"),
    ),
    (
        "709-711-split-flip-leveler.md",
        include_str!("../../../docs/rules/709-711-split-flip-leveler.md"),
    ),
    (
        "712-713-double-faced.md",
        include_str!("../../../docs/rules/712-713-double-faced.md"),
    ),
    (
        "714-722-card-frames.md",
        include_str!("../../../docs/rules/714-722-card-frames.md"),
    ),
    (
        "723-729-control-designations-subgames.md",
        include_str!("../../../docs/rules/723-729-control-designations-subgames.md"),
    ),
    (
        "730-731-merge-day-night.md",
        include_str!("../../../docs/rules/730-731-merge-day-night.md"),
    ),
    (
        "732-733-shortcuts-illegal-actions.md",
        include_str!("../../../docs/rules/732-733-shortcuts-illegal-actions.md"),
    ),
    (
        "800-multiplayer.md",
        include_str!("../../../docs/rules/800-multiplayer.md"),
    ),
    (
        "801-805-multiplayer-options.md",
        include_str!("../../../docs/rules/801-805-multiplayer-options.md"),
    ),
    (
        "806-811-multiplayer-variants.md",
        include_str!("../../../docs/rules/806-811-multiplayer-variants.md"),
    ),
    (
        "900-902-casual-variants.md",
        include_str!("../../../docs/rules/900-902-casual-variants.md"),
    ),
    (
        "903-commander.md",
        include_str!("../../../docs/rules/903-commander.md"),
    ),
    (
        "904-905-archenemy-conspiracy.md",
        include_str!("../../../docs/rules/904-905-archenemy-conspiracy.md"),
    ),
];

const CR_IDS: &str = include_str!("../../../tools/spike/cr-ids.txt");

/// The format table as implemented (CR numbers cited in `Format::cites`).
const IMPLEMENTED: &str = "
| Format | Row | Deck | Copies | Sideboard | Life 2 / multi | Hand | Commanders | Planeswalker | Colourless basics | Commander damage | Free mulligan | Two-seat first draw | Seats | Multiplayer | Outside game | Legality field |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Commander | 0 | 100 to 100 | 1 | 0 | 40 / 40 | 7 | 1 to 2 | no | no | 21 | multiplayer | skipped | 2 to 8 | Free-for-All | no | Commander |
| Brawl | 1 | 60 to 60 | 1 | 0 | 25 / 30 | 7 | 1 to 2 | yes | yes | none | always | skipped | 2 to 8 | Free-for-All | no | Commander |
| Legacy | 2 | 60 to any | 4 | 15 | 20 / 20 | 7 | none | - | - | - | multiplayer | skipped | 2 to 8 | Free-for-All | yes | Legacy |
| Vintage | 3 | 60 to any | 4 | 15 | 20 / 20 | 7 | none | - | - | - | multiplayer | skipped | 2 to 8 | Free-for-All | yes | Vintage |
| Pauper | 4 | 60 to any | 4 | 15 | 20 / 20 | 7 | none | - | - | - | multiplayer | skipped | 2 to 8 | Free-for-All | yes | Pauper |
| Modern | 5 | 60 to any | 4 | 15 | 20 / 20 | 7 | none | - | - | - | multiplayer | skipped | 2 to 8 | Free-for-All | yes | Modern |
| Pioneer | 6 | 60 to any | 4 | 15 | 20 / 20 | 7 | none | - | - | - | multiplayer | skipped | 2 to 8 | Free-for-All | yes | Pioneer |
| Standard | 7 | 60 to any | 4 | 15 | 20 / 20 | 7 | none | - | - | - | multiplayer | skipped | 2 to 8 | Free-for-All | yes | Standard |
";

fn cells(line: &str) -> Vec<&str> {
    line.trim()
        .trim_matches('|')
        .split('|')
        .map(str::trim)
        .collect()
}

fn yes(b: bool) -> &'static str {
    if b { "yes" } else { "no" }
}

/// One row rendered in the implemented table's words.
fn render(f: &gx_prog::format::Format) -> Vec<String> {
    let field = FIELDS
        .iter()
        .find(|(x, _)| *x == f.legality)
        .map(|(_, n)| *n)
        .expect("assigned field");
    let max = f.deck_max.map_or("any".to_string(), |m| m.to_string());
    let (cmdrs, pw, basics, dmg) = match f.commander {
        Some(c) => (
            format!("1 to {}", c.max),
            yes(c.planeswalker).to_string(),
            yes(c.colourless_basics).to_string(),
            c.damage_threshold
                .map_or("none".to_string(), |t| t.to_string()),
        ),
        None => ("none".into(), "-".into(), "-".into(), "-".into()),
    };
    vec![
        f.name.to_string(),
        (f.id as u8).to_string(),
        format!("{} to {}", f.deck_min, max),
        f.copies.to_string(),
        f.sideboard.to_string(),
        format!("{} / {}", f.life_two, f.life_multi),
        f.hand.to_string(),
        cmdrs,
        pw,
        basics,
        dmg,
        match f.free_mulligan {
            FreeMulligan::Multiplayer => "multiplayer".into(),
            FreeMulligan::Always => "always".into(),
        },
        if f.two_player_skips_first_draw {
            "skipped"
        } else {
            "drawn"
        }
        .into(),
        format!("{} to {}", f.seats_min, f.seats_max),
        match f.multiplayer {
            Multiplayer::FreeForAll => "Free-for-All".into(),
        },
        yes(f.outside_game).into(),
        field.to_string(),
    ]
}

#[test]
fn rows_equal_the_implemented_table_both_ways() {
    let rows: Vec<Vec<&str>> = IMPLEMENTED
        .lines()
        .filter(|l| l.starts_with("| ") && !l.starts_with("| Format"))
        .map(cells)
        .collect();
    assert_eq!(rows.len(), FORMATS.len(), "rows vs FORMATS");
    for (i, (row, f)) in rows.iter().zip(FORMATS.iter()).enumerate() {
        assert_eq!(f.id as usize, i, "{} is out of FormatId order", f.name);
        assert_eq!(*row, render(f), "{}", f.name);
    }
    assert_eq!(FORMATS[0].id, FormatId::Commander, "Commander first");
}

#[test]
fn every_row_cites_ids_at_the_pin() {
    let ids: Vec<&str> = CR_IDS.lines().filter(|l| !l.starts_with('#')).collect();
    for f in &FORMATS {
        assert!(!f.cites.is_empty(), "{} cites nothing", f.name);
        for c in f.cites {
            assert!(
                ids.contains(c),
                "{} cites {c}, not a CR id at the pin",
                f.name
            );
        }
    }
}

/// Rule-map cells homed here: home starts with `gx-prog::format`, or is the
/// format table under `gx-prog::table`; mechanism not deferred or definition.
fn homed() -> Vec<(&'static str, &'static str)> {
    let mut out = Vec::new();
    for (doc, text) in RULE_DOCS {
        for line in text.lines() {
            let c = cells(line);
            if c.len() < 5 || !c[0].starts_with(|ch: char| ch.is_ascii_digit()) {
                continue;
            }
            let home = c[2];
            let here = home.starts_with("`gx-prog::format`")
                || home.starts_with("`gx-prog::table` format table");
            let mech = c[3].trim_matches('`');
            if here && mech != "deferred" && mech != "definition" {
                out.push((c[0], *doc));
            }
        }
    }
    out
}

#[test]
fn rule_map_homes_equal_the_built_lists_both_ways() {
    let homed = homed();
    for (id, doc) in &homed {
        assert!(
            BUILT.contains(id) || NOT_BUILT.contains(id),
            "{doc}: {id} is homed in gx-prog::format but not in BUILT or NOT_BUILT"
        );
    }
    for id in BUILT.iter().chain(NOT_BUILT) {
        assert!(
            homed.iter().any(|(h, _)| h == id),
            "{id} is listed but no rule map homes it in gx-prog::format"
        );
    }
    for id in BUILT {
        assert!(!NOT_BUILT.contains(id), "{id} is in both lists");
    }
}

#[test]
fn row_lookup_allocates_nothing() {
    let armed = gx_alloc::check::arm();
    for i in 0..=255u8 {
        if let Some(f) = format(i) {
            assert_eq!(f.id as u8, i);
            std::hint::black_box((
                f.life(4),
                f.first_mulligan_free(2),
                f.starting_player_draws(2),
            ));
            std::hint::black_box((f.seats_ok(4), f.damage_threshold()));
        }
    }
    assert_eq!(armed.disarm(), 0);
    assert!(format(FORMATS.len() as u8).is_none());
}

#[test]
fn seat_dependent_columns() {
    let c = &FORMATS[FormatId::Commander as usize];
    let b = &FORMATS[FormatId::Brawl as usize];
    let l = &FORMATS[FormatId::Legacy as usize];
    assert_eq!((c.life(2), c.life(4)), (40, 40));
    assert_eq!((b.life(2), b.life(4)), (25, 30));
    assert!(!c.first_mulligan_free(2) && c.first_mulligan_free(4));
    assert!(b.first_mulligan_free(2));
    assert!(!l.starting_player_draws(2) && l.starting_player_draws(3));
    assert!(!c.seats_ok(1) && c.seats_ok(8) && !c.seats_ok(9));
    assert_eq!(
        (
            c.damage_threshold(),
            b.damage_threshold(),
            l.damage_threshold()
        ),
        (Some(21), None, None)
    );
}
