//! A card's legality word from the release's status codes.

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
