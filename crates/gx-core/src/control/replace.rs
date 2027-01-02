//! `gx-core::control::replace`: Replace: CR 616.1 order and choices.
//!
//! Design: [07-replacement.md](../../../../docs/hld/07-replacement.md) ("Data",
//! "Replace frame step"), [04-control-stack.md](../../../../docs/hld/04-control-stack.md)
//! (frame table); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//!
//! The `Replace` frame holds a staged event batch while a CR 616.1 choice is
//! open (D2, D7): the cursor row's applied set and candidates, the decider,
//! the batch id, the result bits, the rows inline, 16 bytes each, and the
//! applied sets of the rows after the cursor as runs of equal sets (CR
//! 614.5, 616.1f; a row in no run holds the empty set). Field offsets come
//! from the generated `ReplaceFrame` (07-replace-frame.toml), drawn at four
//! seats: its E-bit sets scale with S, the rest follows them. The frame poses
//! its choice itself (see the handoff's doc conflicts: 04 has it push a
//! `Choose` frame); the legal list is one code per candidate entry,
//! ascending, by 07's pinned entry numbering, which the answer checks first.
//! The answer is atomic: phase 1 runs on the frame's rows before anything is
//! written, and the pop and phases 2 to 4 (`crate::act`), or the next
//! frame's push, run under one undo mark.

use core::mem::offset_of;

use gx_state::event::{EmitError, EmitStore, commit_guard, guard, undo_guard};
use gx_state::journal::{Capacity, CapacityExceeded, FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d07_replacement::ReplaceFrame;
use gx_view::repl_index::{self, Bits};

use super::{
    Ask, Ctx, Decision, DecisionKind, Env, Flow, FrameKind, FrameRef, GameStore, StepError, choose,
    push_frame, replace_run, replace_size,
};
use crate::act;
use crate::legal::{class, class_of, code};
use crate::replace::{self as repl, Chosen, MAX_ROWS, Phase1, ReplError, Rows};

mod buried;
mod decode;
mod entry;
mod legal;
mod packed;
mod ran;
mod rebuild;
mod source;
mod stage;
pub(super) use buried::translate_buried;
use decode::Frame;
pub use decode::{batch_rows, cursor_event, load, protection_ordered};
pub(super) use entry::answer as entry_answer;
pub(super) use entry::counters::options as counter_options;
pub(super) use entry::devour::picked as entry_picked;
pub(super) use entry::entry_except;
use entry::entry_run;
pub(super) use entry::price::most_life;
pub(super) use entry::tribute::options as tribute_options;
pub(crate) use entry::tucked;
pub(super) use entry::{ahead_chapters, asked_link};
pub(super) use entry::{copy_choice, copy_options, host_choice, hosts, subject};
use legal::{chance_cost, check_entry, own_open};
pub use legal::{choices, enumerate, has_own_cand};
pub(crate) use ran::{already, amount as damage_before, cause, replaced, resolves};
pub(in crate::control) use ran::{ended, is_routine};
pub(crate) use rebuild::Waiting;
pub(super) use rebuild::{Keys, entry_replace_frame, rebuilt};
pub use source::{entering, offered};
use stage::{payload_need, put_rows};

/// The frame's stage: waiting on the decider's choice. With no candidate open it waits on a choice
/// of the entering permanent whose own option was applied (CR 614.12a, 616.1e): the row, its applied
/// set and the rows after it stay, and phase 1 goes on from the row after the answer.
pub const CHOOSE: u16 = 1;

/// The frame's stage: waiting on the entering permanents' "as this enters,
/// choose ..." choices (CR 614.1c, 614.12), after phase 1 has finished and
/// before phases 2 to 4 commit the batch.
pub const ENTRY: u16 = 2;

/// The frame's stage: waiting on a read-ahead Saga's chosen number of lore
/// counters before phase 1 runs on the batch (CR 702.155b, 614.12), so the
/// replacements of the entering counters modify the chosen number, not a
/// placeholder. After the last such answer phase 1 runs on the batch.
pub const AHEAD: u16 = 3;

/// The frame's stage: a routine is to be run in place of the draw at the cursor (CR 614.6, 614.11; [`ran`]).
pub const RUN: u16 = 4;

/// The frame's stage: that routine runs in the frame above; once it is done phase 1 goes on behind the draw.
pub const RAN: u16 = 5;

/// `ReplaceFrame.chosen` bit 0: the entering object's own entry (`OWN_ENTRY`)
/// is one of the open CR 616.1e candidates at `cursor`.
pub(super) const OWN_CAND: u16 = 1;

/// What [`suspend`] writes into a new frame besides the rows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Open {
    /// The batch id.
    pub batch: u16,
    /// The row being replaced; rows before it are final.
    pub cursor: usize,
    /// Its earliest-class candidates (CR 616.1).
    pub cand: Bits,
    /// Whether the entering object's own entry (`OWN_ENTRY`) is also open.
    pub own_cand: bool,
    /// The seat that chooses.
    pub decider: u8,
}

