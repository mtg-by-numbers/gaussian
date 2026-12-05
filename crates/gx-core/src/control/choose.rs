//! `gx-core::control::choose`: Choose: every player choice inside a frame.
//!
//! Design: [04-control-stack.md](../../../../docs/hld/04-control-stack.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//!
//! A `Choose` frame is pushed above the frame that needs the choice (its
//! `dest`) and poses one decision per pick: choose `min` to `max` of a set,
//! one object per action, so search branches stay dense integers (04
//! "Decisions"). With [`Spec::apnap`] every live seat chooses in turn, in
//! APNAP order from `seat` (CR 101.4); a seat that has left is passed over
//! (800.4a: its cards left with it).
//!
//! **Collect, then deliver once** (CR 101.4, 514.1; D4). A pick changes no
//! game state: it sets its slot's bit in the frame's pick set (a slot
//! bitset after the 24-byte record, frame bytes only), and a picked slot is
//! no longer a candidate, so no object is picked twice. When the last seat
//! is done the frame hands every pick to the destination frame at once
//! ([`deliver`]), in ascending slot order, and pops: the cleanup discard
//! moves every chosen card in the step's one batch, and the choices of an
//! APNAP round all take effect together after the last seat chose.
//!
//! **A choice outlives its chooser** (CR 800.4g). A single chooser's choice
//! posed by a resolving spell or ability, whose chooser left the game before
//! picking, is made by a player the resolving object's controller picks
//! ([`kind::PLAYER`], `choose/player.rs`): the frame keeps [`PASS_ON`] in its
//! choice byte and gains a `PLAYER` frame above it, whose pick becomes its
//! own `seat`, so it poses the same choice to the new chooser. A `PAY`,
//! `YES_NO` or `FLOW` choice is "whether to pay a cost" (800.4f) and stays
//! declined, as does an APNAP round (each seat makes its own choice) and any
//! choice of a rule's own (800.4h, `control::replace`).
//!
//! The legal list, in canonical (ascending code) order: one
//! `CHOOSE | OBJECT_BASE + slot` per candidate by slot for object kinds
//! (`HAND`, `PERMANENT`, `OBJECT`; `LIBRARY` keeps bare `slot`), then `DONE`
//! once `min` picks are made. A yes-or-no choice is `CHOOSE | 0` (no) and
//! `CHOOSE | 1` (yes); its answers are two seat masks in the pick set's first
//! two bytes (answered, yes). With fewer candidates than `min`, the seat picks
//! every one it can (CR 101.3, as much as possible).
//!
//! The frame keeps the APNAP round's first seat in `start`. 04's frame
//! table still gives the frame as 24 bytes, without the pick set (handoff,
//! doc conflicts). `filter` is unused until gx-prog filters have an
//! evaluator; `out` (a `choices` pool index) waits for a pool event.

use core::mem::offset_of;

use gx_state::event::{EmitStore, Event};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::{FrameChoose, FrameHeader};
use gx_state::zone::{self, status};

use super::{
    Ask, Ctx, Decision, DecisionKind, Flow, FrameKind, FrameRef, GameStore, StepError, priority,
    step,
};
use crate::legal::operand::OBJECT_BASE;
use crate::legal::{Sink, arg_of, class, class_of, code};
use gx_view::chars;
use gx_view::derive::{Buffer, View, ViewId};

// The families' kinds, one file each (`kind::FLOW`, `LIBRARY`, `MODAL`,
// `DAMAGE`, `PLAYER`), and the kind table itself (`kind`).
mod chosen;
mod damage;
mod flow;
pub mod kind;
pub(crate) mod library;
pub(crate) mod mixed;
mod modal;
pub mod name;
pub(crate) mod object;
pub mod option;
mod pay;
pub mod player;
mod round;
pub(crate) mod set;

pub use round::apnap_done;

