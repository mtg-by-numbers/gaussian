//! `gx-oracle::vizier::case::named`: the choose answers that name a dungeon or a
//! card of the case, or divide an amount (CR 701.49, 400.11, 601.2d, 603.3d), and
//! the ability another object grants.

use super::{Act, Reader, uns};
use crate::vizier::Refusal;
use crate::vizier::text::{Stmt, Tok, items};

impl Reader<'_> {
    /// `choose for $anchor choice N = dungeon "NAME"` or `= division [T:n, ...]`.
    pub(super) fn choose_named(
        &self,
        by: usize,
        rest: &[Tok],
        s: &Stmt,
    ) -> Option<Result<Act, Refusal>> {
        let [
            Tok::Word(f),
            Tok::Alias(_),
            Tok::Word(c),
            Tok::Int(_),
            Tok::Sym("="),
            Tok::Word(d),
            v,
        ] = rest
        else {
            return None;
        };
        if f != "for" || c != "choice" {
            return None;
        }
        match (d.as_str(), v) {
            // A venture's dungeon has no row in the program: no real dungeon lowers
            // (CR 309.2, 701.49; `refuse_free_venture`), so there is nothing to name.
            ("dungeon", Tok::Str(_)) => Some(Err(uns("engine:dungeon-not-lowered", s))),
            // A card outside this game, named by its card and not by an object
            // (CR 400.11).
            ("component", Tok::Str(_)) => Some(Err(Refusal::unsupported(
                "action:choose-component",
                "a card named by `component`",
            ))),
            ("division", Tok::Group('[', l)) => Some(self.division(by, l, s)),
            _ => None,
        }
    }

    /// The shares of a divided amount, `[$a:1, B:2]`, in the order written.
    fn division(&self, by: usize, l: &[Tok], s: &Stmt) -> Result<Act, Refusal> {
        let mut shares = Vec::new();
        for it in items(l) {
            let [who @ .., Tok::Sym(":"), Tok::Int(n)] = it else {
                return Err(uns("action:choose-division", s));
            };
            let t = self
                .target(who)
                .map_err(|_| uns("action:choose-division", s))?;
            shares.push((
                t,
                u32::try_from(*n).map_err(|_| Refusal::invalid(format!("division share {n}")))?,
            ));
        }
        Ok(Act::ChooseDivision { by, shares })
    }
}

/// The refusal of `activate $x ability granted $g slot N ...`: an ability `$g`
/// gives `$x` (CR 113.1a). `None` for any other form.
pub(super) fn granted_ability(rest: &[Tok]) -> Option<Refusal> {
    let [
        Tok::Alias(_),
        Tok::Word(a),
        Tok::Word(g),
        Tok::Alias(from),
        Tok::Word(slot),
        Tok::Int(n),
        ..,
    ] = rest
    else {
        return None;
    };
    (a == "ability" && g == "granted" && slot == "slot").then(|| {
        Refusal::unsupported(
            "action:activate-granted",
            format!("ability {n} granted by ${from}"),
        )
    })
}
