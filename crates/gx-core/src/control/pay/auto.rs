//! `gx-core::control::pay::auto`: automatic payment, a game option (CR 601.2g, 601.2h, 605.3a).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Automatic payment".
//!
//! There are two ways to a plan. Where sources that only tap for mana pay and the cost takes nothing
//! that they are, the documented rule says which of them ([`plain`]). Everywhere else the payment
//! search does ([`steps::ask`]), and its plan is carried out to the end at once: the mana abilities in
//! their order with what each picks, who helps, and what delve exiles. Nothing of a plan is kept from
//! one opening of the window to the next. Where the search finds no way or does not say, or the game is
//! not as the plan has it, nothing is done and the window is posed.

use gx_state::event::{EmitError, commit_guard, guard, undo_guard};

use super::plenty::{Own, own};
use super::*;
use crate::control::cast::autopay::{autopay_on, plain};
use crate::control::question::packed::loss::{self, Terms};
use crate::control::question::packed::{Of, steps, steps::Way};
use crate::control::real::Went;
use crate::control::stall;
use crate::cost::WidePips;
use crate::payment::search::Answer;

/// What automatic payment does at an opening of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::control) enum Step {
    /// The pool pays the total: on to the payment (CR 601.2h).
    Pay,
    /// A mana ability is on its way; the window opens again after it.
    Begun,
    /// It does not pay: the window is posed.
    Ask,
}

/// Pays for frame `f` of `seat`, whose locked total is `total` and admits the restricted mana `admit`.
/// Without the game option it asks.
pub(in crate::control) fn step<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    (total, admit): (&WidePips, u128),
) -> Result<Step, StepError> {
    if !autopay_on(cx.g) {
        return Ok(Step::Ask);
    }
    // Life that the cost still takes and the payer does not have yet: a mana ability gives it (CR 119.4,
    // 601.2g), and the search says which.
    let short = short(cx, f, seat);
    if !short && pays(cx, seat, (total, admit)) {
        return Ok(Step::Pay);
    }
    if !short && alone(cx, f) {
        // Its own source pays its own {T} (CR 602.2b), and makes no mana for it.
        let reserved = match f.kind {
            FrameKind::Activate => bar(cx, f)?.reserved(),
            _ => None,
        };
        if let Some((slot, i)) = plain(cx, seat, total, reserved, admit)? {
            activate::begin(cx, seat, slot, i)?;
            return Ok(Step::Begun);
        }
    }
    carried(cx, f, seat, (total, admit))
}

/// Whether the pool of `seat` pays `total`.
fn pays<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (total, admit): (&WidePips, u128),
) -> bool {
    mana::plan(&mana::pool(cx.g, seat), total, admit).is_some()
}

/// The life that the rest of the cost of frame `f` takes (CR 119.4).
pub(super) fn owed_life<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> u32 {
    match f.kind {
        FrameKind::Cast => crate::control::cast::costs::owed_life(cx, f),
        FrameKind::Activate => activate::owed(cx, f, seat),
        _ => 0,
    }
}

/// Whether the payer has less life than the rest of the cost of frame `f` takes.
fn short<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> bool {
    let owed = owed_life(cx, f, seat);
    !can_pay_life(cx, seat, i32::try_from(owed).unwrap_or(i32::MAX))
}

/// Whether the rest of the cost of frame `f` can be paid whatever is tapped for mana, but for its own
/// source.
fn alone<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> bool {
    match f.kind {
        FrameKind::Cast => own(cx, f) != Own::Any && tap_leg::find(cx, f).is_none(),
        FrameKind::Activate => own(cx, f) != Own::Any,
        _ => true,
    }
}