/// The kind table: runs `$e` with `$m` naming the module of family kind
/// `$k`, or gives `$other` for a kind no family owns (`HAND`, `PERMANENT`,
/// `YES_NO`, which this file handles). A new kind adds its constant to
/// [`kind`] and `LAST`, one row here and its own file under `choose/`.
macro_rules! family {
    ($k:expr, $m:ident => $e:expr, $other:expr) => {
        match $k {
            kind::FLOW => {
                use self::flow as $m;
                $e
            }
            kind::LIBRARY => {
                use self::library as $m;
                $e
            }
            kind::MODAL => {
                use self::modal as $m;
                $e
            }
            kind::DAMAGE => {
                use self::damage as $m;
                $e
            }
            kind::PAY => {
                use self::pay as $m;
                $e
            }
            kind::OBJECT => {
                use self::object as $m;
                $e
            }
            kind::NAME => {
                use self::name as $m;
                $e
            }
            kind::SET => {
                use self::set as $m;
                $e
            }
            kind::OPTION => {
                use self::option as $m;
                $e
            }
            kind::PLAYER => {
                use self::player as $m;
                $e
            }
            kind::TYPE => {
                use self::chosen as $m;
                $e
            }
            kind::COLOUR => {
                use self::chosen as $m;
                $e
            }
            kind::WORD => {
                use self::chosen as $m;
                $e
            }
            _ => $other,
        }
    };
}

const H: usize = FrameHeader::SIZE;
const CKIND: usize = offset_of!(FrameChoose, ckind);
const SEAT: usize = offset_of!(FrameChoose, seat);
const MIN: usize = offset_of!(FrameChoose, min);
const MAX: usize = offset_of!(FrameChoose, max);
const DEST: usize = offset_of!(FrameChoose, dest);
const REG: usize = offset_of!(FrameChoose, reg);
const PICKED: usize = offset_of!(FrameChoose, picked);
const START: usize = offset_of!(FrameChoose, start);
/// The option count of an `OPTION` choice (`filter` is otherwise unused).
const FILTER: usize = offset_of!(FrameChoose, filter);
/// The pick set: one bit per slot, after the record.
const SET: usize = FrameChoose::SIZE;

/// The seat operand of `CHOOSE_OBJ` that names every live seat, the active
/// seat first (CR 101.4).
pub const ALL_SEATS: u32 = 255;

/// `ckind` bit: every live seat chooses, in APNAP order.
pub const APNAP: u8 = 0x80;

/// `ckind` bit on an `OBJECT` choice: the candidates are permanents of any
/// controller and seats, `CHOOSE_OBJS` (`choose/mixed.rs`, CR 701.34a).
pub const MIXED: u8 = 0x20;

/// `ckind` bit: this single chooser's choice has passed to a `PLAYER` frame
/// above it (CR 800.4g, `choose/player.rs`). The bit is cleared when that
/// frame hands its pick over; a frame that keeps it with no seat left to
/// choose declines as before (CR 800.4a).
pub const PASS_ON: u8 = 0x40;

/// `ckind` bit on a `PAY` ask: "unless you pay" (CR 118.12), read by [`is_unless`].
pub const UNLESS: u8 = 0x10;
pub use pay::is_unless;

/// What to choose and who chooses.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Spec {
    /// A [`kind`] constant.
    pub kind: u8,
    /// The chooser, or the first seat of an APNAP round.
    pub seat: u8,
    /// Fewest picks per seat.
    pub min: u8,
    /// Most picks per seat.
    pub max: u8,
    /// Every live seat chooses in APNAP order from `seat`.
    pub apnap: bool,
    /// Byte offset of the frame that receives each pick.
    pub dest: u16,
    /// Destination register in that frame.
    pub reg: u8,
}

/// One delivered answer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pick {
    /// A chosen object.
    Obj(ObjRef),
    /// Yes (`true`) or no.
    YesNo(bool),
}

/// Bytes of a `Choose` frame at slot count `s`: the 24-byte record and the
/// pick set (S bits, padded to 8 bytes; D7).
pub const fn size(s: usize) -> usize {
    FrameChoose::SIZE + set_bytes(s)
}

