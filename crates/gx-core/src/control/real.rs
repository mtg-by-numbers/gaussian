//! `gx-core::control::real`: real steps of a payment, made in place and taken back.
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md) "Real steps inside a listing";
//! [03-events-journal.md](../../../../docs/hld/03-events-journal.md) "Savepoints".
//!
//! [`trial`] activates mana abilities by the rules code itself, on the game itself, lets the caller
//! read the board there is then, and undoes everything. It can run inside a listing, where a
//! decision may be pending:
//!
//! - it runs the frames it pushes by the handler table, never by `step`, which would return the
//!   pending decision;
//! - it takes a savepoint and no undo mark, and starts a mana ability with cost parts without the
//!   mark it has in a game (`activate::begin_bare`);
//! - it puts the `CONTROL` generation back, which is the tag of the pending decision, and sets aside
//!   what a listing keeps in the working memory ([`Aside`]). Every other generation goes up, as in
//!   any undo (D11), so a view or a memo made during the trial is never fresh after it.
//!
//! A random or hidden result is never looked at ([`unseen`], CR 734.1): the trial stops before it.
//! What a step needs in mana has to be in the pool: a trial opens no payment window.
//!
//! Cost: nothing where it is not called.

use gx_prog::op::Instr;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_state::event::{EmitDerived, EventKind as K, Guard, guard, undo_guard};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::ViewId;

use super::{Ask, Ctx, Decision, Flow, FrameKind, GameStore, StepError, Topic, activate, stall};

mod aside;
#[cfg(debug_assertions)]
pub mod probe;
use aside::Aside;

/// Handler runs of one real step before it is given up.
const RUNS: usize = 64;

/// One step of a trial: ability `ability` of the permanent in `slot`, and the action codes that
/// answer what it asks, in the order it asks.
#[derive(Clone, Copy, Debug)]
pub struct Step<'s> {
    /// The source.
    pub slot: u16,
    /// The ability's index.
    pub ability: u8,
    /// The answers.
    pub says: &'s [u32],
}

/// What became of a trial.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Went {
    /// Every step was made.
    Done,
    /// A step asks for an answer that the path does not hold: the frame that asks is on top.
    Asks(Ask),
    /// The pool does not pay the mana that a step costs.
    Short,
    /// A step has a random or hidden result and was not made.
    Unseen,
    /// A step cannot be made.
    Fails,
    /// A step did not end within [`RUNS`] handler runs.
    Far,
}

/// Whether a routine has a random or hidden result.
pub(in crate::control) fn unseen(ops: &[Op]) -> bool {
    let hidden =
        K::Chance.mask() | K::Shuffle.mask() | K::Draw.mask() | K::LookAt.mask() | K::Reveal.mask();
    ops.iter()
        .any(|&op| Instr::decode(op).map_or(true, |i| i.op.info().emits & hidden != 0))
}

/// Makes the steps of `path` for `seat`, gives `read` what became of them while the board stands,
/// and takes everything back.
#[cold]
#[inline(never)]
pub fn trial<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource, R>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    path: &[Step<'_>],
    read: impl FnOnce(&mut Ctx<'_, '_, J, L, G, C>, Went) -> R,
) -> Result<R, StepError> {
    within(cx, |cx| steps(cx, seat, path).map(|w| read(cx, w)))
}

/// Runs `body`, which may make real steps by [`one`], and takes back everything it did.
#[cold]
#[inline(never)]
pub(in crate::control) fn within<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    R,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    body: impl FnOnce(&mut Ctx<'_, '_, J, L, G, C>) -> Result<R, StepError>,
) -> Result<R, StepError> {
    let was = super::control_generation(cx.d);
    #[cfg(debug_assertions)]
    let gens = probe::generations(cx);
    let mut aside = Aside::take(cx);
    let r = match guard::<J, L, G>(cx.g, cx.log) {
        Ok(m) => {
            let said = body(cx);
            #[cfg(debug_assertions)]
            if probe::undone_wrongly(cx, m, &gens)? {
                return said;
            }
            undone(cx, m, was).and(said)
        }
        Err(e) => Err(stall(e)),
    };
    aside.put_back(cx);
    aside::pull_again(cx)?;
    r
}