/// Byte offsets inside a `Replace` frame at slot count S.
#[derive(Clone, Copy, Debug)]
struct Off {
    s: usize,
    sets: usize,
    tail: usize,
}

const fn rel(field: usize) -> usize {
    field - offset_of!(ReplaceFrame, decider)
}

/// A run's fields after its first row's u16 (07-replace-frame.toml).
const RUN_LEN: usize = offset_of!(ReplaceFrame, run_len) - offset_of!(ReplaceFrame, run_first);
const RUN_SET: usize = offset_of!(ReplaceFrame, run_applied) - offset_of!(ReplaceFrame, run_first);

impl Off {
    const fn at(s: usize) -> Self {
        let sets = super::replace_set(s);
        Self {
            s,
            sets,
            tail: offset_of!(ReplaceFrame, applied) + 2 * sets,
        }
    }
    const fn applied(&self) -> usize {
        offset_of!(ReplaceFrame, applied)
    }
    const fn cand(&self) -> usize {
        self.applied() + self.sets
    }
    const fn decider(&self) -> usize {
        self.tail
    }
    const fn runs(&self) -> usize {
        self.tail + rel(offset_of!(ReplaceFrame, runs))
    }
    const fn step(&self) -> usize {
        self.tail + rel(offset_of!(ReplaceFrame, step))
    }
    const fn result(&self) -> usize {
        self.tail + rel(offset_of!(ReplaceFrame, result))
    }
    const fn chosen(&self) -> usize {
        self.tail + rel(offset_of!(ReplaceFrame, chosen))
    }
    const fn batch(&self) -> usize {
        self.tail + rel(offset_of!(ReplaceFrame, batch))
    }
    const fn count(&self) -> usize {
        self.tail + rel(offset_of!(ReplaceFrame, count))
    }
    const fn cursor(&self) -> usize {
        self.tail + rel(offset_of!(ReplaceFrame, cursor))
    }
    const fn rows(&self) -> usize {
        self.tail + rel(offset_of!(ReplaceFrame, rows))
    }
    /// Run `j` of a frame with `k` rows.
    const fn run(&self, k: usize, j: usize) -> usize {
        self.rows() + 16 * k + j * replace_run(self.s)
    }
    const fn pay(&self) -> usize {
        self.tail + rel(offset_of!(ReplaceFrame, pay))
    }
}

/// Applied-set runs a frame holds; more is a counted capacity stall.
pub const MAX_RUNS: usize = 32;

/// Payload words a frame holds (two 99-card shuffle orders and more); more
/// is a counted capacity stall.
pub const MAX_PAY: usize = 256;

/// The largest frame body: eight seats, [`MAX_ROWS`] rows, [`MAX_RUNS`]
/// runs, [`MAX_PAY`] payload words.
const MAX_BODY: usize = replace_size(gx_state::store::n8::S, MAX_ROWS, MAX_RUNS, MAX_PAY);

/// The small tier of [`suspend`]'s staging buffers, in bytes.
const SMALL_BODY: usize = 1024;

fn put(body: &mut [u8], at: usize, bytes: &[u8]) {
    if let Some(x) = body.get_mut(at..at + bytes.len()) {
        x.copy_from_slice(bytes);
    }
}

fn stall(need: usize, free: usize) -> StepError {
    StepError::Stall(CapacityExceeded {
        what: Capacity::Frames,
        need: need as u32,
        free: free as u32,
    })
}

/// The run table `suspend` builds once: the runs after the cursor and how
/// many there are (07 "Data").
type Stage<'a> = (&'a [(u16, u16); MAX_RUNS], usize);