/// Bytes of one slot bitset in a `Choose` frame at slot count `s`.
const fn set_bytes(s: usize) -> usize {
    s.div_ceil(8).next_multiple_of(8)
}

/// Whether `seat` is in `mask` (no shift past the width, REVIEW-224 F8).
pub fn has(mask: u8, seat: u8) -> bool {
    u32::from(mask)
        .checked_shr(u32::from(seat))
        .is_some_and(|v| v & 1 != 0)
}

/// Pushes a `Choose` frame for `spec`. A chooser past the game's seats is a
/// bad setup (REVIEW-224 F8: its zone numbers would alias shared zones).
pub fn push<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spec: &Spec,
) -> Result<u16, StepError> {
    // With [`UNLESS`] every `ckind` bit has a meaning, so no flag is invalid.
    if spec.seat as usize >= cx.seats() {
        return Err(StepError::BadSetup);
    }
    let mut body = [0u8; FrameChoose::SIZE - H];
    let ck = spec.kind | if spec.apnap { APNAP } else { 0 };
    let fields = [
        (CKIND, ck),
        (SEAT, spec.seat),
        (MIN, spec.min),
        (MAX, spec.max),
        (REG, spec.reg),
        (START, spec.seat),
    ];
    for (at, v) in fields {
        if let Some(b) = body.get_mut(at - H) {
            *b = v;
        }
    }
    if let Some(b) = body.get_mut(DEST - H..DEST - H + 2) {
        b.copy_from_slice(&spec.dest.to_le_bytes());
    }
    let s = cx.g.regions().slots.len();
    // A `LIBRARY` choice keeps a second bitset after the pick set: its
    // candidates, marked by the family when it poses the choice. A flag above
    // the low nibble ([`kind::HAND_ZONE`]) keeps the kind's own size.
    let sz = size(s)
        + if framed(spec.kind & 0x0f) {
            set_bytes(s)
        } else {
            0
        }
        + if spec.kind & MIXED != 0 {
            mixed::TAIL
        } else {
            0
        };
    cx.push_sized(FrameKind::Choose, sz, 0, 0, &body)
}

fn byte<G: EmitStore>(g: &mut G, at: usize) -> u8 {
    g.regions().frames.get(at).copied().unwrap_or(0)
}

/// Whether slot `i` is in the pick set of the frame at `at`.
fn picked_slot<G: EmitStore>(g: &mut G, at: usize, i: usize) -> bool {
    byte(g, at + SET + i / 8) & (1 << (i % 8)) != 0
}

/// Whether slot `i` is a candidate of `k` for `seat`: in its hand, or a
/// permanent it controls that is phased in (CR 702.26b). The controller is
/// layer 2's, from `chars` (`v`, pulled by the caller; D12, CR 613.1b,
/// REVIEW-main F7). A `LIBRARY` choice has its own test ([`open`]): its
/// candidate set is in the frame.
fn candidate<G: EmitStore>(g: &mut G, v: &View<'_>, k: u8, seat: u8, i: usize) -> bool {
    if k > kind::YES_NO {
        return family!(k, m => m::candidate(g, v, seat, i), false);
    }
    let r = g.regions();
    let Some(s) = r.slots.get(i) else {
        return false;
    };
    match k {
        kind::HAND => s.zone == zone::hand(seat as usize),
        kind::PERMANENT => {
            s.zone == zone::battlefield(r.n)
                && s.status & status::PHASED_OUT == 0
                && chars::get(v, i).is_some_and(|e| e.controller() == seat)
        }
        _ => false,
    }
}

/// A candidate not yet picked.
fn open<G: EmitStore>(g: &mut G, v: &View<'_>, at: usize, k: u8, seat: u8, i: usize) -> bool {
    candidate(g, v, k, seat, i) && !picked_slot(g, at, i)
}

/// Whether kind `k` keeps a second bitset, its candidates, marked when the
/// choice is posed (`LIBRARY`, `OBJECT`, `SET`).
const fn framed(k: u8) -> bool {
    k == kind::LIBRARY || k == kind::OBJECT || k == kind::SET
}