/// Ends a trial under the undo mark `h`: all it did is taken back and every view is read again, as after
/// [`within`]. Each trial inside a listing ends here: the list goes on over what it pulled before, so an
/// ability would be missing that the trial's board did not have (CR 602.2).
#[cold]
#[inline(never)]
pub(in crate::control) fn taken_back<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    h: gx_state::journal::MarkHandle,
) -> Result<(), StepError> {
    crate::rollback::to_mark::<J, L, G>(cx.g, cx.d, cx.log, h)?;
    if board_left() {
        return Ok(());
    }
    aside::pull_again(cx)
}

/// Engine point (CR 602.2, wrong): the rest of the list is read off the board of the trial.
fn board_left() -> bool {
    gx_state::mutant::on("trial-leaves-its-board-to-the-list")
}

/// Whether the views a listing walks over are of the board as it is: false once something that was tried
/// for one ability has left them stale for the next. Debug builds ask it before each entry.
#[cfg(debug_assertions)]
pub(in crate::control) fn stands<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> bool {
    board_left() || gx_view::derive::stamps_fresh(&cx.d.regions(), ViewId::SbaCand)
}

/// Takes the trial back, and the number of the pending decision with it.
fn undone<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    m: Guard,
    was: u32,
) -> Result<(), StepError> {
    undo_guard::<J, L, G>(cx.g, cx.d, cx.log, m)?;
    cx.d.regions().put_back_control(was);
    Ok(())
}

/// The steps of `path`, one after the other.
fn steps<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    path: &[Step<'_>],
) -> Result<Went, StepError> {
    for s in path {
        let mut says = s.says.iter();
        let went = one(
            cx,
            seat,
            (s.slot, s.ability),
            &mut |_, _, ask| Ok(ask.and_then(|_| says.next().copied())),
            None,
        )?;
        if went != Went::Done {
            return Ok(went);
        }
    }
    Ok(Went::Done)
}

/// Gives the code that answers what the frame asks; `None` leaves it unanswered. An `Activate` frame that
/// stands before its payment is given without a question first: any code says that `say` has paid.
pub(in crate::control) type Say<'s, 'a, 'e, J, L, G, C> = dyn FnMut(
        &mut Ctx<'a, 'e, J, L, G, C>,
        super::FrameRef,
        Option<Ask>,
    ) -> Result<Option<u32>, StepError>
    + 's;

/// What is done while the mana cost of a step is asked for.
pub(in crate::control) type Inside<'s, 'a, 'e, J, L, G, C> =
    dyn FnMut(&mut Ctx<'a, 'e, J, L, G, C>) -> Result<Went, StepError> + 's;

/// Makes one step: ability `i` of the permanent in `slot`, what it asks answered by `say`. With
/// `inside` its total is locked first, then that is done, and then it is paid (CR 602.2b, 605.3a).
/// Only inside [`within`].
pub(in crate::control) fn one<
    'a,
    'e,
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'a, 'e, J, L, G, C>,
    seat: u8,
    (slot, i): (u16, u8),
    say: &mut Say<'_, 'a, 'e, J, L, G, C>,
    inside: Option<&mut Inside<'_, 'a, 'e, J, L, G, C>>,
) -> Result<Went, StepError> {
    use activate::stage;
    cx.pull(ViewId::Chars)?;
    let prog = cx.env.derive.prog;
    let Some(ab) = activate::ability_of(cx.g, &*cx.d, prog, slot, i) else {
        return Ok(Went::Fails);
    };
    if hides(&ab) {
        return Ok(Went::Unseen);
    }
    let depth = cx.g.regions().control.depth;
    match activate::begin_bare(cx, seat, (slot, i), inside.is_none()) {
        Ok(()) => {}
        Err(StepError::OutOfRange) => return Ok(Went::Fails),
        Err(e) => return Err(e),
    }
    let Some(inside) = inside else {
        return run(cx, depth, say);
    };
    let f = cx.top().ok_or(StepError::NoGame)?;
    super::dispatch(cx, f)?;
    let on = cx.top().ok_or(StepError::NoGame)?;
    if on.at != f.at || !matches!(on.pc, stage::MANA | stage::PAY) {
        return Ok(Went::Fails);
    }
    let went = inside(cx)?;
    if went != Went::Done {
        return Ok(went);
    }
    cx.set_pc(f.at, stage::PAY)?;
    run(cx, depth, say)
}

