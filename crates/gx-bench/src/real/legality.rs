//! A card's legality word from the release's status codes.

use gx_front::ogram;

/// A card's legality word from the release's status codes
/// ([`ogram::Release::legalities`], field order), [`Legality::NONE`] for a
/// card the release does not list (15 "Legality word").
///
/// [`Legality::NONE`]: gx_prog::format::Legality::NONE
pub fn legality_of(codes: Option<&[u8; 7]>) -> gx_prog::format::Legality {
    use gx_prog::format::{FIELDS, Legality, Status};
    let mut w = Legality::NONE;
    for ((field, _), &c) in FIELDS.iter().zip(codes.into_iter().flatten()) {
        w = w.with(*field, Status::from_bits(u16::from(c)));
    }
    w
}

/// Whether the release's status codes mark a card legal or restricted in
/// Commander (used by the Commander and proof-of-concept deck pickers now
/// that the census pool holds every tracked paper format).
pub fn is_commander_legal(codes: Option<&[u8; 7]>) -> bool {
    use gx_prog::format::{LegalityField, Status};
    matches!(
        legality_of(codes).get(LegalityField::Commander),
        Status::Legal | Status::Restricted
    )
}

/// The release's legality status codes by Oracle id
/// ([`ogram::Release::legalities`]), read and parsed once per process per
/// release directory: the snapshot is large, and a game's load runs many
/// times in one process (C6). Same codes as the direct read.
///
/// # Errors
/// The release's own read error, never cached.
pub fn legalities(
    rel: &ogram::Release,
) -> Result<std::sync::Arc<std::collections::BTreeMap<String, [u8; 7]>>, ogram::Error> {
    use std::sync::{Arc, Mutex};
    type Memo = Vec<(
        std::path::PathBuf,
        Arc<std::collections::BTreeMap<String, [u8; 7]>>,
    )>;
    static MEMO: Mutex<Memo> = Mutex::new(Vec::new());
    let mut m = MEMO.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, v)) = m.iter().find(|(d, _)| d == rel.dir()) {
        return Ok(Arc::clone(v));
    }
    let v = Arc::new(rel.legalities()?);
    m.push((rel.dir().to_path_buf(), Arc::clone(&v)));
    Ok(v)
}