/// What a `Choose` frame of kind `k` keeps after its record: whether its picks
/// are objects (not answers), and whether it has a candidate set. A seat blob's
/// redaction (`gx_state::event::emit::choose_pick`) is pinned to this.
pub fn pick_shape(k: u8) -> (bool, bool) {
    (!answers(k), framed(k))
}

/// A marked candidate of kind `k` (`framed`) not yet picked: the frame's own
/// candidate set. The per-slot loops choose between this and [`open`] once,
/// before the loop, so the hand and permanent choices pay nothing for it.
fn open_marked<G: EmitStore>(
    g: &mut G,
    v: &View<'_>,
    at: usize,
    k: u8,
    seat: u8,
    i: usize,
) -> bool {
    let member = if k == kind::LIBRARY {
        library::member(g, at, seat, i)
    } else if k == kind::SET {
        set::member(g, at, i)
    } else {
        object::member(g, v, at, seat, i)
    };
    member && !picked_slot(g, at, i)
}

/// [`open`] or [`open_marked`] by the kind, for a single slot.
fn open_one<G: EmitStore>(g: &mut G, v: &View<'_>, at: usize, k: u8, seat: u8, i: usize) -> bool {
    if framed(k) {
        open_marked(g, v, at, k, seat, i)
    } else {
        open(g, v, at, k, seat, i)
    }
}

/// Pulls `chars` for the candidate checks (a refused pull is a derive error).
fn pull_chars<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    cx.pull(ViewId::Chars).map(|_| ())
}

fn slots<G: EmitStore>(g: &mut G) -> usize {
    g.regions().slots.len()
}

/// Whether kind `k`'s picks are answers (yes or no, a seat, an index) rather
/// than objects: `YES_NO`, or a family kind whose file says so.
fn answers(k: u8) -> bool {
    k == kind::YES_NO || family!(k, m => m::ANSWERS, false)
}

/// Whether the seat has anything left to choose.
fn any_left<G: EmitStore>(g: &mut G, v: &View<'_>, at: usize, k: u8, seat: u8) -> bool {
    if answers(k) {
        return true;
    }
    if framed(k) {
        return (0..slots(g)).any(|i| open_marked(g, v, at, k, seat, i)) || mixed::seat_left(g, at);
    }
    (0..slots(g)).any(|i| open(g, v, at, k, seat, i))
}

/// The frame's choice byte: a [`kind`] constant, [`APNAP`] in the top bit.
pub(crate) fn ckind<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> u8 {
    byte(cx.g, f.at as usize + CKIND)
}

/// Whether `Choose` frame `f` is an entry choice (`TYPE`, `COLOUR` or `WORD`).
pub(in crate::control) fn is_entry_choice<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> bool {
    matches!(ckind(cx, f) & 0x0f, kind::TYPE | kind::COLOUR | kind::WORD)
}

/// Whether a program has anything to offer in the entry choice of `link`:
/// a creature-type subtype (CR 205.3m) or any colour (CR 105.1).
pub fn any_candidate(prog: &dyn gx_view::derive::Program, link: u16) -> bool {
    chosen::any_candidate(prog, link)
}

