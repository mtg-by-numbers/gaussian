//! `gx-scenario::run::engine::program::cr2_layouts`: the `layouts` lane's card-table
//! words compiled for the engine. Seams stub: nothing yet. `row` runs for
//! every def after the base row is built; `link` once after the base links;
//! `TRIGGERS` maps the lane's `triggered` event words
//! (`dsl::words::cr2_layouts::TRIGGERS`).

use super::{Ids, Row, ScenarioProgram, TriggerWord};
use crate::dsl::Def;
use crate::run::engine::Mutation;
use crate::run::engine::mutant::cr2_layouts::M;
use gx_prog::spell::{On, seat};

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
];

/// The `layouts` lane's part of def `i`'s row.
pub(super) fn row(
    d: &Def,
    _i: usize,
    _ids: &mut Ids,
    mutation: Mutation,
    row: &mut Row,
) -> Result<(), String> {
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

/// The layout-shaped wrong engines, on every row with a layout (CR 709, 712, 716, 719).
fn layouts(p: &mut ScenarioProgram, mutation: Mutation) {
    let Mutation::Cr2Layouts(m) = mutation else {
        return;
    };
    for i in 0..p.rows.len() {
        let lay = p.rows[i].layout;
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
            (M::ModalAsNormal, 4) => r.layout = 0,
            (M::MdfcBackLandUnplayable, 4) if face.types & LAND != 0 => r.layout = 0,
            (M::PutTransformedIgnoresLayout, l) if l != 3 && l != 4 => r.layout = 3,
            (M::BackShown, 3) => {
                r.face.types = face.types;
                r.face.power = face.power;
                r.face.toughness = face.toughness;
            }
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
