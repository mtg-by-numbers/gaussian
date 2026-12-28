//! `gx-scenario::run::engine::places`: the target places that the rules code passed over with no
//! question, read from the stack object's own targets and from the rules code's own lists.

use super::{CoreEngine, Counts, Either, Game, Layout, ScenarioTape};
use core::mem::offset_of;
use gx_core::control::cast::{self, stage};
use gx_core::control::{Ctx, DecisionKind, Env, FrameKind, StepError, Topic, frame_at, kind};
use gx_core::legal::{Sink, class, code, operand};
use gx_state::event::stack_word;
use gx_state::journal::Full;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::store::{self, ObjRef};
use gx_state::zone;

pub(super) type Cx<'a, 'e, G> = Ctx<'a, 'e, Full, Counts, G, ScenarioTape>;

/// `derived` as it is.
pub(super) fn copy<G: Layout>(g: &mut Game<G>) -> Box<G::Derived> {
    let mut to = G::fresh_derived();
    G::copy_derived(&g.d, &mut to);
    to
}

/// Runs `f` on a copy of the game.
pub(super) fn on_copy<G: Layout, R>(g: &mut Game<G>, f: impl FnOnce(&mut Cx<'_, '_, G>) -> R) -> R {
    let (mut s, mut d, mut walk, mut log) = (g.g.clone(), copy(g), G::fresh_walk(), g.log.clone());
    let mut tape = g.tape.clone();
    let mut env = Env::new(&mut tape, &g.prog, &mut *walk);
    let mut cx = Cx::<G>::new(&mut s, &mut d, &mut log, &mut env);
    f(&mut cx)
}

macro_rules! on_game {
    ($self:expr, $g:ident => $body:expr, $none:expr) => {
        match &mut $self.game {
            Some(Either::N2($g)) => $body,
            Some(Either::N4($g)) => $body,
            Some(Either::N8($g)) => $body,
            None => $none,
        }
    };
}

impl CoreEngine {
    /// The copies on the stack that `by` controls, as object numbers, the top one first.
    pub fn copies_on_stack(&mut self, by: u8) -> Vec<u32> {
        on_game!(self, g => g.copies_on_stack(by), Vec::new())
    }

    /// The targets of the copy `copy`, as `CHOOSE` operands, when each but those at the places
    /// `asked` is the one that the rules code would list if it asked for that target now
    /// (CR 707.10c); else `None`.
    pub fn only_targets_of_copy(&mut self, copy: u32, asked: &[usize]) -> Option<Vec<u32>> {
        on_game!(self, g => g.only_targets_of_copy(ObjRef::from_u32(copy), asked), None)
    }

    /// The copy whose new targets are asked for now, and the place of the target asked about
    /// (CR 707.10c).
    pub fn copy_asked(&mut self) -> Option<(u32, usize)> {
        on_game!(self, g => g.copy_asked(), None)
    }

    /// How many target words of a triggered ability come before the one that is asked now and have
    /// no target (CR 603.3d, 601.2c); 0 for any other question.
    pub fn target_words_without_one(&mut self) -> usize {
        on_game!(self, g => g.target_words_without_one(), 0)
    }
}

impl<G: Layout> Game<G> {
    fn copies_on_stack(&mut self, by: u8) -> Vec<u32> {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::stack(r.n))
            .iter()
            .filter_map(|&slot| {
                let s = r.slots.get(usize::from(slot))?;
                let mine = s.status & zone::status::COPY != 0 && s.controller() == by;
                let incarnation = s.incarnation;
                mine.then(|| ObjRef { slot, incarnation }.to_u32())
            })
            .collect()
    }

    fn copy_asked(&mut self) -> Option<(u32, usize)> {
        let dec = self.pending().ok()??;
        let r = self.g.regions();
        let f = frame_at(r.frames, r.control.used, dec.frame)
            .filter(|f| f.kind == FrameKind::Cast && f.pc == stage::TARGETS)?;
        let at = usize::from(f.at);
        let place = usize::from(*r.frames.get(at + offset_of!(CastFrame, cursor))?);
        let copy = cast::asker(&mut *self.g, dec.frame)?;
        let r = self.g.regions();
        let s = r.slots.get(usize::from(store::resolve(r.slots, copy)?))?;
        (s.status & zone::status::COPY != 0).then_some((copy.to_u32(), place))
    }

    fn only_targets_of_copy(&mut self, copy: ObjRef, asked: &[usize]) -> Option<Vec<u32>> {
        let (by, row) = {
            let r = self.g.regions();
            let s = r.slots.get(usize::from(store::resolve(r.slots, copy)?))?;
            let (first, n) = stack_word::run(s.targets_at)?;
            let mut row = Vec::with_capacity(n);
            for (i, t) in r.targets.get(first..first + n)?.iter().enumerate() {
                match t.to_u32() {
                    stack_word::UNCHOSEN => {}
                    seat if seat < gx_core::exec::SEAT_LIMIT => row.push((i, seat)),
                    // A target that is gone is no legal one.
                    _ => row.push((
                        i,
                        operand::OBJECT_BASE + u32::from(store::resolve(r.slots, *t)?),
                    )),
                }
            }
            (s.controller(), row)
        };
        let only = on_copy(self, |cx| -> Result<bool, StepError> {
            cast::begin_new_targets(cx, by, copy)?;
            let asks = |f: &gx_core::control::FrameRef| {
                f.kind == FrameKind::Cast && f.pc == stage::TARGETS
            };
            let Some(f) = cx.top().filter(asks) else {
                return Ok(false);
            };
            for &(i, target) in row.iter().filter(|w| !asked.contains(&w.0)) {
                cx.set(
                    usize::from(f.at) + offset_of!(CastFrame, cursor),
                    1,
                    i as u64,
                )?;
                let mut out = [0u32; 2];
                let mut sink = Sink::all(&mut out);
                cast::enumerate(cx, f, DecisionKind::Choose, &mut sink)?;
                if sink.count() != 1 || out[0] != code(class::CHOOSE, target) {
                    return Ok(false);
                }
            }
            Ok(!row.is_empty())
        });
        matches!(only, Ok(true)).then(|| row.into_iter().map(|t| t.1).collect())
    }

    fn target_words_without_one(&mut self) -> usize {
        let Ok(Some(dec)) = self.pending() else {
            return 0;
        };
        let pc = {
            let r = self.g.regions();
            match frame_at(r.frames, r.control.used, dec.frame) {
                Some(f) if f.kind == FrameKind::TriggerOrder => f.pc,
                _ => return 0,
            }
        };
        // The stage counts the target words from its first one on.
        let place = (0..=pc)
            .rev()
            .take_while(|&pc| kind::topic_of(FrameKind::TriggerOrder, pc, 0) == Topic::Target)
            .count()
            .saturating_sub(1);
        let Some(o) = cast::asker(&mut *self.g, dec.frame) else {
            return 0;
        };
        let r = self.g.regions();
        let run = r
            .slots
            .get(usize::from(o.slot))
            .and_then(|s| stack_word::run(s.targets_at));
        // No run is written before the first target is chosen.
        run.map_or(place, |(first, n)| {
            let row = r.targets.get(first..first + place.min(n)).unwrap_or(&[]);
            row.iter()
                .filter(|t| t.to_u32() == stack_word::UNCHOSEN)
                .count()
        })
    }
}
