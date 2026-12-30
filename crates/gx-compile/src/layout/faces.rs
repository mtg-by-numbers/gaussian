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
/// An Adventure's or an Omen's inset (face 1) is an instant or sorcery (CR
/// 716.1, 721.1). A split
/// card's faces are `[combined, left, right]` (CR 709.4): fuse and aftermath
/// are face-0 facts, so they leave the halves before they compile and face 0's
/// `split` byte carries them ([`fused`]); with fuse face 0 is the fused spell.
/// A Room's faces are `[combined, left, right, shared]`: the fourth row is the
/// shared type line a Room shows while neither door is unlocked (CR 709.5,
/// 709.5a), its types and subtypes and nothing else ([`room_shared`]).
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
    let mut rows: Vec<Row> = Vec::with_capacity(src.len());
    for c in &src {
        // CR 702.167c: the back face of a card with craft refers to what was exiled to craft it.
        let crafts = |r: &Row| {
            let mut legs = r.abilities.iter().flat_map(|a| &a.legs);
            legs.any(|l| gx_prog::spell_legs::crafts(l.kind))
        };
        let _of = crate::routine::linked::crafted(rows.first().is_some_and(crafts));
        rows.push(compile(c, st)?);
    }
    // CR 716.1, 721.1: an Adventure's or an Omen's inset is an instant or sorcery.
    let inset = matches!(layout, Layout::Adventure | Layout::Omen);
    if inset
        && rows
            .get(1)
            .is_some_and(|r| r.types & (types::INSTANT | types::SORCERY) == 0 || r.ops.is_empty())
    {
        return Err(if layout == Layout::Omen {
            "compile:omen inset"
        } else {
            "compile:adventure inset"
        }
        .into());
    }
    // CR 723.1: a prepare spell is an instant or sorcery; the card keeps only
    // its main face's characteristics in every zone (CR 723.4).
    if layout == Layout::Prepare
        && rows
            .get(1)
            .is_some_and(|r| r.types & (types::INSTANT | types::SORCERY) == 0 || r.ops.is_empty())
    {
        return Err("compile:prepare spell".into());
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
    if layout == Layout::Room && faces.len() == 3 {
        rows.push(compile(&room_shared(faces[0]), st)?);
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

/// The shared type line of a Room whose combined face is `combined` (CR 709.5,
/// 709.5a): the types, supertypes and subtypes both halves have, with no name
/// text, cost or ability, as a Room shows with neither door unlocked.
fn room_shared(combined: &Card) -> Card {
    let drop = crate::toggle::on("room-shared-line-types-dropped");
    Card {
        types: if drop {
            Vec::new()
        } else {
            combined.types.clone()
        },
        supertypes: combined.supertypes.clone(),
        subtypes: combined.subtypes.clone(),
        ..Card::default()
    }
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
