//! `gx-scenario::run::engine::program::cr2_layouts`: the `layouts` lane's card-table
//! words compiled for the engine (CR 709, 710, 712, 716, 717, 719). `row` runs for
//! every def after the base row is built; `link` once after the base links;
//! `TRIGGERS` maps the lane's `triggered` event words
//! (`dsl::words::cr2_layouts::TRIGGERS`).

use super::ability::{ABILITIES, ABILITY_ROUTINES, AbilityRow, TRIGGER_ROUTINES};
use super::{Ids, Row, ScenarioProgram, TriggerWord};
use crate::dsl::Def;
use crate::run::engine::Mutation;
use crate::run::engine::mutant::cr2_layouts::M;
use gx_prog::spell::{On, Timing, seat};
use gx_view::ce::part::layout;

/// Class level gates on one card row (CR 717.2a).
#[derive(Default)]
pub(super) struct ClassLevels {
    /// Minimum Class level of static `i` (`0`/`1` = always, `N >= 2`).
    pub(super) statics: Vec<u8>,
    /// Minimum Class level of trigger `i` (`0`/`1` = always, `N >= 2`).
    pub(super) triggers: Vec<u8>,
    /// `(min, up_to)` of activated ability `i` (bar = `(0, N)`, gated = `(M, 0)`).
    pub(super) abilities: Vec<(u8, u8)>,
}

impl ClassLevels {
    pub(super) fn static_min(&self, i: u8) -> u8 {
        self.statics.get(usize::from(i)).copied().unwrap_or(0)
    }

    pub(super) fn trigger_min(&self, i: u8) -> u8 {
        self.triggers.get(usize::from(i)).copied().unwrap_or(0)
    }
}

/// Class level requirement `(min, up_to)` of activated ability `routine` (CR 717.2a).
pub(super) fn ability_level_req(p: &ScenarioProgram, routine: u16) -> (u8, u8) {
    let Some(k) = routine.checked_sub(ABILITY_ROUTINES).map(usize::from) else {
        return (0, 0);
    };
    if routine >= TRIGGER_ROUTINES {
        return (0, 0);
    }
    p.rows
        .get(k / ABILITIES)
        .and_then(|r| r.class_levels.abilities.get(k % ABILITIES))
        .copied()
        .unwrap_or((0, 0))
}

/// The `layouts` lane's `triggered` event words.
pub(super) const TRIGGERS: &[TriggerWord] = &[
    // "Whenever this permanent transforms" (CR 701.27f): a transform or a convert.
    TriggerWord {
        name: "transforms",
        on: |m| {
            let on = if m == Mutation::TransformsReadAsTapped {
                On::Tapped
            } else {
                On::Transforms
            };
            (on, seat::ANY)
        },
    },
    // "When you unlock this door" (CR 709.5h), on a Room's half.
    TriggerWord {
        name: "unlocks",
        on: |_| (On::Unlock, seat::ANY),
    },
    // "When you fully unlock this Room" (CR 709.5i), on a Room's half.
    TriggerWord {
        name: "fully-unlocks",
        on: |_| (On::FullyUnlock, seat::ANY),
    },
];

/// Records Class level gates and appends sorcery-speed `level-up` bars as
/// activated abilities on a `layout class` row (CR 717.2a).
fn class_row(d: &Def, row: &mut Row) -> Result<(), String> {
    let cl = &d.cr2_layouts;
    if d.attach.control {
        row.class_levels.statics.push(1);
    }
    for idx in 0..d.statics.list.len() {
        row.class_levels.statics.push(cl.static_level(idx));
    }
    for idx in 0..d.triggered.len() {
        row.class_levels.triggers.push(cl.triggered_level(idx));
    }
    for idx in 0..d.activated.len() {
        row.class_levels
            .abilities
            .push((cl.activated_level(idx), 0));
    }
    while row.class_levels.abilities.len() < row.abilities.len() {
        row.class_levels.abilities.push((0, 0));
    }
    for bar in &cl.bars {
        row.abilities.push(AbilityRow {
            cost: super::pips(&bar.cost, false)?,
            timing: Timing::Sorcery,
            ops: super::routine(Some("RET"))?,
            regs: 1,
            ..AbilityRow::default()
        });
        row.class_levels.abilities.push((0, bar.level));
    }
    if row.abilities.len() > ABILITIES {
        return Err(format!("at most {ABILITIES} activated abilities"));
    }
    Ok(())
}