/// The applied-set runs of the rows after `cursor`, as (first row, rows):
/// each maximal stretch of rows holding one non-empty set (CR 614.5). A row
/// in no run holds the empty set. Returns the run count.
fn runs_of(
    rows: &Rows<'_>,
    cursor: usize,
    out: &mut [(u16, u16); MAX_RUNS],
) -> Result<usize, StepError> {
    let mut m: usize = 0;
    for i in cursor + 1..rows.n {
        let a = rows.applied_of(i);
        if repl_index::is_empty(&a) {
            continue;
        }
        if let Some(r) = m.checked_sub(1).and_then(|j| out.get_mut(j))
            && usize::from(r.0) + usize::from(r.1) == i
            && rows.applied_of(usize::from(r.0)) == a
        {
            r.1 += 1;
            continue;
        }
        *out.get_mut(m).ok_or_else(|| stall(m + 1, MAX_RUNS))? = (i as u16, 1);
        m += 1;
    }
    Ok(m)
}

/// Writes the runs `runs` of `rows` into `body` (offsets less the header).
#[inline]
fn put_runs(body: &mut [u8], o: &Off, rows: &Rows<'_>, runs: &[(u16, u16)]) {
    let mut set = [0u8; repl_index::SET_BYTES];
    for (j, &(first, len)) in runs.iter().enumerate() {
        let at = o.run(rows.n, j) - 8;
        put(body, at, &first.to_le_bytes());
        put(body, at + RUN_LEN, &len.to_le_bytes());
        repl_index::to_bytes(&rows.applied_of(usize::from(first)), &mut set);
        put(body, at + RUN_SET, set.get(..o.sets).unwrap_or(&[]));
    }
}

/// Moves the staged batch `rows` into a new `Replace` frame at a choice
/// (D2, D7) and returns its offset: every row, the cursor row's applied set,
/// the applied sets of the rows after it (CR 614.5, 616.1f) and the payload
/// its `Shuffle`, `ShieldAdd`, `LibraryOrder` and `CeAdd` rows index in
/// `payload`. A full stack, or more than
/// [`MAX_RUNS`] runs or [`MAX_PAY`] payload words, is a counted stall.
pub fn suspend<J: Journal, L: FullLog + ?Sized, G: EmitStore>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    rows: &Rows<'_>,
    open: &Open,
    payload: &[u16],
) -> Result<u16, StepError> {
    suspend_step::<J, L, G>((CHOOSE, false), g, d, log, rows, open, payload)
}

/// Moves the staged batch `rows` into a new `Replace` frame that runs the routine at row `cursor` in place of
/// a draw (CR 614.6, 614.11; [`ran`]).
#[cold]
#[inline(never)]
pub(crate) fn suspend_run<J: Journal, L: FullLog + ?Sized, G: EmitStore>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    rows: &mut Rows<'_>,
    (batch, cursor): (u16, usize),
    payload: &[u16],
) -> Result<act::Acted, act::ActError>
where
    G::Derived: gx_view::derive::Buffer,
{
    ran::name(&*d, rows, cursor)?;
    let open = Open {
        batch,
        cursor,
        cand: repl_index::EMPTY,
        own_cand: false,
        decider: 0,
    };
    let frame = suspend_step::<J, L, G>((RUN, false), g, d, log, rows, &open, payload)
        .map_err(act::ActError::Frame)?;
    Ok(act::Acted::waits(rows, frame, batch))
}

/// Moves the staged batch `rows` into a new `Replace` frame at its entry
/// stage (CR 614.1c, 614.12) and returns its offset: the batch waits while
/// each entering permanent's controller answers its "as this enters, choose
/// ..." ([`entry_run`]), and phases 2 to 4 commit the batch after the last
/// answer.
pub fn suspend_entry<J: Journal, L: FullLog + ?Sized, G: EmitStore>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    rows: &Rows<'_>,
    batch: u16,
    payload: &[u16],
) -> Result<u16, StepError> {
    let open = Open {
        batch,
        cursor: 0,
        cand: repl_index::EMPTY,
        own_cand: false,
        decider: 0,
    };
    suspend_step::<J, L, G>((ENTRY, false), g, d, log, rows, &open, payload)
}

