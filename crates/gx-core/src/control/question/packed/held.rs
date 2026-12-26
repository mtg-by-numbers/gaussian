//! `gx-core::control::question::packed::held`: a plan of the packed search played to the end by the
//! rules code (debug builds, for tests, on a copy of the game).
//!
//! The mana abilities are made already ([`super::steps::ask`]). Here the play itself is begun if it is
//! not, and paid: who helps, what delve exiles, what its parts take and which mana is spent come from
//! the plan, every other answer (a target, a mode, a number) from a [`Script`], which goes through all
//! of them from one copy of the game to the next.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Packed rows".

use super::steps::{Way, spends};
use super::*;
use crate::control::cast::{convoke, delve};
use crate::control::{Ask as Asks, DecisionKind, Flow, pay, real};
use crate::legal::{self, Sink, class, class_of, code};

/// Answers of a [`Script`].
const ANSWERS: usize = 24;
/// Entries of a list that are read.
const LIST: usize = 64;
/// Handler runs of a play.
const RUNS: usize = 400;
/// The code of slot 0 in a list of objects.
const FIRST: u32 = 16;

/// The answers of one run to what the plan does not say, and how many there were for each.
#[derive(Clone, Copy, Debug, Default)]
pub struct Script {
    say: [(u16, u16); ANSWERS],
    at: usize,
}

impl Script {
    /// The number of the next answer, of `n`.
    fn next(&mut self, n: usize) -> usize {
        let Some(s) = self.say.get_mut(self.at) else {
            return 0;
        };
        self.at += 1;
        s.1 = n as u16;
        usize::from(s.0)
    }

    /// The script of the next run; `None` after the last.
    pub fn after(mut self) -> Option<Self> {
        let n = self.at.min(ANSWERS);
        for i in (0..n).rev() {
            let s = self.say.get_mut(i)?;
            if s.0 + 1 < s.1 {
                s.0 += 1;
                self.at = 0;
                self.say.get_mut(i + 1..)?.fill((0, 0));
                return Some(self);
            }
        }
        None
    }
}

/// How a play ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// It is paid.
    Paid,
    /// It is announced, and its payment window is open: the game stands there.
    Window(FrameRef),
    /// The rules code does not list it, or not the answer that the plan has.
    Unlisted(&'static str),
    /// It was given up at this stage of its frame.
    GivenUp(u16),
    /// It did not end.
    Far,
}

/// Begins the play `code` of `seat` and answers up to its payment window.
pub fn begin<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, code): (u8, u32),
    script: &mut Script,
) -> Result<End, StepError> {
    let depth = cx.g.regions().control.depth;
    if !starts(cx, seat, code)? {
        return Ok(End::Unlisted("the play"));
    }
    let mut hints = Hints::NONE;
    go(cx, depth, &mut hints, true, script)
}

fn starts<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    code: u32,
) -> Result<bool, StepError> {
    let top = cx.top().ok_or(StepError::NoGame)?;
    let ask = Asks {
        seat,
        answerer: seat,
        kind: DecisionKind::Priority,
    };
    real::answer(cx, top, ask, code)
}

/// Plays `of` from the board after the plan's mana abilities to the end; with no `way` every answer is
/// the script's, those of the payment window too.
pub fn play<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, of): (u8, Of),
    way: Option<&Way>,
    script: &mut Script,
) -> Result<End, StepError> {
    let mut hints = way.map_or(Hints::NONE, |way| Hints {
        help: way.help,
        delve: way.delve,
        own: way.own,
        way: Some(way),
    });
    let depth = cx.g.regions().control.depth;
    let depth = match of {
        Of::Window(_) => depth - 1,
        Of::Play { code, .. } if starts(cx, seat, code)? => depth,
        // A cost with no play to it: nothing is begun.
        Of::Play { .. } | Of::Mana { .. } => return Ok(End::Unlisted("the play")),
    };
    go(cx, depth, &mut hints, false, script)
}

/// Runs the frames above `depth` until they are gone, or with `stops` to the payment window.
fn go<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    depth: u8,
    hints: &mut Hints<'_>,
    stops: bool,
    script: &mut Script,
) -> Result<End, StepError> {
    let mut ends = None;
    for _ in 0..RUNS {
        let top = cx.top().ok_or(StepError::NoGame)?;
        let above = cx.g.regions().control.depth.saturating_sub(depth);
        if above == 0 {
            return Ok(ended(ends));
        }
        let (window, paid) = place_of(top);
        if above == 1 {
            ends = Some((top.pc, paid));
        }
        if above == 1 && window {
            if stops {
                return Ok(End::Window(top));
            }
            if hints.way.is_some() {
                if let Some(e) = at_window(cx, top, hints)? {
                    return Ok(e);
                }
                continue;
            }
        }
        match super::super::super::dispatch(cx, top)? {
            Flow::Continue => {}
            Flow::Over | Flow::Halt(_) => return Ok(End::Far),
            Flow::Decide(ask) => {
                let Some(c) = hints.say(cx, top, ask, script)? else {
                    return Ok(End::Unlisted("an answer"));
                };
                if !real::answer(cx, top, ask, c)? {
                    return Ok(End::Unlisted("an answer refused"));
                }
            }
        }
    }
    Ok(End::Far)
}