/// The `layouts` lane's part of def `i`'s row.
pub(super) fn row(
    d: &Def,
    _i: usize,
    _ids: &mut Ids,
    mutation: Mutation,
    row: &mut Row,
) -> Result<(), String> {
    if row.layout == layout::CLASS {
        class_row(d, row)?;
    }
    // CR 708.4: a `morph` gives the card a face-down cast; the wrong engine
    // gives every card one.
    row.face_down_cast =
        d.cr2_layouts.morph.is_some() || mutation == Mutation::Cr2Layouts(M::FaceDownFromAnyCard);
    // CR 702.37e, 702.37b: the turn-up cost is the morph or megamorph cost.
    if let Some(m) = &d.cr2_layouts.morph {
        // CR 107.4e, 602.2b: its hybrid and Phyrexian symbols are announced.
        let (fixed, flex) = super::pips::spell_cost(m)?;
        row.morph_cost = Some(fixed);
        row.megamorph = d.cr2_layouts.megamorph;
        row.disguise = d.cr2_layouts.disguise;
        row.morph_legs = flex
            .iter()
            .map(|f| gx_prog::spell::Leg {
                kind: gx_prog::spell::leg::FLEX_PIP,
                n: f.pack(),
                filter: gx_prog::filter::Filter::ANY,
            })
            .collect();
    }
    // CR 201.4, 709.4a: `choose-name` poses `CHOOSE_VALUE r0, #0, ctx.controller`
    // and gains life equal to the chosen name id so scenarios observe the pick.
    if d.cr2_layouts.choose_name {
        let src = "CHOOSE_VALUE r0, #0, ctx.controller; GAIN_LIFE ctx.controller, r0; RET";
        row.ops = super::routine(Some(src))?;
        row.regs = super::regs_of(Some(src));
    }
    // A face-change op the wrong engine never runs (CR 701.27, 701.28, 710):
    // `SET_FACE r0, #code, #face` becomes a bare `RET`.
    let (Mutation::Cr2Layouts(m), Some(t)) = (mutation, d.does.as_deref()) else {
        return Ok(());
    };
    let gone = match m {
        M::TransformNoop => "SET_FACE r0, #0, #0",
        M::ConvertNoop => "SET_FACE r0, #1, #0",
        M::FlipNoop => "SET_FACE r0, #2, #1",
        // A flip that turns over as a transform does: the second turns back.
        M::FlipsBack => {
            row.ops = super::routine(Some(
                &t.replace("SET_FACE r0, #2, #1", "SET_FACE r0, #0, #0"),
            ))?;
            return Ok(());
        }
        _ => return Ok(()),
    };
    row.ops = super::routine(Some(&t.replace(gone, "RET")))?;
    Ok(())
}

/// The `layouts` lane's links between rows, after every row is built.
pub(super) fn link(
    p: &mut ScenarioProgram,
    defs: &[&Def],
    _ids: &mut Ids,
    mutation: Mutation,
) -> Result<(), (usize, String)> {
    layouts(p, mutation);
    // CR 701.27d, 701.28d, 712.7 broken: every card with one face has the
    // "Hidden Brute" def as its back, so it can turn over.
    if mutation == Mutation::PlainCardsTurn
        && let Some(back) = p.def_of("Hidden Brute")
    {
        for (i, d) in defs.iter().enumerate() {
            if d.faces.names.is_empty()
                && i != back
                && let Some(r) = p.rows.get_mut(i)
            {
                r.faces = vec![back];
            }
        }
        p.faced = true;
    }
    Ok(())
}

/// The land card type bit (`gx_compile::layout::types::LAND`).
const LAND: u16 = 1 << 8;

/// Mutates a `layout class` row under Class wrong engines (CR 717.1, 717.2a, 717.2d).
fn mutate_class(r: &mut Row, m: M) {
    match m {
        M::ClassLevelsIgnored => {
            r.class_levels.statics.fill(0);
        }
        M::ClassStartsAtZero => {
            for lvl in &mut r.class_levels.statics {
                if *lvl <= 1 {
                    *lvl = 2;
                }
            }
        }
        M::ClassBarAtInstantSpeed => {
            for (ab, req) in r.abilities.iter_mut().zip(&mut r.class_levels.abilities) {
                if req.1 == 2 {
                    ab.timing = Timing::Instant;
                    req.1 = 0;
                }
            }
        }
        M::ClassBarSkipsLevels => {
            for req in &mut r.class_levels.abilities {
                if req.1 > 2 {
                    req.1 = 2;
                }
            }
        }
        _ => {}
    }
}