/// Moves the staged batch `rows` into a new `Replace` frame at its read-ahead
/// stage (CR 702.155b, 614.12). A `cursor` of 0: phase 1 has not run on the batch yet. Else the
/// question is about the token that the creation row `cursor - 1` makes: its creation is settled
/// (CR 616.1g) and phase 1 goes on from that place after the answers ([`asked`]). With [`repl::TURN`] it is
/// about the rows of the player that begin at row `cursor - 1` (CR 101.4).
pub fn suspend_ahead<J: Journal, L: FullLog + ?Sized, G: EmitStore>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    rows: &Rows<'_>,
    (batch, cursor): (u16, usize),
    payload: &[u16],
) -> Result<u16, StepError> {
    // Engine point (CR 614.5, 616.1g, wrong): the question saves no place.
    let cursor = if !entry::turns::is_turn(cursor)
        && gx_state::mutant::on("early-question-forgets-creation")
    {
        0
    } else {
        cursor
    };
    let open = Open {
        batch,
        cursor,
        cand: repl_index::EMPTY,
        own_cand: false,
        decider: 0,
    };
    suspend_step::<J, L, G>((AHEAD, false), g, d, log, rows, &open, payload)
}

/// The row a frame at stage `step` with `cursor` asks about, whose applied set and those of the rows
/// behind it are saved; `None` when nothing is saved: phase 1 is over, or has not run.
///
/// At the read-ahead stage it is the first row of the player asked, or the first creation from row `cursor - 1` on: the rows an answer puts
/// before the token (a sacrifice, CR 702.82a) come first and still meet phase 1.
fn asked(step: u16, rows: &[gx_state::event::Event], cursor: usize) -> Option<usize> {
    match step {
        CHOOSE | RUN | RAN => Some(cursor),
        AHEAD if cursor & repl::TURN != 0 => {
            Some(entry::turns::place(cursor).saturating_sub(1)).filter(|&i| i < rows.len())
        }
        AHEAD if cursor > 0 => (cursor - 1..rows.len()).find(|&i| {
            rows.get(i)
                .is_some_and(crate::act::entering::late::is_create)
        }),
        _ => None,
    }
}

/// [`suspend`] at stage `step`. When the control stack has no room, or `pack` says that a question
/// above the plain frame had none, the rows are packed ([`packed`]).
fn suspend_step<J: Journal, L: FullLog + ?Sized, G: EmitStore>(
    (step, pack): (u16, bool),
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    rows: &Rows<'_>,
    open: &Open,
    payload: &[u16],
) -> Result<u16, StepError> {
    // The staging buffers are zeroed on entry, so a frame that fits the
    // small tier (the frames of every bench and of play at this size) pays
    // for it, not for the widest frame there can be (W6-8).
    let s = G::SLOTS;
    let mut runs = [(0u16, 0u16); MAX_RUNS];
    let m = match asked(step, rows.rows(), open.cursor) {
        Some(row) => runs_of(rows, row, &mut runs)?,
        None => 0,
    };
    let at = (&runs, m);
    // The frame is sized on the payload it will hold, not on the staging
    // slice the batch indexes: rows may alias one slice (07 "Data").
    let need = payload_need(g, rows, payload)?;
    if replace_size(s, rows.n, m, need.min(MAX_PAY)) <= SMALL_BODY {
        suspend_in::<SMALL_BODY, { SMALL_BODY / 2 }, J, L, G>(
            g,
            d,
            log,
            rows,
            open,
            payload,
            (step, pack, at),
        )
    } else {
        suspend_in::<MAX_BODY, { MAX_BODY.div_ceil(2) }, J, L, G>(
            g,
            d,
            log,
            rows,
            open,
            payload,
            (step, pack, at),
        )
    }
}

