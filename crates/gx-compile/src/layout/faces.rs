//! A card's faces to rows: one [`Row`] per face (CR 712.1, 712.2).

use gx_ir::card::{Card, Layout};

use super::{Row, compile, fused, identity_of, types};
use crate::case::CaseBar;
use crate::class::ClassBar;
use crate::filter::{Refusal, Subtypes};

/// Compiles every face of one card with [`compile`], in face order; a face
/// that refuses refuses the card. Face 0's identity is the union over all
/// faces (CR 903.4d, 903.4e); a back face keeps its own identity and its own
/// mana value (the engine reads the front's for a transformed permanent,
/// CR 712.6d). One face gives `vec![compile(face, st)?]`.
///
/// An Adventure's inset (face 1) is an instant or sorcery (CR 716.1). A split
/// card's faces are `[combined, left, right]` (CR 709.4): fuse and aftermath
/// are face-0 facts, so they leave the halves before they compile and face 0's
/// `split` byte carries them ([`fused`]); with fuse face 0 is the fused spell.
pub fn compile_card(faces: &[&Card], layout: Layout, st: &Subtypes) -> Result<Vec<Row>, Refusal> {
    let split = layout == Layout::Split && faces.len() == 3;
    let stripped: Vec<Card> = if split {
        faces.iter().map(|c| fused::stripped(c)).collect()
    } else {
        Vec::new()
    };
    let src: Vec<&Card> = if split {
        stripped.iter().collect()
    } else {
        faces.to_vec()
    };
    let mut rows = src
        .iter()
        .map(|c| compile(c, st))
        .collect::<Result<Vec<_>, _>>()?;
    if layout == Layout::Adventure
        && rows
            .get(1)
            .is_some_and(|r| r.types & (types::INSTANT | types::SORCERY) == 0 || r.ops.is_empty())
    {
        return Err("compile:adventure inset".into());
    }
    if layout == Layout::Adventure
        && rows.len() > 1
        && crate::toggle::on("adventure-inset-takes-main-types")
    {
        rows[1].types = rows[0].types;
    }
    if let Some(first) = rows.first_mut() {
        first.identity = identity_of(faces);
    }
    if split {
        let byte = fused::split_byte(faces[1], faces[2])?;
        if byte & fused::FUSE != 0 {
            let (head, halves) = rows.split_at_mut(1);
            fused::fuse(&mut head[0], &halves[0], &halves[1])?;
        }
        rows[0].split = byte;
    }
    Ok(rows)
}

/// Compiles a lowered card's faces with its Class level bars or Case marks
/// (CR 717.2a, 720.3a, 720.3c).
///
/// Mirrors `gx-bench/src/real/rows.rs::compile_row` for single-face Case and
/// Class cards, falling back to [`compile_card`] otherwise.
pub fn compile_lowered(
    faces: &[&Card],
    layout: Layout,
    levels: &[ClassBar],
    case: Option<CaseBar>,
    st: &Subtypes,
) -> Result<Vec<Row>, Refusal> {
    if let [face] = faces {
        if let Some(m) = case {
            return crate::case::compile_case(face, m, st).map(|(row, _)| vec![row]);
        }
        if !levels.is_empty() {
            return crate::class::compile_class(face, levels, st).map(|row| vec![row]);
        }
    }
    compile_card(faces, layout, st)
}
