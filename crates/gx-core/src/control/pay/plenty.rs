//! `gx-core::control::pay::plenty`: whether a payment surely stands with any answer of its window, from
//! what the pool and the plain sources make (CR 601.2g, 118.3), so that the judge need not be asked.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Who asks the judge".

use super::*;
use crate::control::activate::{Bar, Eats};
use crate::control::cast::{self, costs};
use crate::control::question::how;
use crate::judge::How;
use gx_prog::op::spec::facet;
use gx_prog::spell::{Leg, leg};

/// Which objects besides its source the own cost of a play takes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::control) enum Own {
    Nothing,
    /// Those that serve tapped as well as untapped: they are given up or discarded.
    Tapped,
    Any,
}

impl Own {
    /// Of one part of the cost. A part that nothing here names is [`Own::Any`]: the judge is asked.
    fn of(l: &Leg) -> Self {
        let kind = match l.kind {
            // Engine point (wrong): a card discarded at random is none.
            leg::DISCARD_RANDOM if gx_state::mutant::on("own-random-discard-takes-nothing") => {
                return Self::Nothing;
            }
            // CR 701.9b: any card of the hand, which serves whatever is tapped.
            leg::DISCARD_RANDOM => leg::DISCARD,
            k => k,
        };
        match how(kind) {
            _ if takes_none(kind) => Self::Nothing,
            Some(How::Leave) if l.filter.self_reads & facet::TAPPED == 0 => Self::Tapped,
            _ => Self::Any,
        }
    }
}

/// Whether a cost part of kind `k` is no payment, or is told apart: mana is in the total, and life in
/// [`Bar::owes`].
const fn takes_none(k: u8) -> bool {
    activate::costs::no_payment(k) || matches!(k, leg::LIFE | leg::FLEX_PIP | leg::X_MANA)
}

/// [`Own`] of the play in frame `f`.
#[inline]
pub(in crate::control) fn own<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Own {
    if f.kind == FrameKind::Activate {
        let Some(ab) = activate::frame_ability(cx, f) else {
            return Own::Nothing;
        };
        return ab
            .costs
            .iter()
            .map(Own::of)
            .fold(Own::Nothing, |a, b| match (a, b) {
                (Own::Nothing, x) | (x, Own::Nothing) => x,
                (Own::Tapped, Own::Tapped) => Own::Tapped,
                _ => Own::Any,
            });
    }
    if !cx.env.has_casting {
        return Own::Nothing;
    }
    let o = cast::obj(cx, f);
    costs::cost_leg(cx, f, o).map_or(Own::Nothing, |l| Own::of(&l))
}

/// Whether the payment of frame `f` surely stands with any one answer that costs no more than `eats`
/// ([`activate::surely`]), so that the judge need not be asked. Where its own cost takes an object
/// (`own`), only with answers that cost {T} alone, if that object may be tapped.
#[inline(never)]
pub(in crate::control) fn plenty<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    own: Own,
    (eats, bar): (&Eats, &Bar),
) -> Result<bool, StepError> {
    let own = match own {
        Own::Nothing => false,
        Own::Tapped if eats.legs || eats.mana => return Ok(false),
        Own::Tapped => true,
        Own::Any => return Ok(false),
    };
    if untold(own, eats, bar) {
        return Ok(false);
    }
    let Some(helps) = cast::convoke::losing::helps(cx, f, seat)? else {
        return Ok(false);
    };
    let total = cx.read_plan(usize::from(f.at));
    let admit = crate::control::admit::admit(cx, f)?;
    activate::surely(cx, seat, bar, helps, (&total, admit), eats)
}

/// Whether what an answer costs is no matter of mana alone, so that [`plenty`] says nothing: life that
/// is owed, a fee or objects that were not told, or an object (one for the play itself: `own`) that
/// could be the source which the play's own cost needs (CR 118.3, 602.2b).
fn untold(own: bool, eats: &Eats, bar: &Bar) -> bool {
    let kept = (own || eats.objs != 0) && bar.keeps();
    kept || eats.fee == u8::MAX || eats.objs > 1 || bar.owes()
}

/// Whether the window of frame `f` surely lists two answers or more ([`activate::two_stay`]).
pub(super) fn many<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    bar: &Bar,
) -> Result<bool, StepError> {
    if bar.keeps() || own(cx, f) != Own::Nothing {
        return Ok(false);
    }
    let generic = cx.read_plan(usize::from(f.at)).generic != 0;
    match cast::convoke::losing::helps(cx, f, seat)? {
        Some(helps) => activate::two_stay(cx, seat, helps, generic),
        None => Ok(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gx_prog::filter::Filter;
    use gx_prog::spell_legs;

    /// CR 118.3, 602.2b: the source of a play that costs {T} is needed by that play. An answer that
    /// takes an object could take that source, so the cheap test must not say that the payment stands.
    #[test]
    fn an_object_could_be_the_play_s_own_source() {
        let free = Eats::default();
        let one = Eats { objs: 1, ..free };
        let keeps = Bar::needing(7);
        assert!(keeps.keeps() && !Bar::NONE.keeps());
        assert!(untold(false, &one, &keeps), "an answer takes an object");
        assert!(untold(true, &free, &keeps), "the play itself takes one");
        assert!(!untold(false, &free, &keeps), "nothing takes one");
        assert!(!untold(false, &one, &Bar::NONE), "nothing is kept");
        assert!(!untold(true, &free, &Bar::NONE), "nothing is kept");
        // CR 119.4: life that the play still has to pay is no matter of mana.
        assert!(untold(false, &free, &Bar::needing_life(1)), "life is owed");
    }

    /// CR 118.3, 602.2b: every kind of cost part but these takes something the judge is asked about.
    #[test]
    fn a_kind_of_cost_that_is_not_named_takes_something() {
        let of = |kind| {
            Own::of(&Leg {
                kind,
                n: 1,
                filter: Filter::ANY,
            })
        };
        let none: [u8; 17] = [
            leg::LIFE,
            leg::FLEX_PIP,
            leg::X_MANA,
            leg::INSTANT_ONLY,
            leg::ONCE_PER_TURN,
            leg::REDUCE_EACH,
            leg::REDUCE_IF,
            leg::REQUIRES_CONTROL,
            leg::REQUIRES_SAME_NAME,
            spell_legs::ONCE_EVER,
            spell_legs::MAX_PER_TURN,
            spell_legs::RECORD_PAID,
            spell_legs::COULD_PRODUCE,
            spell_legs::REQUIRES_OPPONENT,
            spell_legs::REQUIRES_POWER_SUM,
            spell_legs::REQUIRES_POWERS,
            spell_legs::REQUIRES_YARD,
        ];
        for k in 1..=u8::MAX {
            assert_eq!(of(k) == Own::Nothing, none.contains(&k), "kind {k}");
        }
        assert!(of(leg::DISCARD_RANDOM) == Own::Tapped && of(leg::DISCARD) == Own::Tapped);
        // The judge names no object for these.
        for k in [leg::TAP_POWER, spell_legs::PAY_ENERGY, spell_legs::TAP_HOST] {
            assert!(how(k).is_none() && of(k) == Own::Any, "kind {k}");
        }
    }

    /// CR 118.3, 119.4: nor where an answer costs mana of a type, or more objects than one.
    #[test]
    fn a_cost_that_was_not_told_is_no_yes() {
        let free = Eats::default();
        for eats in [
            Eats {
                fee: u8::MAX,
                ..free
            },
            Eats { objs: 2, ..free },
        ] {
            assert!(untold(false, &eats, &Bar::NONE));
        }
    }
}