/// [`suspend_step`] with a body of at most `B` bytes and `W` staging words.
fn suspend_in<const B: usize, const W: usize, J: Journal, L: FullLog + ?Sized, G: EmitStore>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    rows: &Rows<'_>,
    open: &Open,
    payload: &[u16],
    (step, pack, runs): (u16, bool, Stage<'_>),
) -> Result<u16, StepError> {
    let (runs, m) = runs;
    let s = G::SLOTS;
    let o = Off::at(s);
    let k = rows.n;
    let mut body = [0u8; B];
    let p = put_rows(g, &mut body, rows, payload, (o.rows() - 8, o.run(k, m) - 8))?;
    let size = replace_size(s, k, m, p);
    let mut set = [0u8; repl_index::SET_BYTES];
    let applied =
        asked(step, rows.rows(), open.cursor).map_or(repl_index::EMPTY, |row| rows.applied_of(row));
    repl_index::to_bytes(&applied, &mut set);
    put(&mut body, o.applied() - 8, set.get(..o.sets).unwrap_or(&[]));
    repl_index::to_bytes(&open.cand, &mut set);
    put(&mut body, o.cand() - 8, set.get(..o.sets).unwrap_or(&[]));
    put(&mut body, o.decider() - 8, &[open.decider]);
    put(&mut body, o.step() - 8, &[step as u8]);
    put(&mut body, o.runs() - 8, &[m as u8]);
    put(&mut body, o.result() - 8, &[rows.result]);
    if step == CHOOSE && open.own_cand {
        put(&mut body, o.chosen() - 8, &OWN_CAND.to_le_bytes());
    }
    put(&mut body, o.batch() - 8, &open.batch.to_le_bytes());
    put(&mut body, o.count() - 8, &(k as u16).to_le_bytes());
    put(
        &mut body,
        o.cursor() - 8,
        &(open.cursor as u16).to_le_bytes(),
    );
    put(&mut body, o.pay() - 8, &(p as u16).to_le_bytes());
    put_runs(&mut body, &o, rows, runs.get(..m).unwrap_or(&[]));
    let Some(b) = body.get(..size - 8) else {
        return Err(stall(size, B));
    };
    let mut words = [0u16; W];
    let p = super::Push {
        kind: FrameKind::Replace,
        size,
        pc: step,
        flags: 0,
    };
    if !pack {
        let r = push_frame::<J, L, G>(g, d, log, &mut words, p, b);
        if !packed::no_room(&r) {
            return r;
        }
    }
    packed::push::<J, L, G>((g, d, log), rows.rows(), (step, open.cursor), b)
}

/// The `Replace` frame's handler: it poses the decider's choice, or, at the
/// entry stage, the next "as this enters, choose ..." (CR 614.1c, 614.12).
#[inline(never)]
pub fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    if f.flags != 0 {
        packed::check(cx.g, f)?;
    }
    let o = Off::at(G::SLOTS);
    match cx.read(f.at as usize + o.step(), 1) as u16 {
        ENTRY | AHEAD => return entry_run(cx, f),
        RUN => return ran::begin(cx, f),
        RAN => return ran::go_on(cx, f),
        _ if own_open(cx.g, f) => return entry_run(cx, f),
        _ => {}
    }
    let mut seat = cx.read(f.at as usize + o.decider(), 1) as u8;
    // Engine point (CR 616.1e): the active player orders, not the affected one.
    if gx_state::mutant::on("replace-decider-active") {
        seat = cx.g.regions().turn_plan.active;
    }
    // CR 800.4h: a decider who left the game: the next live seat in turn
    // order chooses (13 "Leave"); one mask test. After a departure the
    // rebuild ([`rebuild::rebuilt`]) drops every row of a left seat but its turn and
    // step rows (800.4j), so only such a row reaches this.
    let live = cx.live_mask();
    // Engine point (CR 800.4h): wrong, the departed decider keeps the choice.
    let answerer =
        if live & (1 << (seat & 7)) != 0 || gx_state::mutant::on("choice-stays-with-leaver") {
            seat
        } else {
            super::priority::next_live(seat, live, cx.seats())
        };
    Ok(Flow::Decide(Ask {
        seat,
        answerer,
        kind: DecisionKind::Choose,
    }))
}

/// Answers the choice with `action`'s operand (`entry` in bits 0..15, optional
/// shield split `amount` in bits 16..23): the `control::resume` hook (`apply`
/// has emitted `ChoiceMade`). An action that is not a `CHOOSE` code of a legal
/// candidate (or carries an out-of-range or disallowed amount) is refused
/// before anything is written (CR 615.7). ReplError maps
/// to `BadFrame` (staging to a stall) until `StepError` carries it.
#[inline(never)]
pub fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    d: Decision,
    action: u32,
) -> Result<(), StepError> {
    if class_of(action) == class::MANA {
        return repl::chance::activate_mana(cx, f, d.seat, action);
    }
    if class_of(action) != class::CHOOSE {
        return Err(StepError::OutOfRange);
    }
    let arg = crate::legal::arg_of(action);
    let chosen = Chosen {
        entry: (arg & 0xffff) as u16,
        amount: (arg >> 16) as u8,
    };
    let buried = buried::before(cx, f)?;
    match check_entry(cx, f, chosen).and_then(|()| answer_frame(cx, f, chosen)) {
        Ok(acted) => {
            super::sba::resumed(cx, acted)?;
            if let (act::Acted::Done { .. }, Some(b)) = (acted, buried) {
                buried::after(cx, b)?;
            }
            Ok(())
        }
        Err(e) => Err(step_error(e, f)),
    }
}

