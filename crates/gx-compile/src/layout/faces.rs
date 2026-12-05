//! A card's faces to rows: one [`Row`] per face (CR 712.1, 712.2).

use gx_ir::card::{Card, Layout};

use super::{Row, compile, identity_of};
use crate::filter::{Refusal, Subtypes};

/// Compiles every face of one card with [`compile`], in face order; a face
/// that refuses refuses the card. Face 0's identity is the union over all
/// faces (CR 903.4d); a back face keeps its own identity and its own mana
/// value (the engine reads the front's for a transformed permanent,
/// CR 712.6d). One face gives `vec![compile(face, st)?]`.
pub fn compile_card(faces: &[&Card], _layout: Layout, st: &Subtypes) -> Result<Vec<Row>, Refusal> {
    let mut rows = faces
        .iter()
        .map(|c| compile(c, st))
        .collect::<Result<Vec<_>, _>>()?;
    if let Some(first) = rows.first_mut() {
        first.identity = identity_of(faces);
    }
    Ok(rows)
}