/// Makes the rest of the mana ability in frame `f`, which is on top and whose mana is in the pool or paid. Only
/// inside [`within`].
pub(in crate::control) fn ended<
    'a,
    'e,
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'a, 'e, J, L, G, C>,
    f: super::FrameRef,
    say: &mut Say<'_, 'a, 'e, J, L, G, C>,
) -> Result<Went, StepError> {
    let Some(ab) = activate::frame_ability(cx, f) else {
        return Ok(Went::Fails);
    };
    if hides(&ab) {
        return Ok(Went::Unseen);
    }
    let depth = cx.g.regions().control.depth.saturating_sub(1);
    // The mark that it has in the game stays for the game (`activate::begin_bare` starts one without).
    let at = usize::from(f.at) + activate::FLAGS;
    let flags = cx.read(at, 1) & !u64::from(activate::flag::MARKED);
    cx.set(at, 1, flags)?;
    if f.pc != activate::stage::COSTS {
        cx.set_pc(f.at, activate::stage::PAY)?;
    }
    run(cx, depth, say)
}

/// Whether something of `ab` is random or hidden.
fn hides(ab: &gx_prog::spell::Ability<'_>) -> bool {
    let random = |l: &gx_prog::spell::Leg| l.kind == gx_prog::spell::leg::DISCARD_RANDOM;
    unseen(ab.effect.ops) || ab.costs.iter().any(random)
}

/// Runs the frames above `depth` until they are gone.
fn run<'a, 'e, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'a, 'e, J, L, G, C>,
    depth: u8,
    say: &mut Say<'_, 'a, 'e, J, L, G, C>,
) -> Result<Went, StepError> {
    use activate::stage;
    let mut ends = false;
    for _ in 0..RUNS {
        if cx.g.regions().control.depth <= depth {
            // A frame that fails pops itself too: only these two stages end an activation.
            return Ok(if ends { Went::Done } else { Went::Fails });
        }
        let top = cx.top().ok_or(StepError::NoGame)?;
        ends = top.kind == FrameKind::Activate && matches!(top.pc, stage::COMMIT | stage::FOR_MANA);
        if let Some(stops) = barred(cx, top)? {
            return Ok(stops);
        }
        if (top.kind, top.pc) == (FrameKind::Activate, stage::PAY) && say(cx, top, None)?.is_some()
        {
            continue;
        }
        match super::dispatch(cx, top)? {
            Flow::Continue => {}
            Flow::Over | Flow::Halt(_) => return Ok(Went::Fails),
            Flow::Decide(ask) => {
                let Some(code) = say(cx, top, Some(ask))? else {
                    return Ok(Went::Asks(ask));
                };
                if !answer(cx, top, ask, code)? {
                    return Ok(Went::Fails);
                }
            }
        }
    }
    Ok(Went::Far)
}

/// Why a trial may not run the frame `top` on: it would open a payment window, or look at a random or
/// hidden result.
fn barred<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    top: super::FrameRef,
) -> Result<Option<Went>, StepError> {
    use activate::stage;
    Ok(match (top.kind, top.pc) {
        (FrameKind::Activate, stage::MANA) => Some(Went::Short),
        (FrameKind::Activate, stage::FOR_MANA) if activate::trigger_unseen(cx, top)? => {
            Some(Went::Unseen)
        }
        (FrameKind::Replace, _) if cx.env.derive.prog.has_chance_rows() => Some(Went::Unseen),
        _ => None,
    })
}

/// Gives the frame on top the answer `code`; false where it refuses it.
pub(in crate::control) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    top: super::FrameRef,
    ask: Ask,
    code: u32,
) -> Result<bool, StepError> {
    let d = Decision {
        seat: ask.seat,
        answerer: ask.answerer,
        kind: ask.kind,
        topic: Topic::Plain,
        frame: top.at,
        count: 0,
        tag: 0,
    };
    match super::resume(cx, top, d, code) {
        Ok(_) => Ok(true),
        Err(StepError::OutOfRange) => Ok(false),
        Err(e) => Err(e),
    }
}