pub(super) fn step_error(e: act::ActError, f: FrameRef) -> StepError {
    super::act_error(e, StepError::BadFrame(f.at))
}

/// Answers the `Replace` frame on top with entry `entry` without `step` and
/// `apply` (a caller that drives `act` itself). The pending decision, if
/// any, is answered with `ChoiceMade` first. All or nothing: an entry that
/// is not a candidate writes nothing, and a later error rolls `ChoiceMade`,
/// the pop and the batch back to the open frame (W4-11).
pub fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    env: &mut Env<'_, C>,
    entry: u16,
) -> Result<act::Acted, act::ActError> {
    answer_chosen::<J, L, G, C>(g, d, log, env, Chosen { entry, amount: 0 })
}

/// Answers the `Replace` frame on top with `chosen` (entry plus optional
/// shield split amount, CR 615.7) without `step` and `apply`.
pub fn answer_chosen<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    env: &mut Env<'_, C>,
    chosen: Chosen,
) -> Result<act::Acted, act::ActError> {
    let mut cx = Ctx::<J, L, G, C>::new(g, d, log, env);
    let f = cx.top().ok_or(act::ActError::Frame(StepError::NoGame))?;
    if f.kind != FrameKind::Replace {
        return Err(act::ActError::Frame(StepError::BadFrame(f.at)));
    }
    check_entry(&mut cx, f, chosen)?;
    if cx.env.derive.prog.has_chance_rows() {
        chance_cost(&mut cx, f, chosen)?;
    }
    let buried = buried::before(&mut cx, f).map_err(act::ActError::Frame)?;
    under_mark(&mut cx, |cx| {
        if cx.decision().map_err(act::ActError::Frame)?.is_some() {
            let arg = u32::from(chosen.entry) | u32::from(chosen.amount) << 16;
            cx.answer(f.at, code(class::CHOOSE, arg))
                .map_err(act::ActError::Frame)?;
        }
        let acted = answer_frame(cx, f, chosen)?;
        super::sba::resumed(cx, acted).map_err(act::ActError::Frame)?;
        if let (act::Acted::Done { .. }, Some(b)) = (acted, buried) {
            buried::after(cx, b).map_err(act::ActError::Frame)?;
        }
        Ok(acted)
    })
}

/// Runs `body` under one guard (03 "Undo marks"): a savepoint under the
/// newest open mark, or a mark when none is open, so nested uses (the
/// answer around [`answer_frame`]) take one mark level at most, never one
/// each. Committed when `body` succeeds,
/// undone when it fails, so the store is as it was.
fn under_mark<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource, T>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    body: impl FnOnce(&mut Ctx<'_, '_, J, L, G, C>) -> Result<T, act::ActError>,
) -> Result<T, act::ActError> {
    let m = guard::<J, L, G>(cx.g, cx.log).map_err(|e| act::ActError::Batch(e.into()))?;
    let held = if patches_live(cx) {
        hold_replace_patches(cx)
    } else {
        Ok(None)
    };
    let run = match held {
        Ok(held) => body(cx).and_then(|t| match held {
            None => Ok(t),
            Some(bits) => refer_patches(cx, bits, 1).map(|()| t),
        }),
        Err(e) => Err(e),
    };
    match run {
        Ok(t) => {
            commit_guard::<J, L, G>(cx.g, cx.log, m)
                .map_err(|e| act::ActError::Batch(EmitError::Mark(e)))?;
            Ok(t)
        }
        Err(e) => {
            undo_guard::<J, L, G>(cx.g, cx.d, cx.log, m).map_err(act::ActError::Batch)?;
            Err(e)
        }
    }
}

/// Whether any copy patch is in use, so that the waiting frame may hold one.
#[inline(always)]
fn patches_live<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> bool {
    let r = cx.g.regions();
    gx_state::event::emit::patch::any_live(r.patches_free, r.patches.len())
}

