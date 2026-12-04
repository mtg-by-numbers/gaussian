//! `gx-scenario::dsl::words::ability::once`: the `once-each-turn` word after
//! an activated ability (CR 602.5b). A triggered ability's own
//! `once-each-turn` (CR 603.2h) is a word of `triggered`.

use super::*;

/// `once-each-turn`: the last activated ability once per turn per permanent
/// (CR 602.5b).
pub(super) fn once_each_turn(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    match d.last {
        Owner::Activated(i) => {
            if let Some(a) = d.activated.get_mut(i) {
                a.costs.push(LegWord::OncePerTurn);
            }
            Ok(())
        }
        _ => err(c.line, "once-each-turn follows an activated ability"),
    }
}