/// The `Choose` frame's handler: the next pick's decision, or the seat is
/// done (its picks made, or no candidate left) and the next APNAP seat
/// chooses, or every pick is delivered and the frame pops.
pub fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    let ck = byte(cx.g, at + CKIND);
    // CR 614.1c, 614.12, 614.12b: an entering permanent's "as this enters,
    // choose ..." answers itself, then hands the answer to the `Replace` frame
    // below it (`choose/chosen.rs`).
    if matches!(ck & 0x0f, kind::TYPE | kind::COLOUR | kind::WORD) {
        return chosen::run(cx, f);
    }
    // CR 800.4g: the controller of the object a departed chooser's choice was
    // asked of picks the player who makes it (`choose/player.rs`).
    if ck & 0x0f == kind::PLAYER {
        return player::run(cx, f);
    }
    let seat = byte(cx.g, at + SEAT);
    let picked = byte(cx.g, at + PICKED);
    let max = byte(cx.g, at + MAX);
    let live = round::round_mask(cx, at);
    pull_chars(cx)?;
    let left = if ck & 0x0f == kind::NAME {
        name::total(cx.env.derive.prog) > 0
    } else {
        let v = cx.d.view();
        any_left(cx.g, &v, at, ck & 0x0f, seat)
    };
    // CR 101.3: a seat of an each-player discard whose hand holds no more
    // cards than it owes discards them all, with no choice to pose.
    let picked = if ck & APNAP != 0 && ck & 0x0f == kind::HAND && has(live, seat) && left {
        round::take_all(cx, at, seat, picked, max)?
    } else {
        picked
    };
    if has(live, seat) && picked < max && left {
        return Ok(Flow::Decide(Ask {
            seat,
            answerer: seat,
            kind: DecisionKind::Choose,
        }));
    }
    if ck & (APNAP | PASS_ON) == 0
        && picked < max
        && !has(live, seat)
        && let Some(ctl) = player::pass_on_to(cx, at, seat)?
        && player::seats(live, ctl) != 0
    {
        cx.set(at + CKIND, 1, u64::from(ck | PASS_ON))?;
        player::pose(cx, f.at, ctl)?;
        return Ok(Flow::Continue);
    }
    if ck & APNAP != 0 {
        let start = byte(cx.g, at + START);
        let n = cx.seats();
        let next = priority::next_live(seat, live, n);
        if !apnap_done(start, seat, next, n) {
            cx.set(at + SEAT, 1, next as u64)?;
            cx.set(at + PICKED, 1, 0)?;
            return Ok(Flow::Continue);
        }
    }
    let n = deliver_all(cx, f)?;
    cx.pop()?;
    // The object picks are one batch through `act`, after the pop, so a
    // batch that waits in a `Replace` frame sits above the destination
    // (CR 514.1, 101.4; D4, W4-2).
    step::propose(cx, f.at, n)?;
    Ok(Flow::Continue)
}

/// Delivers every collected pick at once: object picks, in ascending slot
/// order, become the destination's rows in `env.staged` (returns how many,
/// for one `act` batch); yes or no answers go to the destination in APNAP
/// order from the first seat. A pick that no longer names a live seat's
/// object (its card ceased, left the hand or battlefield, or its seat
/// conceded after picking, CR 800.4a, 101.4) is skipped, never an error.
fn deliver_all<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<usize, StepError> {
    let at = f.at as usize;
    let k = byte(cx.g, at + CKIND) & 0x0f;
    let dest = cx.read(at + DEST, 2) as u16;
    let reg = byte(cx.g, at + REG);
    let n = cx.seats();
    if k == kind::DAMAGE {
        return damage::deliver_amount(cx, f).map(|()| 0);
    }
    if k == kind::LIBRARY {
        return library::deliver_picks(cx, f).map(|()| 0);
    }
    if k == kind::OBJECT {
        return object::deliver_picks(cx, f).map(|()| 0);
    }
    if k == kind::SET {
        return set::deliver_picks(cx, f).map(|()| 0);
    }
    if k == kind::NAME {
        return name::deliver_picks(cx, f).map(|()| 0);
    }
    if k == kind::OPTION {
        return option::deliver_picks(cx, f).map(|()| 0);
    }
    if k == kind::PLAYER {
        return player::deliver_picks(cx, f).map(|()| 0);
    }
    if answers(k) {
        let (asked, yes) = (byte(cx.g, at + SET), byte(cx.g, at + SET + 1));
        let start = byte(cx.g, at + START);
        let live = round::round_mask(cx, at);
        for s in priority::apnap(start, asked, n) {
            if !has(live, s) {
                continue;
            }
            let pick = Pick::YesNo(has(yes, s));
            family!(k, m => m::deliver(cx, dest, s, reg, pick), deliver(cx, dest, s, reg, pick))?;
        }
        return Ok(0);
    }
    let kind = cx.frame(dest).ok_or(StepError::BadFrame(dest))?.kind;
    let mut rows = 0;
    let live = round::round_mask(cx, at);
    pull_chars(cx)?;
    for i in 0..slots(cx.g) {
        if !picked_slot(cx.g, at, i) {
            continue;
        }
        let (o, seat) = {
            let v = cx.d.view();
            let r = cx.g.regions();
            let Some(s) = r.slots.get(i) else { continue };
            // A permanent's pick is its layer-2 controller's (D12, F7). A
            // pick whose card left its zone since (a seat that conceded:
            // CR 800.4a) has no seat and is dropped.
            let seat = match k {
                kind::HAND => round::hand_seat(s.zone, n),
                _ if s.zone == zone::battlefield(n) => chars::get(&v, i).map(|e| e.controller()),
                _ => None,
            };
            let o = ObjRef {
                slot: i as u16,
                incarnation: s.incarnation,
            };
            (o, seat)
        };
        let Some(seat) = seat.filter(|&s| has(live, s)) else {
            continue;
        };
        let row = family!(k, m => m::pick_row(kind, seat, o), pick_row(kind, seat, o))?;
        step::stage(cx, rows, row)?;
        rows += 1;
    }
    Ok(rows)
}

