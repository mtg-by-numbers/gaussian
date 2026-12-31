//! `gx-core::control::question::packed::held`: a plan of the packed search played to the end by the
//! rules code (debug builds, for tests, on a copy of the game).
//!
//! The mana abilities are made already ([`super::steps::ask`]). Here the play itself is begun if it is
//! not, and paid: who helps, what delve exiles, what its parts take and which mana is spent come from
//! the plan, every other answer (a target, a mode, a number) from a [`Script`], which goes through all
//! of them from one copy of the game to the next.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Packed rows".

use super::steps::{Way, help, named, spends};
use super::*;
use crate::control::{Ask as Asks, DecisionKind, Flow, pay, real};
use crate::legal::{self, Sink};

/// Answers of a [`Script`].
const ANSWERS: usize = 24;
/// Entries of a list that are read.
const LIST: usize = 64;
/// Handler runs of a play.
const RUNS: usize = 400;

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
        own: way.own,
        way: Some(way),
    });
    let depth = cx.g.regions().control.depth;
    let depth = match of {
        Of::Window(_) | Of::Rest(..) => depth - 1,
        Of::Play { code, .. } if starts(cx, seat, code)? => depth,
        // A cost with no play to it: nothing is begun.
        Of::Play { .. } | Of::Mana { .. } | Of::Made { .. } | Of::Spell { .. } => {
            return Ok(End::Unlisted("the play"));
        }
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
            if let Some(way) = hints.way {
                if let Some(e) = at_window(cx, top, way)? {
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

/// Answers the mana window of frame `f` as `way` has it.
fn at_window<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    way: &Way,
) -> Result<Option<End>, StepError> {
    let seat = pay::payer(cx, f);
    if !help(cx, f, seat, way)? {
        return Ok(Some(End::Unlisted("help or delve")));
    }
    if !pay::pool_pays(cx, f, seat)? {
        return Ok(Some(End::Unlisted("the mana")));
    }
    cx.set_pc(f.at, cast::stage::PAY)?;
    Ok(None)
}

/// What the plan has for the play, less what was named.
struct Hints<'w> {
    own: [u32; SLOT_WORDS],
    way: Option<&'w Way>,
}

impl Hints<'_> {
    const NONE: Self = Self {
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
        if costs && let Some(c) = named(&mut self.own, list) {
            return Ok(Some(c));
        }
        Ok(list.get(script.next(list.len())).copied())
    }
}
