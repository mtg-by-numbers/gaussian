//! A token's size as its effect read it (CR 111.3, 208.2, 608.2h, 107.1b):
//! the numbers of `CREATE_TOKEN_SIZED`, cut at 0. Cold: a game with no such
//! token never calls it.

use gx_state::event::EmitStore;
use gx_state::zone;

/// A token's size from the number its effect read: a negative number is 0
/// (CR 107.1b); power and toughness are the one number or two.
#[inline(never)]
#[cold]
pub(super) fn token_size<G: EmitStore + ?Sized>(
    g: &mut G,
    (p, t): (u32, u32),
    seat: u8,
) -> (i16, i16) {
    let (mut n, mut m) = (p as i32, t as i32);
    if gx_state::mutant::on("token-size-read-late") {
        // Wrong: the number is taken once the token has entered, so it counts
        // the token (here: every permanent the seat controls, plus it).
        let r = g.regions();
        let bf = zone::battlefield(r.n);
        n = 1 + r
            .slots
            .iter()
            .filter(|s| s.zone == bf && s.controller() == seat)
            .count() as i32;
        m = n;
    }
    let cut = |n: i32| i16::try_from(n.max(0)).unwrap_or(i16::MAX);
    (cut(n), cut(m))
}