/// The row an object pick becomes at its destination: the `Step` frame's
/// cleanup discard, a `Resolve` frame's discard instruction (CR 701.9b: the
/// cards a player chose from their hand) or the `Game` frame's mulligan
/// bottoming; every other destination is `Unbuilt`.
fn pick_row(dest: FrameKind, seat: u8, o: ObjRef) -> Result<Event, StepError> {
    match dest {
        FrameKind::Step | FrameKind::Resolve => Ok(step::discard_row(seat, o)),
        FrameKind::Game => Ok(super::game::bottom_row(seat, o)),
        other => Err(StepError::Unbuilt(other)),
    }
}

/// Hands a yes or no answer to the destination frame. No destination takes
/// one yet: every destination is `Unbuilt`.
pub fn deliver<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    dest: u16,
    _seat: u8,
    _reg: u8,
    _pick: Pick,
) -> Result<(), StepError> {
    let d = cx.frame(dest).ok_or(StepError::BadFrame(dest))?;
    Err(StepError::Unbuilt(d.kind))
}

/// Base added to a slot operand for kind `k`: [`OBJECT_BASE`] for object
/// choices (`HAND`, `PERMANENT`, `OBJECT`), `0` for `LIBRARY` and `SET` (not
/// object operands, `Operand::Library`: a card picked by slot, CR 701.23a,
/// 608.2g).
const fn slot_base(k: u8) -> u32 {
    if k == kind::LIBRARY || k == kind::SET {
        0
    } else {
        OBJECT_BASE
    }
}

