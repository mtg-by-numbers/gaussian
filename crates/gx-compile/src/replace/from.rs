//! `gx-compile::replace::from`: "if a source you control would deal damage to
//! an opponent, prevent that damage" and then each opponent mills, or the
//! controller creates tokens, by the amount prevented (CR 615.1, 615.5).
//!
//! One prevention row affected any opponent, sourced by the source filter
//! (a fixed code or a row of the card's filters), whose routine is `PREVENT`
//! with an argument that names what follows: [`OPP_MILL`]` + n`, or
//! [`TOKENS`]` + i` for the rider token face `i` of the card's faces, which
//! takes the next rider index as an exile rider does. The engine runs what
//! follows right after the prevention (`gx-core::replace::then_from`).

use super::{ReplDef, class, filter, flags, kind, qual, routine};
use crate::filter::Refusal;
use crate::replace::ProgFilters;
use gx_ir::ability::{DamageClass, FromThen, Repl};

/// A `PREVENT` of all the damage after which each opponent of the controller
/// mills `n` times that many cards: `OPP_MILL + n`, `n` from 1 to 9.
pub const OPP_MILL: u16 = 0xFD0;
/// A `PREVENT` of all the damage after which the controller creates that many
/// of the rider token face `i`: `TOKENS + i`, `i` below [`TOKENS_END`].
pub const TOKENS: u16 = 0xF00;
/// The first argument past the token riders'.
pub const TOKENS_END: u16 = 0xF80;

/// Whether routine word `code` is a prevention that creates a rider token.
pub const fn is_token(code: u16) -> bool {
    let (form, arg) = ((code >> 12) as u8, code & 0xFFF);
    form == routine::PREVENT && arg >= TOKENS && arg < TOKENS_END
}

/// Pushes the row of `r`, a [`Repl::PreventDamageFrom`], onto `out`.
pub(super) fn row(
    r: &Repl,
    out: &mut Vec<ReplDef>,
    pf: &mut ProgFilters<'_>,
) -> Result<(), Refusal> {
    let Repl::PreventDamageFrom {
        sources,
        kind: dk,
        then,
    } = r
    else {
        return Err("engine:prevention from not built".into());
    };
    let arg = match then {
        FromThen::EachOpponentMills(n @ 1..=9) => OPP_MILL + u16::from(*n),
        FromThen::EachOpponentMills(_) => return Err("engine:prevention then mill".into()),
        FromThen::Tokens(_) => {
            let rider = out
                .iter()
                .map(|d| routine::riders(d.routine))
                .sum::<usize>();
            match u16::try_from(rider) {
                Ok(i) if TOKENS + i < TOKENS_END => TOKENS + i,
                _ => return Err("engine:replacement riders".into()),
            }
        }
    };
    let source = crate::routine::m1p::dmgrepl_any::source_code(sources, pf)?;
    out.push(ReplDef {
        kind: kind::DAMAGE_DEALT,
        zq: 0,
        qualifier: match dk {
            DamageClass::Any => qual::ANY,
            DamageClass::Combat => qual::COMBAT,
            DamageClass::Noncombat => qual::NONCOMBAT,
        },
        class: class::OTHER,
        flags: flags::PREVENTION,
        routine: routine::code(routine::PREVENT, arg),
        affected: filter::PLAYER_OPPONENT,
        source,
    });
    Ok(())
}