/// The layout-shaped wrong engines, on every row with a layout (CR 709, 712, 716, 717, 719).
fn layouts(p: &mut ScenarioProgram, mutation: Mutation) {
    let Mutation::Cr2Layouts(m) = mutation else {
        return;
    };
    for i in 0..p.rows.len() {
        let lay = p.rows[i].layout;
        if lay == layout::CLASS {
            mutate_class(&mut p.rows[i], m);
            continue;
        }
        let Some(&first) = p.rows[i].faces.first() else {
            continue;
        };
        let Some(other) = p.rows.get(first) else {
            continue;
        };
        let face = other.face;
        let other_cost = other.cost;
        let r = &mut p.rows[i];
        match (m, lay) {
            (M::SplitHalfValue, 1) => r.face.mana_value = face.mana_value,
            (M::SplitWholeCost, 1) => {
                let whole = r.cost;
                for &h in &r.faces.clone() {
                    p.rows[h].cost = whole;
                }
            }
            (M::FrontCostDropped, 2) => r.face.mana_value = 0,
            (M::FlipShowsBottomHalf, 2) => {
                r.face.power = face.power;
                r.face.toughness = face.toughness;
            }
            (M::ModalAsNormal, 4) => r.layout = 0,
            (M::MdfcBackLandUnplayable, 4) if face.types & LAND != 0 => r.layout = 0,
            (M::PutTransformedIgnoresLayout, l) if l != 3 && l != 4 => r.layout = 3,
            (M::BackShown, 3) => {
                r.face.types = face.types;
                r.face.power = face.power;
                r.face.toughness = face.toughness;
            }
            (M::BackCostOwn, 3) => r.layout = 0,
            (M::AdventureWholeCost, 6) => {
                let whole = r.cost;
                p.rows[first].cost = whole;
            }
            (M::AdventureStackWhole, 6) => {
                let whole = r.face.mana_value;
                p.rows[first].face.mana_value = whole;
            }
            (M::AdventureShown, 6) => r.face.power = 9,
            (M::PrototypeWholeCost, 7) => {
                let whole = r.cost;
                r.cost = other_cost;
                p.rows[first].cost = whole;
            }
            (M::PrototypeAsNormal, 7) => r.layout = 0,
            (M::PrototypeStackWhole, 7) => {
                let whole = r.face.mana_value;
                p.rows[first].face.mana_value = whole;
            }
            (M::PrototypeShown, 7) => r.face.power = face.power,
            (M::PrototypeAbilitiesLost, 7) => {
                let proto_statics = p.rows[first].statics.clone();
                p.rows[i].statics = proto_statics;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::ScenarioProgram;
    use crate::dsl::{self, Def};
    use crate::run::engine::Mutation;
    use gx_prog::spell::Timing;
    use gx_view::ce::part::Program;

    fn parse_def(line: &str) -> Result<Def, dsl::Problem> {
        let src = format!(
            "scenario t\ncites 717.2a\nsource cr-rule 717.2a\nseats 2\nformat duel\n{line}\n"
        );
        let mut s = dsl::parse(&src)?;
        Ok(s.defs.remove(0).item)
    }

    #[test]
    fn class_def_populates_level_methods_and_bars() {
        let d = parse_def(
            r#"def "Test Class" enchantment cost {1}{R} layout class static pump +1/+1 your-creatures triggered upkeep "RET" level 2 level-up {1}{R} static pump +2/+0 your-creatures activated {0} "RET" level 3 level-up {2}{R} triggered upkeep "RET""#,
        )
        .expect("class def parses");
        let mut p = ScenarioProgram::new(&[&d], Mutation::None).expect("program builds");
        p.bind(10, 0).expect("bind");
        assert!(p.has_class_levels());
        assert_eq!(p.layout(10), 8);
        assert_eq!(p.static_min_level(10, 0, 0), 1);
        assert_eq!(p.static_min_level(10, 0, 1), 2);
        assert_eq!(p.trigger_min_level(10, 0, 0), 1);
        assert_eq!(p.trigger_min_level(10, 0, 1), 3);
        let ab0 = p.ability(10, 0, 0).expect("gated activated ability");
        assert_eq!(p.ability_level_req(ab0.effect.routine), (2, 0));
        let bar2 = p.ability(10, 0, 1).expect("level 2 bar");
        assert_eq!(bar2.effect.timing, Timing::Sorcery);
        assert_eq!(p.ability_level_req(bar2.effect.routine), (0, 2));
        let bar3 = p.ability(10, 0, 2).expect("level 3 bar");
        assert_eq!(bar3.effect.timing, Timing::Sorcery);
        assert_eq!(p.ability_level_req(bar3.effect.routine), (0, 3));
    }

    #[test]
    fn class_words_reject_invalid_forms() {
        assert!(parse_def(r#"def "Bad" enchantment level 2"#).is_err());
        assert!(parse_def(r#"def "Bad" enchantment layout class level-up {1}"#).is_err());
        assert!(
            parse_def(r#"def "Bad" enchantment layout class level 2 level-up {1} level-up {2}"#)
                .is_err()
        );
    }
}