/// Answers a choice: `DONE` ends the seat's picks; `CHOOSE | base + slot` adds
/// `slot` to the pick set (or `CHOOSE | 0|1` records yes or no) and counts the
/// pick. Nothing outside the frame changes until [`run`] delivers.
pub fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    d: Decision,
    action: u32,
) -> Result<(), StepError> {
    let at = f.at as usize;
    let max = byte(cx.g, at + MAX);
    let k = byte(cx.g, at + CKIND) & 0x0f;
    if k == kind::DAMAGE {
        return damage::answer(cx, f, action);
    }
    if k == kind::NAME {
        return name::answer(cx, f, action);
    }
    if k == kind::OPTION {
        return option::answer(cx, f, action);
    }
    if k == kind::PLAYER {
        return player::answer(cx, f, action);
    }
    if matches!(k, kind::TYPE | kind::COLOUR | kind::WORD) {
        return chosen::answer(cx, f, action);
    }
    pull_chars(cx)?;
    match class_of(action) {
        // `DONE` is legal only once `min` picks are made or nothing is left
        // to pick, as `enumerate` lists it (CR 514.1, 103.5; REVIEW-main F12).
        class::DONE => {
            let picked = byte(cx.g, at + PICKED);
            let left = {
                let v = cx.d.view();
                any_left(cx.g, &v, at, k, d.seat)
            };
            // A yes/no choice lists only `CHOOSE` 0 and 1 (REVIEW-main-1b83484 F23).
            if answers(k) || (picked < byte(cx.g, at + MIN) && left) {
                return Err(StepError::OutOfRange);
            }
            return cx.set(at + PICKED, 1, max as u64);
        }
        class::CHOOSE => {}
        _ => return Err(StepError::OutOfRange),
    }
    if answers(k) {
        let x = arg_of(action) as usize;
        if x > 1 {
            return Err(StepError::OutOfRange);
        }
        let bit = 1u16.checked_shl(u32::from(d.seat)).unwrap_or(0);
        let w = cx.read(at + SET, 2) as u16;
        let yes = if x != 0 { bit << 8 } else { 0 };
        cx.set(at + SET, 2, (w | bit | yes) as u64)?;
    } else {
        if mixed::is(cx.g, at) && arg_of(action) < OBJECT_BASE {
            return mixed::answer(cx, at, arg_of(action));
        }
        let x = arg_of(action)
            .checked_sub(slot_base(k))
            .ok_or(StepError::OutOfRange)? as usize;
        let ok = {
            let v = cx.d.view();
            open_one(cx.g, &v, at, k, d.seat, x)
        };
        if !ok {
            return Err(StepError::OutOfRange);
        }
        let b = byte(cx.g, at + SET + x / 8);
        cx.set(at + SET + x / 8, 1, (b | 1 << (x % 8)) as u64)?;
    }
    let picked = byte(cx.g, at + PICKED);
    cx.set(at + PICKED, 1, picked.saturating_add(1) as u64)
}

/// The choice's legal list in canonical order (see the module docs). A
/// view-pool capacity stall is returned, so `step` and `apply` count it (D5).
pub fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    dk: DecisionKind,
    sink: &mut Sink,
) -> Result<(), StepError> {
    if dk != DecisionKind::Choose {
        return Ok(());
    }
    pull_chars(cx)?;
    if ckind(cx, f) & 0x0f == kind::DAMAGE {
        damage::list(cx, f, sink);
        return Ok(());
    }
    if ckind(cx, f) & 0x0f == kind::NAME {
        name::list(cx, sink);
        return Ok(());
    }
    if ckind(cx, f) & 0x0f == kind::OPTION {
        option::list(cx, f, sink);
        return Ok(());
    }
    if ckind(cx, f) & 0x0f == kind::PLAYER {
        player::list(cx, f, sink);
        return Ok(());
    }
    if matches!(ckind(cx, f) & 0x0f, kind::TYPE | kind::COLOUR | kind::WORD) {
        chosen::list(cx, f, sink);
        return Ok(());
    }
    let v = cx.d.view();
    let g = &mut *cx.g;
    let at = f.at as usize;
    let k = byte(g, at + CKIND) & 0x0f;
    let seat = byte(g, at + SEAT);
    if answers(k) {
        if sink.push(code(class::CHOOSE, 0)) {
            sink.push(code(class::CHOOSE, 1));
        }
        return Ok(());
    }
    let base = slot_base(k);
    if !mixed::list(g, at, sink) {
        return Ok(());
    }
    if framed(k) {
        for i in 0..slots(g) {
            if open_marked(g, &v, at, k, seat, i)
                && !sink.push(code(class::CHOOSE, base + i as u32))
            {
                return Ok(());
            }
        }
    } else {
        for i in 0..slots(g) {
            if open(g, &v, at, k, seat, i) && !sink.push(code(class::CHOOSE, base + i as u32)) {
                return Ok(());
            }
        }
    }
    if byte(g, at + PICKED) >= byte(g, at + MIN) {
        sink.push(code(class::DONE, 0));
    }
    Ok(())
}
