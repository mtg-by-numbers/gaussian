//! `gx-server::spellbench`: SpellBench v2 two-seat (`n2`) session, redacted state & decision codec.
//! Design: [28-rl-interface-spec.md](../../../../docs/hld/28-rl-interface-spec.md), [27-decision-api.md](../../../../docs/hld/27-decision-api.md).

use gx_core::control::{
    self, Ctx, Decision, Env, FrameKind, Outcome, StepError as CoreErr, StoreRng, game,
};
use gx_core::legal::{self, Sink};
use gx_encode::view::{Board, SeatView, ViewerHandles};
use gx_policy::mode::{AutoDecision, ElideCounts, ElideReason, PlayMode};
use gx_state::journal::{Full, NoJournal};
use gx_state::store::n2::{Derived, Store};
use gx_state::{event::EventKind, rng::Xoshiro256, scratch::n2::Scratch};
use gx_view::{ce::part::Program, derive::Buffer};

use crate::{json::Out, record::Collect};

mod combat;
mod decision;
pub mod proto;
mod state;

use combat::{CombatChoice, CombatGroup, CombatStep};

type FullCx<'a, 'b> = Ctx<'a, 'b, Full, Collect, Store, StoreRng>;
type ReadCx<'a, 'b> = Ctx<'a, 'b, NoJournal, (), Store, StoreRng>;
type Posed = (Option<Decision>, Vec<u32>, Vec<u16>);
type Res<T> = Result<T, StepError>;

enum CombatAction {
    Ask,
    Done(u16),
    Elide(u16),
}

/// Summary of the session's current resting point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    pub done: bool,
    pub decider: Option<u8>,
    pub winner: Option<u8>,
    pub elide_counts: ElideCounts,
    pub action_count: usize,
}

/// Errors returned by [`Session`] operations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepError {
    GameOver,
    InvalidAction(usize),
    Engine(CoreErr),
    Halt(FrameKind),
    AutoLimit,
}

/// Clean-room two-seat (`n2`) SpellBench v2 session.
pub struct Session<P: Program> {
    buf: Box<(Store, Derived, Scratch, Collect)>,
    prog: P,
    mode: PlayMode,
    handles: [ViewerHandles; 2],
    elide: ElideCounts,
    posed: Posed,
    combat: Option<CombatGroup>,
}