/// One more hold (`cause` 0) or one less (1) on each patch in `bits`.
#[cold]
#[inline(never)]
fn refer_patches<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    bits: [u64; 4],
    cause: u8,
) -> Result<(), act::ActError> {
    let mut ids = [0u8; gx_state::event::emit::MAX_PATCHES];
    let n = gx_state::event::emit::ids_from_bits(bits, &mut ids);
    for &id in ids.iter().take(n) {
        let ev = gx_state::event::Event::new(gx_state::event::EventKind::PatchRef, 0)
            .with_c(u32::from(id))
            .with_cause(cause);
        cx.emit(&ev).map_err(act::ActError::Frame)?;
    }
    Ok(())
}

/// Puts one more hold on the external store patches of the active `Replace` frame (on top, or right below a
/// `Choose` frame) and returns them, so popping it before re-pushing or committing cannot drop a patch to 0 refs
/// (CR 707.2, 800.4a). `None` when it holds none.
#[cold]
#[inline(never)]
fn hold_replace_patches<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<Option<[u64; 4]>, act::ActError> {
    let f = match cx.top() {
        Some(t) if t.kind == FrameKind::Replace => Some(t),
        Some(t) if t.kind == FrameKind::Choose => {
            cx.frame(t.below).filter(|b| b.kind == FrameKind::Replace)
        }
        _ => None,
    };
    let Some(f) = f else {
        return Ok(None);
    };
    let r = cx.g.regions();
    let bits = gx_state::event::emit::replace_frame_patches(
        r.slots.len(),
        r.frames,
        usize::from(f.at),
        usize::from(f.size),
    );
    if !gx_state::event::emit::has_replace_patches(&bits) {
        return Ok(None);
    }
    refer_patches(cx, bits, 0)?;
    Ok(Some(bits))
}

/// With a `chosen` that the caller has checked ([`check_entry`], which
/// writes nothing), replaces the rest of the batch from the frame's rows
/// (phase 1, which writes nothing), then pops the frame and finishes the
/// batch or pushes the next choice's frame under one undo mark (07 "Flow").
/// Nothing is written when the index pull fails (it is what makes 07's entry
/// numbering hold; it does not check it, see [`check_numbering`]), or when
/// phase 1 fails; a refused phase 3 rolls the pop back (W4-11).
fn answer_frame<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    chosen: Chosen,
) -> Result<act::Acted, act::ActError> {
    if cx.env.derive.prog.has_chance_rows() {
        return answer_chance(cx, f, chosen);
    }
    check_numbering(cx)?;
    let mut rows = repl::take_rows(&mut cx.env.derive.work)?;
    let out = answer_with(cx, f, chosen, &mut rows);
    cx.env.derive.work.put_repl(rows.into_buf());
    out
}

/// [`answer_frame`] for a program with coin or die rows (CR 705.3, 706.2).
#[cold]
fn answer_chance<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    chosen: Chosen,
) -> Result<act::Acted, act::ActError> {
    let (cost, ch) = chance_cost(cx, f, chosen)?;
    check_numbering(cx)?;
    let mut rows = repl::take_rows(&mut cx.env.derive.work)?;
    let mut out = answer_chance_with(cx, f, chosen, (cost, ch), &mut rows);
    if matches!(out, Ok(act::Acted::Done { .. }))
        && let Err(e) = repl::chance::settle(cx, &rows)
    {
        out = Err(act::ActError::Frame(e));
    }
    cx.env.derive.work.put_repl(rows.into_buf());
    out
}

fn answer_with<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    chosen: Chosen,
    rows: &mut Rows<'_>,
) -> Result<act::Acted, act::ActError> {
    let (batch, cursor) = load(cx, f, rows).map_err(act::ActError::Frame)?;
    let next = repl::phase1(
        &mut *cx.g,
        &mut *cx.d,
        &mut cx.env.derive,
        rows,
        cursor,
        Some(chosen),
    )?;
    carry_on(cx, rows, batch, next)
}

fn answer_chance_with<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    chosen: Chosen,
    (cost, ch): (u16, bool),
    rows: &mut Rows<'_>,
) -> Result<act::Acted, act::ActError> {
    let (batch, cursor) = load(cx, f, rows).map_err(act::ActError::Frame)?;
    crate::act::entering::late::older(&mut *cx.g, cx.env.derive.prog, rows, cursor)?;
    let next = {
        let env = &mut *cx.env;
        let via = ch.then(|| crate::act::shuffle::Via::new(&mut *env.chance));
        repl::phase1_via(
            &mut *cx.g,
            &mut *cx.d,
            &mut env.derive,
            rows,
            cursor,
            Some(chosen),
            via.as_ref()
                .map(|v| v as &dyn crate::act::shuffle::ShuffleSource),
        )?
    };
    if cost > 0 {
        let decider = cx.read(f.at as usize + Off::at(G::SLOTS).decider(), 1) as u8;
        return under_mark(cx, |cx| {
            repl::chance::spend_generic(cx, decider, cost).map_err(act::ActError::Frame)?;
            carry_on(cx, rows, batch, next)
        });
    }
    carry_on(cx, rows, batch, next)
}