/// The plan that takes least from the payer: of the lightest kinds of loss that pay ([`loss::TIERS`]),
/// and without each ability that it can do without. `None` where nothing pays, or the search does not
/// say.
fn plan<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> Option<Way> {
    let (mut terms, mut way) = lightest(cx, f, seat)?;
    // Engine point (wrong): the first plan is as good as any.
    if gx_state::mutant::on("autopay-takes-needless-source") {
        return Some(way);
    }
    let mut tried = [None; loss::NOT];
    for i in 0..loss::NOT {
        let dear = |u: &(u16, u8)| loss::dear(cx, *u) && !tried.contains(&Some(*u));
        let Some(one) = way.uses().find(dear) else {
            break;
        };
        if let Some(t) = tried.get_mut(i) {
            *t = Some(one);
        }
        let mut less = terms;
        if let Some(n) = less.not.get_mut(i) {
            *n = Some(one);
        }
        let other = steps::ask_as(cx, seat, Of::Window(f), less);
        if let Ok((_, Some(other))) = other
            && weight(cx, &other) < weight(cx, &way)
        {
            (terms, way) = (less, other);
        }
    }
    Some(way)
}

/// How much `way` asks of the payer: the abilities that take something, then all the steps.
fn weight<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    way: &Way,
) -> (usize, usize) {
    let costs = |u: &(u16, u8)| loss::taken(cx, *u) != 0;
    (way.uses().filter(costs).count(), way.steps())
}

/// The first plan of the lightest kinds of loss that pay, and the terms it was asked with.
fn lightest<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> Option<(Terms, Way)> {
    // Engine points (wrong): no plan is asked for; it may take anything.
    if gx_state::mutant::on("autopay-plans-nothing") {
        return None;
    }
    let more = if gx_state::mutant::on("autopay-takes-anything") {
        loss::OTHER
    } else {
        0
    };
    let (mut was, mut left) = (None::<loss::Loss>, loss::ALL);
    for may in loss::TIERS.into_iter().map(|may| may | more) {
        // Nothing that was left out may be used now either.
        if was.is_some_and(|was| may & left & !was == 0) {
            continue;
        }
        // Of what can be given up, a source of mana goes last.
        for sources in [true, false] {
            if sources && may & loss::OBJECT == 0 {
                continue;
            }
            let terms = Terms {
                may,
                sources,
                ..Terms::ANY
            };
            let (said, way) = steps::ask_as(cx, seat, Of::Window(f), terms).ok()?;
            if let Some(way) = way {
                return Some((terms, way));
            }
            // Where it is not known the payer decides, who may want to take less.
            if said.told.answer != Answer::No || !sources && said.left == 0 {
                return None;
            }
            left = said.left;
        }
        was = Some(may);
    }
    None
}

/// Carries out the plan of the payment search, all of it or nothing.
fn carried<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    of: (&WidePips, u128),
) -> Result<Step, StepError> {
    let Some(way) = plan(cx, f, seat) else {
        return Ok(Step::Ask);
    };
    let m = guard::<J, L, G>(cx.g, cx.log).map_err(stall)?;
    let made = steps::make(cx, seat, &way)
        .and_then(|went| Ok(went == Went::Done && steps::help(cx, f, seat, &way)?));
    let done = match made {
        Ok(done) => done,
        Err(e) => {
            undo_guard::<J, L, G>(cx.g, cx.d, cx.log, m)?;
            // A plan that there is no room for is the payer's to make, one ability at a time.
            return if crate::control::is_stall(&e) {
                Ok(Step::Ask)
            } else {
                Err(e)
            };
        }
    };
    // What helped has lowered the total.
    let left = match f.kind {
        FrameKind::Cast | FrameKind::Activate => cx.read_plan(usize::from(f.at)),
        _ => *of.0,
    };
    // Mana that takes the last of the payer's life is theirs to choose (CR 119.4, 704.5a). Engine
    // point (wrong): it is not.
    let lives = (cx.g.regions().seats.get(usize::from(seat))).is_some_and(|s| s.life > 0)
        || gx_state::mutant::on("autopay-spends-the-last-life");
    if done && lives && !short(cx, f, seat) && pays(cx, seat, (&left, of.1)) {
        commit_guard::<J, L, G>(cx.g, cx.log, m)
            .map_err(|e| StepError::from(EmitError::Mark(e)))?;
        return Ok(Step::Pay);
    }
    undo_guard::<J, L, G>(cx.g, cx.d, cx.log, m)?;
    Ok(Step::Ask)
}