impl<P: Program> Session<P> {
    /// Starts a standard two-seat (`n2`, 20 life) game from `decks`, `seed`, and `mode`.
    pub fn new(prog: P, decks: [&[u16]; 2], seed: u64, mode: PlayMode) -> Result<Self, StepError> {
        Self::init(prog, Store::EMPTY, seed, mode, Some(decks))
    }
    /// Wraps a hand-built `n2` [`Store`] and advances to the first non-elided decision or end.
    pub fn from_store(
        prog: P,
        mut st: Store,
        rng: Option<Xoshiro256>,
        seed: u64,
        mode: PlayMode,
    ) -> Result<Self, StepError> {
        rng.iter().for_each(|r| st.set_rng(r));
        Self::init(prog, st, seed, mode, None)
    }
    fn init(p: P, mut st: Store, s: u64, m: PlayMode, ds: Option<[&[u16]; 2]>) -> Res<Self> {
        st.rng()
            .is_none()
            .then(|| st.set_rng(&Xoshiro256::from_seed(s)));
        let mut sess = Self {
            buf: Box::new((st, Derived::ZERO, Scratch::ZERO, Collect::default())),
            prog: p,
            mode: m,
            handles: [ViewerHandles::new(s, 0), ViewerHandles::new(s, 1)],
            elide: ElideCounts::default(),
            posed: Posed::default(),
            combat: None,
        };
        if let Some(decks) = ds {
            let setup = game::Setup {
                decks: &decks,
                life: 20,
                format: gx_prog::format::FormatId::Standard as u8,
            };
            let opts = game::Options {
                autopay: m.engine_autopay(),
            };
            sess.run(|cx| game::start_with(cx, &setup, opts))
                .map_err(StepError::Engine)?;
        }
        sess.step_one(None)?;
        sess.advance_auto()?;
        Ok(sess)
    }
    /// Current frame summary.
    pub fn frame(&self) -> Frame {
        Frame {
            done: self.posed.0.is_none(),
            decider: self.posed.0.map(|d| d.answerer),
            winner: self.winner(),
            elide_counts: self.elide,
            action_count: self
                .combat
                .as_ref()
                .map_or(self.posed.2.len(), CombatGroup::len),
        }
    }
    /// Winning seat (`Some(0)` or `Some(1)`) when `done` and not a draw, else `None`.
    pub fn winner(&self) -> Option<u8> {
        let w = self.buf.0.header.seat_fields[5];
        (self.posed.0.is_none() && (w == 1 || w == 2)).then(|| w - 1)
    }
    /// Applies dense `action_id` and advances through auto-elisions without mutating on error.
    pub fn step(&mut self, a: usize) -> Result<Frame, StepError> {
        let d = self.posed.0.ok_or(StepError::GameOver)?;
        if let Some(grp) = self.combat.as_mut() {
            let &ch = grp.choices().get(a).ok_or(StepError::InvalidAction(a))?;
            match ch {
                CombatChoice::Skip(slot) => grp.skip(slot),
                CombatChoice::Code { raw_idx, .. } => self.step_one(Some((d.tag, raw_idx)))?,
            }
        } else {
            let &idx = self.posed.2.get(a).ok_or(StepError::InvalidAction(a))?;
            self.step_one(Some((d.tag, idx)))?;
        }
        self.advance_auto()?;
        Ok(self.frame())
    }
    /// Concedes the game for `seat` (`0` or `1`) and advances to the resulting terminal frame.
    pub fn concede(&mut self, s: u8) -> Frame {
        if self.posed.0.is_some() && s < 2 && self.run(|c| game::leave(c, 1 << s)) == Ok(true) {
            self.combat = None;
            let _ = self.step_one(None).and_then(|()| self.advance_auto());
        }
        self.frame()
    }
    /// Runs `PlayMode::auto_decision` and sequential combat group steps until terminal or an ask.
    pub fn advance_auto(&mut self) -> Result<(), StepError> {
        for _ in 0..4096 {
            let Some(d) = self.posed.0 else { return Ok(()) };
            if combat::is_combat(d.kind) {
                match self.sync_combat(d)? {
                    CombatAction::Ask => return Ok(()),
                    CombatAction::Done(idx) => {
                        self.combat = None;
                        self.step_one(Some((d.tag, idx)))?;
                    }
                    CombatAction::Elide(idx) => {
                        self.elide.record(ElideReason::ForcedSingle);
                        self.step_one(Some((d.tag, idx)))?;
                    }
                }
                continue;
            }
            let ((g, dr, x, _), mut src, mut log) = (&mut *self.buf, StoreRng, ());
            let mut env = Env::new(&mut src, &self.prog, x);
            let mut cx = ReadCx::new(g, dr, &mut log, &mut env);
            let (raw, vis) = (&self.posed.1, &self.posed.2);
            let f = vis.first().copied().unwrap_or(0);
            match self.mode.auto_decision(&mut cx, d, raw, vis.len(), f) {
                AutoDecision::Ask => return Ok(()),
                AutoDecision::Answer { index, reason } => {
                    self.elide.record(reason);
                    self.step_one(Some((d.tag, index)))?;
                }
            }
        }
        Err(StepError::AutoLimit)
    }
    fn sync_combat(&mut self, d: Decision) -> Result<CombatAction, StepError> {
        let grp = self.combat.get_or_insert_with(|| CombatGroup::new(d));
        let ((g, dr, x, _), mut src, mut log) = (&mut *self.buf, StoreRng, ());
        let mut env = Env::new(&mut src, &self.prog, x);
        let mut cx = ReadCx::new(g, dr, &mut log, &mut env);
        match grp
            .rebuild(&mut cx, d, &self.posed.1)
            .map_err(StepError::Engine)?
        {
            CombatStep::AutoDone(idx) => Ok(CombatAction::Done(idx)),
            CombatStep::Focused => {
                if self.mode.elide_forced
                    && grp.len() == 1
                    && let Some(&CombatChoice::Code { raw_idx, .. }) = grp.choices().first()
                {
                    return Ok(CombatAction::Elide(raw_idx));
                }
                Ok(CombatAction::Ask)
            }
        }
    }
    /// Writes the complete SpellBench v2 JSON frame for the current decider (or `p0` when `done`).
    pub fn write_frame_json<'a>(&mut self, out: &mut Out, name: impl Fn(u16) -> &'a str) {
        self.write_frame_json_for(self.posed.0.map_or(0, |d| d.answerer), out, name);
    }
    /// Writes the complete SpellBench v2 JSON frame projected strictly for `seat` (`0` or `1`).
    pub fn write_frame_json_for<'a>(&mut self, seat: u8, o: &mut Out, nm: impl Fn(u16) -> &'a str) {
        let (vw, winner, dec, e) = (seat.min(1), self.winner(), self.posed.0, self.elide);
        let (raw, vis) = (&self.posed.1, &self.posed.2);
        let cs: Vec<u32> = vis
            .iter()
            .filter_map(|&i| raw.get(usize::from(i)).copied())
            .collect();
        let ((g, d, x, _), p) = (&mut *self.buf, &self.prog);
        let m = dec.and_then(|d| {
            (d.answerer == vw && self.combat.is_none()).then(|| decision::meta(g, p, d, &cs))
        });
        let ok = gx_view::chars::pull(&*g, d, p, x).is_ok();
        let v = SeatView::new(Board::new(g, ok.then(|| d.view())), vw);
        let Some(h) = self.handles.get(usize::from(vw)) else {
            return;
        };
        let vh = (&v, h);
        o.obj().bool("done", dec.is_none());
        state::opt_str(o, "decider", dec.map(|d| state::seat_id(d.answerer)));
        state::opt_str(o, "winner", winner.map(state::seat_id));
        o.obj_at("elide_counts");
        o.uint("forced_single", e.forced_single);
        o.uint("pass_only", e.pass_only);
        o.uint("combat_damage", e.combat_damage);
        o.uint("total", e.total()).end_obj();
        state::write_state(o, vh, &nm);
        match (dec, &self.combat, m) {
            (Some(d), Some(grp), _) if d.answerer == vw => {
                decision::write_combat(o, vh, d, raw, grp.choices())
            }
            (Some(d), None, Some(m)) => decision::write(o, vh, p, d, &cs, m),
            _ => _ = o.raw("decision", "null"),
        }
        o.end_obj();
    }
    fn run<T>(&mut self, f: impl FnOnce(&mut FullCx<'_, '_>) -> T) -> T {
        let ((g, d, x, log), mut src) = (&mut *self.buf, StoreRng);
        let mut env = Env::new(&mut src, &self.prog, x);
        let out = f(&mut FullCx::new(g, d, log, &mut env));
        for ev in log.rows.drain(..).map(|r| r.ev) {
            if ev.event_kind() == Some(EventKind::Shuffle) {
                self.handles[0].on_shuffle(ev.seat());
                self.handles[1].on_shuffle(ev.seat());
            }
        }
        out
    }
    fn step_one(&mut self, ans: Option<(u32, u16)>) -> Result<(), StepError> {
        let out = self
            .run(|c| match ans {
                Some((t, i)) => control::apply::<Full, _, _, _>(c.g, c.d, c.log, c.env, t, i),
                None => control::step::<Full, _, _, _>(c.g, c.d, c.log, c.env),
            })
            .map_err(StepError::Engine)?;
        let Outcome::Decision(d) = out else {
            self.posed = Posed::default();
            self.combat = None;
            return match out {
                Outcome::Halt(k) => Err(StepError::Halt(k)),
                _ => Ok(()),
            };
        };
        let (g, dr, x, _) = &mut *self.buf;
        let mut cs = legal::posed(&*x, &*g, &d).map_or_else(Vec::new, <[u32]>::to_vec);
        if cs.is_empty() && d.count > 0 {
            cs.resize(usize::from(d.count), 0);
            let (mut src, mut log, mut s) = (StoreRng, (), Sink::all(&mut cs));
            let mut env = Env::new(&mut src, &self.prog, x);
            let mut cx = ReadCx::new(g, dr, &mut log, &mut env);
            if let Some(f) = cx.frame(d.frame) {
                legal::enumerate(&mut cx, f, d.kind, &mut s);
            }
            let n = s.count() as usize;
            cs.truncate(n);
        }
        let mut idx = vec![0u16; cs.len()];
        let n = self.mode.filter_codes(d.kind, &cs, &mut idx);
        idx.truncate(n);
        if !combat::is_combat(d.kind) {
            self.combat = None;
        }
        self.posed = (Some(d), cs, idx);
        Ok(())
    }
}