/// Pops the open frame, then finishes the batch or pushes the next choice's
/// frame under one undo mark (phase 3 of [`answer_frame`]).
fn carry_on<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    rows: &mut Rows<'_>,
    batch: u16,
    next: Phase1,
) -> Result<act::Acted, act::ActError> {
    under_mark(cx, |cx| {
        cx.pop().map_err(act::ActError::Frame)?;
        if let Some(cut) = repl::drawn::cut(rows, next) {
            let env = &mut *cx.env;
            let via = crate::act::shuffle::Via::new(&mut *env.chance);
            return act::draw_on::<J, L, G>(
                cx.g,
                cx.d,
                cx.log,
                &mut env.derive,
                rows,
                (batch, cut),
                (&*env.staging, Some(&via)),
            );
        }
        match next {
            Phase1::Choose {
                cursor,
                cand,
                own_cand,
                decider,
            } => {
                if decider == repl::drawn::ROUTINE {
                    let at = (batch, cursor);
                    return suspend_run::<J, L, G>(cx.g, cx.d, cx.log, rows, at, cx.env.staging);
                }
                let open = Open {
                    batch,
                    cursor,
                    cand,
                    own_cand,
                    decider,
                };
                let frame = suspend::<J, L, G>(cx.g, cx.d, cx.log, rows, &open, cx.env.staging)
                    .map_err(act::ActError::Frame)?;
                Ok(act::Acted::waits(rows, frame, batch))
            }
            Phase1::Ahead { cursor } => {
                let at = (batch, cursor + 1);
                let frame = suspend_ahead::<J, L, G>(cx.g, cx.d, cx.log, rows, at, cx.env.staging)
                    .map_err(act::ActError::Frame)?;
                Ok(act::Acted::waits(rows, frame, batch))
            }
            Phase1::Done => {
                // An Aura's host choice (CR 303.4f) waits here with or without
                // a program entry.
                let choice = act::entering::chosen::pending;
                if act::tucks(cx.g, rows) || rows.rows().iter().any(choice) {
                    let frame =
                        suspend_entry::<J, L, G>(cx.g, cx.d, cx.log, rows, batch, cx.env.staging)
                            .map_err(act::ActError::Frame)?;
                    return Ok(act::Acted::waits(rows, frame, batch));
                }
                let env = &mut *cx.env;
                let done = act::commit_done::<J, L, G>(
                    cx.g,
                    cx.d,
                    cx.log,
                    &mut env.derive,
                    rows,
                    batch,
                    (
                        &*env.staging,
                        Some(&crate::act::shuffle::Via::new(&mut *env.chance)),
                    ),
                )?;
                if cfg!(debug_assertions) {
                    crate::act::entering::copying::wrong_records::<J, L, G>(
                        cx.g,
                        cx.d,
                        cx.log,
                        &mut env.derive,
                        rows,
                    )?;
                }
                Ok(done)
            }
        }
    })
}

/// The frame's sets and its legal list's codes are entry numbers: 07's
/// pinned numbering must hold before any is read back (D17, W4-14). The
/// pull is what makes it hold: every refresh form writes the slot entries
/// in slot order, then the shield rows in row order (gx-view
/// `repl_index::build`; byte-equal to a rebuild from zero, tests
/// `w9_repl_build`, `incremental_oracle`), so no rescan follows it in
/// release (#379); debug builds guard it with [`repl::numbering_ok`].
fn check_numbering<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), act::ActError> {
    repl_index::refresh_only(
        &*cx.g,
        &mut *cx.d,
        &cx.env.derive.prog,
        &mut cx.env.derive.work,
    )
    .map_err(|e| act::ActError::Replace(ReplError::Derive(e)))?;
    debug_assert!(
        repl::numbering_ok(&*cx.g, &*cx.d, &cx.env.derive.prog),
        "repl_index entry numbering violated (D17)"
    );
    Ok(())
}