/// How a play ended whose frame was at stage `ends` last, and whether it was paid there.
fn ended(ends: Option<(u16, bool)>) -> End {
    match ends {
        Some((_, true)) => End::Paid,
        Some((pc, _)) => End::GivenUp(pc),
        None => End::Unlisted("the play"),
    }
}

/// Whether the play in frame `f` is at its payment window, and whether it is paid.
fn place_of(f: FrameRef) -> (bool, bool) {
    use activate::stage;
    match (f.kind, f.pc) {
        (FrameKind::Cast, cast::stage::MANA) | (FrameKind::Activate, stage::MANA) => (true, false),
        (FrameKind::Cast, cast::stage::COMMIT)
        | (FrameKind::Activate, stage::COMMIT | stage::FOR_MANA) => (false, true),
        _ => (false, false),
    }
}

/// Answers the mana window of frame `f`: help and delve, then the end of it.
fn at_window<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    hints: &mut Hints<'_>,
) -> Result<Option<End>, StepError> {
    let seat = pay::payer(cx, f);
    let some = |s: &[u32; SLOT_WORDS]| s.iter().any(|&w| w != 0);
    if some(&hints.help) {
        return Ok(
            match convoke::answer(cx, f, seat, code(class::CHOOSE, convoke::OPEN)) {
                Ok(()) => None,
                Err(_) => Some(End::Unlisted("help")),
            },
        );
    }
    if some(&hints.delve) {
        return Ok(
            match delve::answer(cx, f, seat, code(class::CHOOSE, delve::OPEN)) {
                Ok(()) => None,
                Err(_) => Some(End::Unlisted("delve")),
            },
        );
    }
    if !pay::pool_pays(cx, f, seat)? {
        return Ok(Some(End::Unlisted("the mana")));
    }
    cx.set_pc(f.at, cast::stage::PAY)?;
    Ok(None)
}

/// What the plan has for the play, less what was named.
struct Hints<'w> {
    help: [u32; SLOT_WORDS],
    delve: [u32; SLOT_WORDS],
    own: [u32; SLOT_WORDS],
    way: Option<&'w Way>,
}

impl Hints<'_> {
    const NONE: Self = Self {
        help: [0; SLOT_WORDS],
        delve: [0; SLOT_WORDS],
        own: [0; SLOT_WORDS],
        way: None,
    };

    fn say<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        top: FrameRef,
        ask: Asks,
        script: &mut Script,
    ) -> Result<Option<u32>, StepError> {
        let mut buf = [0u32; LIST];
        let mut sink = Sink::head(&mut buf);
        legal::try_enumerate(cx, top, ask.kind, &mut sink)?;
        let n = (sink.count() as usize).min(LIST);
        let list = buf.get(..n).unwrap_or(&[]);
        if list.is_empty() && matches!(top.kind, FrameKind::Cast | FrameKind::Activate) {
            return Err(StepError::OutOfRange);
        }
        let Some(way) = self.way else {
            return Ok(list.get(script.next(list.len())).copied());
        };
        let of = match top.kind {
            FrameKind::Choose => cx.frame(top.below).unwrap_or(top),
            _ => top,
        };
        let (cast, act) = (of.kind == FrameKind::Cast, of.kind == FrameKind::Activate);
        if (cast || act) && top.kind != FrameKind::Choose && top.pc == cast::stage::PAY {
            let named = spends(cx, top, list, way.pays())?;
            return Ok(named.or(list.first().copied()));
        }
        let costs = cast && of.pc == cast::stage::COSTS || act && of.pc == activate::stage::COSTS;
        let sets = match of.pc {
            _ if costs => &mut self.own,
            cast::stage::MANA if cast && self.help.iter().any(|&w| w != 0) => &mut self.help,
            cast::stage::MANA if cast => &mut self.delve,
            _ => return Ok(list.get(script.next(list.len())).copied()),
        };
        if let Some(c) = named(sets, list) {
            return Ok(Some(c));
        }
        if of.pc == cast::stage::MANA && cast {
            // The rest cannot help any more.
            *sets = [0; SLOT_WORDS];
            return Ok(done(list));
        }
        Ok(list.get(script.next(list.len())).copied())
    }
}

/// The first entry of `list` that names an object of `sets`, which is taken off; the end of the list
/// once none is left there.
fn named(sets: &mut [u32; SLOT_WORDS], list: &[u32]) -> Option<u32> {
    if sets.iter().all(|&w| w == 0) {
        return done(list);
    }
    let slot = |c: u32| u16::try_from(legal::arg_of(c).checked_sub(FIRST)?).ok();
    let mine =
        |c: &&u32| class_of(**c) == class::CHOOSE && slot(**c).is_some_and(|s| hand::has(sets, s));
    let c = *list.iter().find(mine)?;
    let s = slot(c)?;
    *sets.get_mut(usize::from(s) / 32)? &= !(1 << (s % 32));
    Some(c)
}

/// The entry of `list` that ends it.
fn done(list: &[u32]) -> Option<u32> {
    list.iter().find(|&&c| class_of(c) == class::DONE).copied()
}
