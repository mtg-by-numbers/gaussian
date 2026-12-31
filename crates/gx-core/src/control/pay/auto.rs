//! `gx-core::control::pay::auto`: automatic payment, a game option (CR 601.2g, 601.2h, 605.3a).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Automatic payment".
//!
//! There are two ways to a plan. Where sources that only tap for mana pay and the cost takes nothing
//! that they are, the documented rule says which of them ([`plain`]). Everywhere else the payment
//! search does ([`steps::ask`]), and its plan is carried out to the end at once: the mana abilities in
//! their order with what each picks, who helps, and what delve exiles. Nothing of a plan is kept from
//! one opening of the window to the next. A cost with a part that the search does not hold is paid as
//! [`rest`] says. Where the search finds no way or does not say, or the game is not as the plan has it,
//! nothing is done and the window is posed.

use gx_state::event::{EmitError, commit_guard, guard, undo_guard};

use super::*;
use crate::control::cast::autopay::{autopay_on, plain};
use crate::control::question::packed::loss::{self, Terms};
use crate::control::question::packed::{Left, Of, steps, steps::Way};
use crate::control::real::Went;
use crate::control::stall;
use crate::cost::WidePips;
use crate::payment::search::{Answer, Why};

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
    // Life that the cost still takes and the payer does not have yet, or an object that is not where the
    // cost takes it from: a mana ability brings it (CR 118.3, 119.4, 601.2g), and the search says which.
    let short = short(cx, f, seat) || !rest::payable(cx, f, seat)?;
    if !short && pays(cx, seat, (total, admit)) {
        return Ok(Step::Pay);
    }
    if !short && !rest::needs_untapped(cx, f) {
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
pub(super) fn pays<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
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
pub(super) fn short<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> bool {
    let owed = owed_life(cx, f, seat);
    !can_pay_life(cx, seat, i32::try_from(owed).unwrap_or(i32::MAX))
}

/// The plan that takes least from the payer: of the lightest kinds of loss that pay ([`loss::TIERS`]),
/// and without each ability that it can do without. `None` where nothing pays, or the search does not
/// say; an error where it does not hold the payment `of`.
pub(super) fn plan<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    of: Of,
    seat: u8,
) -> Result<Option<Way>, Left> {
    let Some((mut terms, mut way)) = lightest(cx, of, seat)? else {
        return Ok(None);
    };
    // Engine point (wrong): the first plan is as good as any.
    if gx_state::mutant::on("autopay-takes-needless-source") {
        return Ok(Some(way));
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
        let other = steps::ask_as(cx, seat, of, less);
        if let Ok((_, Some(other))) = other
            && weight(cx, &other) < weight(cx, &way)
        {
            (terms, way) = (less, other);
        }
    }
    Ok(Some(way))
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
    of: Of,
    seat: u8,
) -> Result<Option<(Terms, Way)>, Left> {
    // Engine points (wrong): no plan is asked for; it may take anything.
    if gx_state::mutant::on("autopay-plans-nothing") {
        return Ok(None);
    }
    let more = if gx_state::mutant::on("autopay-takes-anything") {
        loss::OTHER
    } else {
        0
    };
    // A plan that takes the last of the payer's life is no plan, so the next lightest is asked for.
    let lives = can_pay_life(cx, seat, 1) && !spends_last();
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
                lives: lives && may & loss::LIFE != 0,
                ..Terms::ANY
            };
            let (said, way) = steps::ask_as(cx, seat, of, terms)?;
            if let Some(way) = way {
                return Ok(Some((terms, way)));
            }
            // Where the real steps run out, no lighter plan was found: a heavier one still pays, and
            // [`plan`] leaves out what it can do without. At any other limit the payer decides.
            let none = matches!(said.told.answer, Answer::No | Answer::Limit(Why::Open));
            if !none || !sources && said.left == 0 {
                return Ok(None);
            }
            left = said.left;
        }
        was = Some(may);
    }
    Ok(None)
}

/// Carries out the plan of the payment search, all of it or nothing; [`rest`] where the search does not
/// hold the cost.
fn carried<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    of: (&WidePips, u128),
) -> Result<Step, StepError> {
    match plan(cx, Of::Window(f), seat) {
        Ok(Some(way)) => carry(cx, (f, seat), of, &way, false),
        Ok(None) => Ok(Step::Ask),
        Err(_) => rest::paid(cx, f, seat, of),
    }
}

/// Carries out `way`, all of it or nothing. With `part` it was found without some parts of the cost, which
/// have to be payable after it.
pub(super) fn carry<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (f, seat): (FrameRef, u8),
    of: (&WidePips, u128),
    way: &Way,
    part: bool,
) -> Result<Step, StepError> {
    let alive = |cx: &mut Ctx<'_, '_, J, L, G, C>| {
        let seats = &cx.g.regions().seats;
        seats.get(usize::from(seat)).is_some_and(|s| s.life > 0)
    };
    let before = alive(cx);
    let paid = all_or_nothing(cx, |cx| {
        if steps::make(cx, seat, way)? != Went::Done || !steps::help(cx, f, seat, way)? {
            return Ok(false);
        }
        // What helped has lowered the total.
        let left = match f.kind {
            FrameKind::Cast | FrameKind::Activate => cx.read_plan(usize::from(f.at)),
            _ => *of.0,
        };
        // Mana that takes the last of the payer's life is theirs to choose (CR 119.4, 704.5a).
        let lives = !before || alive(cx) || spends_last();
        let mut mana = pays(cx, seat, (&left, of.1));
        if !mana && f.kind == FrameKind::Cast {
            mana = crate::control::cast::delve::after::owed(cx, f, seat)?.is_some();
        }
        let done = lives && !short(cx, f, seat) && mana;
        Ok(done && (!part || rest::stands(cx, f, seat)?))
    })?;
    Ok(if paid { Step::Pay } else { Step::Ask })
}

/// Runs `body`, and takes back everything it did unless it says yes.
pub(super) fn all_or_nothing<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    body: impl FnOnce(&mut Ctx<'_, '_, J, L, G, C>) -> Result<bool, StepError>,
) -> Result<bool, StepError> {
    let m = guard::<J, L, G>(cx.g, cx.log).map_err(stall)?;
    let said = body(cx);
    if let Ok(true) = said {
        commit_guard::<J, L, G>(cx.g, cx.log, m)
            .map_err(|e| StepError::from(EmitError::Mark(e)))?;
        return said;
    }
    undo_guard::<J, L, G>(cx.g, cx.d, cx.log, m)?;
    match said {
        // A plan that there is no room for is the payer's to make, one ability at a time.
        Err(e) if crate::control::is_stall(&e) => Ok(false),
        said => said,
    }
}

/// Engine point (wrong): automatic payment spends the last of the payer's life too (CR 119.4, 704.5a).
fn spends_last() -> bool {
    gx_state::mutant::on("autopay-spends-the-last-life")
}
