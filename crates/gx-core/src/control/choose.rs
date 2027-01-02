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
//! ([`kind::PLAYER`], `choose/player.rs`): the frame gains a
//! `PLAYER` frame above it, whose pick becomes its
//! own `seat`, so it poses the same choice to the new chooser. Once that
//! controller has left too, the next live seat in turn order chooses. A `PAY`,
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

use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::{FrameChoose, FrameHeader};

use super::{
    Ask, Ctx, Decision, DecisionKind, Flow, FrameKind, FrameRef, GameStore, StepError, priority,
    replace, step,
};
use crate::legal::operand::OBJECT_BASE;
use crate::legal::{Sink, arg_of, class, class_of, code};
use gx_view::derive::{Buffer, ViewId};

// The families' kinds, one file each (`kind::FLOW`, `LIBRARY`, `MODAL`,
// `DAMAGE`, `PLAYER`), and the kind table itself (`kind`).
pub(crate) mod chosen;
mod counter_kind;
mod damage;
pub mod departed;
pub(super) mod discard;
mod flow;
mod judged;
pub mod kind;
pub(crate) mod library;
pub(crate) mod miracle;
pub(crate) mod mixed;
mod modal;
pub mod name;
pub(crate) mod object;
pub mod option;
pub(crate) mod pay;
pub mod player;
pub mod role;
mod round;
pub(crate) mod rule;
pub(crate) mod set;
pub mod several;

pub use role::{NumberFor, PickRole, number_for, role};

/// Whether the pending object `Choose` frame at `at` offers slot `i` by its own filter; see
/// [`object::posed_offers`].
pub fn posed_offers<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    i: usize,
) -> Result<Option<bool>, StepError> {
    object::posed_offers(cx, at, i)
}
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

mod cands;
mod delivery;
pub use cands::pick_shape;
pub(crate) use cands::picked_slot;
use cands::{answers, any_left, framed, marked, open, open_marked, open_one};
pub use chosen::{Placed, asks_copy, asks_host, entry_link, placed};
pub use delivery::deliver;
use delivery::deliver_all;
pub(in crate::control) use delivery::{Picks, forget_leavers, leavers_pick_stays, picks_of};

const H: usize = FrameHeader::SIZE;
const CKIND: usize = offset_of!(FrameChoose, ckind);
const SEAT: usize = offset_of!(FrameChoose, seat);
const MIN: usize = offset_of!(FrameChoose, min);
const MAX: usize = offset_of!(FrameChoose, max);
const DEST: usize = offset_of!(FrameChoose, dest);
const REG: usize = offset_of!(FrameChoose, reg);
const PICKED: usize = offset_of!(FrameChoose, picked);
const START: usize = offset_of!(FrameChoose, start);
/// The kind past the `ckind` nibble ([`kind::PILE`]), 0 for kinds 0 to 15.
const KINDX: usize = offset_of!(FrameChoose, kindx);
/// The option count of an `OPTION` choice (`filter` is otherwise unused).
const FILTER: usize = offset_of!(FrameChoose, filter);
/// The pick set: one bit per slot, after the record.
pub(crate) const SET: usize = FrameChoose::SIZE;

/// The seat operand of `CHOOSE_OBJ` that names every live seat, the active
/// seat first (CR 101.4).
pub const ALL_SEATS: u32 = 255;

/// `ckind` bit: every live seat chooses, in APNAP order.
pub const APNAP: u8 = 0x80;

/// `ckind` bit on an `OBJECT` choice: the candidates are permanents of any
/// controller and seats, `CHOOSE_OBJS` (`choose/mixed.rs`, CR 701.34a).
pub const MIXED: u8 = gx_state::event::emit::choose_pick::MIXED;

/// `ckind` bit on a `PAY` ask: "unless you pay" (CR 118.12), read by [`is_unless`].
pub const UNLESS: u8 = 0x10;
pub use mixed::fixed_pay;
pub use option::is_pay_x;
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
    gx_state::event::emit::choose_pick::set_bytes(s)
}

/// Whether `seat` is in `mask` (no shift past the width).
pub fn has(mask: u8, seat: u8) -> bool {
    u32::from(mask)
        .checked_shr(u32::from(seat))
        .is_some_and(|v| v & 1 != 0)
}

/// Remaining `(min, max)` picks for the `Choose` frame at `at`, clamped to
/// `open` candidates (CR 609.3); `None` for non-pick frames.
pub fn bounds(frames: &[u8], used: u16, at: u16, open: usize) -> Option<(u8, u8)> {
    let f = super::frame_at(frames, used, at)?;
    if f.kind != FrameKind::Choose || usize::from(f.size) < FrameChoose::SIZE {
        return None;
    }
    let off = usize::from(f.at);
    let k = *frames.get(off + CKIND)? & 0x0f;
    let multi_opt = k == kind::OPTION && option::is_multi(frames, off);
    if (answers(k) && !multi_opt) || k == kind::MODAL {
        return None;
    }
    let min = *frames.get(off + MIN)?;
    let max = *frames.get(off + MAX)?;
    let picked = *frames.get(off + PICKED)?;
    let cap = open.min(usize::from(u8::MAX)) as u8;
    let rem_max = max.saturating_sub(picked).min(cap);
    Some((min.saturating_sub(picked).min(rem_max), rem_max))
}

/// Sets `FrameChoose.{min,max}` to `min`/`max` (the bounds the choice asks for).
pub(crate) fn set_bounds<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    min: u8,
    max: u8,
) -> Result<(), StepError> {
    let at = usize::from(at);
    if byte(cx.g, at + MIN) != min {
        cx.set(at + MIN, 1, u64::from(min))?;
    }
    if byte(cx.g, at + MAX) != max {
        cx.set(at + MAX, 1, u64::from(max))?;
    }
    Ok(())
}

/// Clamps `FrameChoose.{min,max}` to marked candidates for non-APNAP framed choices (CR 609.3).
pub(crate) fn clamp_bounds<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
) -> Result<(), StepError> {
    let at = usize::from(at);
    let ck = byte(cx.g, at + CKIND);
    let k = ck & 0x0f;
    if ck & APNAP != 0 || !framed(k) {
        return Ok(());
    }
    pull_chars(cx)?;
    let seat = byte(cx.g, at + SEAT);
    let (v, g) = (cx.d.view(), &mut *cx.g);
    // CR 107.1b: a signed-total rule (power) can admit an object over the limit once a
    // negative-power pick lowers the sum; cap by all marked objects, not only those that fit now.
    // Engine point (CR 107.1b): wrong, cap picks to what fits at the start.
    let raw_set = k == kind::SET
        && rule::signed_total(g, at)
        && !gx_state::mutant::on("total-power-clamps-at-start");
    let (mut objs, mut from) = (0usize, 0);
    while let Some(i) = cands::next_marked(g, at, from) {
        from = i + 1;
        let counts = if raw_set {
            set::member(g, at, i) && !picked_slot(g, at, i)
        } else {
            marked(g, &v, at, k, seat, i)
        };
        objs += usize::from(counts);
    }
    let cands = (objs + mixed::cand_seats(g, at)).min(usize::from(u8::MAX)) as u8;
    let (min, max) = (byte(cx.g, at + MIN), byte(cx.g, at + MAX));
    let new_max = max.min(cands);
    let new_min = min.min(new_max);
    if new_min != min {
        cx.set(at + MIN, 1, u64::from(new_min))?;
    }
    if new_max != max {
        cx.set(at + MAX, 1, u64::from(new_max))?;
    }
    Ok(())
}

/// Pushes a `Choose` frame for `spec`. A chooser past the game's seats is a
/// bad setup (its zone numbers would alias shared zones).
pub fn push<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spec: &Spec,
) -> Result<u16, StepError> {
    // With [`UNLESS`] every `ckind` bit has a meaning, so no flag is invalid.
    if spec.seat as usize >= cx.seats() {
        return Err(StepError::BadSetup);
    }
    let mut body = [0u8; FrameChoose::SIZE - H];
    // A kind past the nibble is routed as its host and named in `kindx`.
    let host = kind::host(spec.kind);
    let ck = host | if spec.apnap { APNAP } else { 0 };
    let kx = if spec.kind == kind::PILE {
        kind::PILE
    } else {
        0
    };
    let fields = [
        (CKIND, ck),
        (KINDX, kx),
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
        + if framed(host & 0x0f) { set_bytes(s) } else { 0 }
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

/// Pulls `chars` for the candidate checks (a refused pull is a derive error).
fn pull_chars<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    cx.pull(ViewId::Chars).map(|_| ())
}

fn slots<G: EmitStore>(g: &mut G) -> usize {
    g.regions().slots.len()
}

/// The frame's choice byte: a [`kind`] constant, [`APNAP`] in the top bit.
pub(crate) fn ckind<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> u8 {
    byte(cx.g, f.at as usize + CKIND)
}

/// The frame's kind in full: [`kind::PILE`] from the `kindx` byte, else the
/// `ckind` nibble.
pub fn kind_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> u8 {
    match byte(cx.g, f.at as usize + KINDX) {
        0 => ckind(cx, f) & 0x0f,
        x => x,
    }
}

/// Whether the answer to `Choose` frame `f` goes into the frame right below it. Above a `Replace`
/// frame that has a mark waiting, that is a choice of a permanent as it enters, whatever it asks for
/// (CR 614.12a, 702.82a, 702.38a).
pub(in crate::control) fn is_entry_choice<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> bool {
    // Engine points (CR 800.4a): wrong, the pick list of a creature that left stays, and so does
    // the choice of a player.
    let stays = match ckind(cx, f) & 0x0f {
        kind::OBJECT => gx_state::mutant::on("pick-list-outlives-its-creature"),
        kind::PLAYER => player_choice_stays(),
        _ => false,
    };
    cx.read(f.at as usize + DEST, 2) as u16 == f.below && !stays
}

/// Engine point (CR 800.4a): wrong, the choice of a player outlives its permanent, and waits for a
/// player who left.
fn player_choice_stays() -> bool {
    gx_state::mutant::on("player-choice-outlives-its-permanent")
}

pub(crate) use chosen::frame_kind;

/// Whether a program has anything to offer in the entry choice of kind `k` of a face that says
/// `except`: a creature type, say (CR 205.3m), or any colour (CR 105.1).
pub fn any_candidate(prog: &dyn gx_view::derive::Program, k: u8, except: Option<u8>) -> bool {
    chosen::any_candidate(prog, k, except)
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
    if let Some(done) = apart(cx, f, ck) {
        return done;
    }
    delivery::owe_again(cx, at, ck)?;
    let seat = byte(cx.g, at + SEAT);
    let picked = byte(cx.g, at + PICKED);
    let max = byte(cx.g, at + MAX);
    let live = round::round_mask(cx, at);
    if ck & (MIXED | 0x0f) == MIXED | kind::OBJECT && picked < max && mixed::is_source(cx.g, at) {
        mixed::again(cx, f)?;
    }
    pull_chars(cx)?;
    let convoke_dest = super::cast::convoke::Ops(cx).is_choose(at);
    let judged = judged::of(cx, at);
    let left = if let Some(some) = answers_left(cx, f, ck & 0x0f) {
        some
    } else if let Some(cast_f) = convoke_dest {
        super::cast::convoke::Ops(cx).list_open((cast_f, at, seat), None)
    } else if let Some(j) = &judged {
        judged::left(cx, at, j)?
    } else {
        discard::left(cx, at, ck & 0x0f, seat)
    };
    // CR 101.3: a seat of an each-player discard whose hand holds no more
    // cards than it owes discards them all, with no choice to pose; so does
    // any seat with no more cards that can be discarded.
    let picked = if ck & 0x0f == kind::HAND && has(live, seat) && left {
        round::take_all(cx, at, (seat, ck), (picked, max))?
    } else {
        picked
    };
    // Wrong engine (CR 800.4a): the question waits for a player who left.
    let asked = has(live, seat) || gx_state::mutant::on("order-waits-for-a-departed-player");
    if asked && picked < max && left {
        return Ok(Flow::Decide(Ask {
            seat,
            answerer: seat,
            kind: DecisionKind::Choose,
        }));
    }
    if picked < max && !has(live, seat) && player::pass_on(cx, f.at, (ck, seat, live), left)? {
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
    if let Some(cast_f) = convoke_dest {
        super::cast::convoke::Ops(cx).deliver(f, cast_f)?;
        return Ok(Flow::Continue);
    }
    let dest = cx.read(at + DEST, 2) as u16;
    // CR 614.12a, 702.82a, 702.38a: a pick list an entering permanent asks
    // goes into the batch the `Replace` frame below holds.
    if ck & 0x0f == kind::OBJECT
        && let Some(g) = cx.frame(dest).filter(|g| g.kind == FrameKind::Replace)
    {
        replace::entry_picked(cx, Some(f), g)?;
        return Ok(Flow::Continue);
    }
    let n = deliver_all(cx, f)?;
    delivery::close(cx, f)?;
    // The object picks are one batch through `act`, after the pop, so a
    // batch that waits in a `Replace` frame sits above the destination
    // (CR 514.1, 101.4; D4, W4-2).
    let done = step::propose(cx, f.at, n)?;
    if ck & kind::GRAVE_ZONE != 0 && n > 0 {
        super::cast::cost_link::delve(cx, dest, n, done)?;
    }
    Ok(Flow::Continue)
}

/// Whether the question `f` of kind `k` still has an answer; `None` for a kind whose picks are
/// objects, which [`discard::left`] reads. What it asks about may leave the game with a player
/// while it is open (CR 104.3a, 800.4a): with no answer left it is over, and delivers none. Each
/// kind with a list of its own is named here, beside [`enumerate`], which lists the answers.
#[inline]
fn answers_left<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    k: u8,
) -> Option<bool> {
    match k {
        kind::NAME => {
            let rule = name::rule(cx, usize::from(f.at));
            Some(name::any(cx.env.derive.prog, rule))
        }
        kind::OPTION => Some(option::any_left(cx.g, usize::from(f.at))),
        kind::DAMAGE => Some(damage::any_left(cx, f)),
        // Yes and no, always both.
        kind::YES_NO | kind::FLOW | kind::MODAL | kind::PAY => Some(true),
        _ => None,
    }
}

/// [`run`] of a choice that runs apart from the picks below; `None` for any other.
#[inline]
fn apart<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ck: u8,
) -> Option<Result<Flow, StepError>> {
    // CR 614.1c, 614.12, 614.12b: an entering permanent's "as this enters,
    // choose ..." answers itself, then hands the answer to the `Replace` frame
    // below it (`choose/chosen.rs`).
    let entry_name = |cx: &mut Ctx<'_, '_, J, L, G, C>| {
        let dest = cx.read(usize::from(f.at) + DEST, 2) as u16;
        cx.frame(dest).is_some_and(|g| g.kind == FrameKind::Replace)
    };
    if matches!(ck & 0x0f, kind::TYPE | kind::COLOUR | kind::WORD)
        || ck & 0x0f == kind::NAME && entry_name(cx)
    {
        return Some(chosen::run(cx, f));
    }
    // CR 800.4g: the controller of the object a departed chooser's choice was
    // asked of picks the player who makes it (`choose/player.rs`).
    if ck & 0x0f == kind::PLAYER {
        return Some(player::run(cx, f));
    }
    if let Some(cast_f) = super::cast::splice::Ops(cx).is_choose(usize::from(f.at)) {
        return Some(super::cast::splice::Ops(cx).run(f, cast_f));
    }
    // CR 601.2h: the objects of one cost part.
    let paid = several::of(cx, f)?;
    Some(several::run(cx, f, paid))
}

/// The objects picked in the `Choose` frame `f`, as refs written to `out`
/// (ascending slot order, at most `out.len()`); returns how many.
pub(crate) fn picked_objs<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    out: &mut [u32],
) -> usize {
    let mut n = 0;
    for i in 0..slots(cx.g) {
        let Some(o) = out.get_mut(n) else { break };
        if picked_slot(cx.g, f.at as usize, i)
            && let Some(s) = cx.g.regions().slots.get(i)
        {
            *o = ObjRef {
                slot: i as u16,
                incarnation: s.incarnation,
            }
            .to_u32();
            n += 1;
        }
    }
    n
}

/// The most picks the `Choose` frame `f` takes.
pub(crate) fn most<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> u8 {
    byte(cx.g, f.at as usize + MAX)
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
    if let Some(cast_f) = super::cast::splice::Ops(cx).is_choose(at) {
        pull_chars(cx)?;
        return super::cast::splice::Ops(cx).answer(cast_f, at, d.seat, action);
    }
    if let Some(paid) = several::of(cx, f) {
        return several::answer(cx, at, paid, action);
    }
    match judged::of(cx, at) {
        Some(j) => judged::answer(cx, at, &j, action),
        None => answer(cx, f, d, action),
    }
}

fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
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
        // to pick, as `enumerate` lists it (CR 514.1, 103.5).
        class::DONE => {
            let picked = byte(cx.g, at + PICKED);
            let left = discard::left(cx, at, k, d.seat);
            // A yes/no choice lists only `CHOOSE` 0 and 1.
            if answers(k) || (picked < byte(cx.g, at + MIN) && left) {
                return Err(StepError::OutOfRange);
            }
            return cx.set(at + PICKED, 1, max as u64);
        }
        class::MANA if k == kind::PAY => return pay::activate_mana(cx, f, d.seat, action),
        class::CHOOSE => {}
        _ => return Err(StepError::OutOfRange),
    }
    if answers(k) {
        let x = arg_of(action) as usize;
        if pay::no_answer(cx, (f, k), x) {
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
        let ok = discard::is_open(cx, at, (k, d.seat), x);
        let assignable = super::cast::convoke::Ops(cx)
            .is_choose(at)
            .is_none_or(|c| super::cast::convoke::Ops(cx).can_add(c, at, x));
        if !ok || !assignable {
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
        name::list(cx, f, sink);
        return Ok(());
    }
    if ckind(cx, f) & 0x0f == kind::OPTION {
        return option::list(cx, f, sink);
    }
    if ckind(cx, f) & 0x0f == kind::PLAYER {
        player::list(cx, f, sink);
        return Ok(());
    }
    if matches!(ckind(cx, f) & 0x0f, kind::TYPE | kind::COLOUR | kind::WORD) {
        chosen::list(cx, f, sink);
        return Ok(());
    }
    if ckind(cx, f) & 0x0f == kind::PAY {
        return pay::list(cx, f, sink);
    }
    let at = f.at as usize;
    if let Some(cast_f) = super::cast::convoke::Ops(cx).is_choose(at) {
        let seat = byte(cx.g, at + SEAT);
        if super::cast::convoke::Ops(cx).list_open((cast_f, at, seat), Some(sink))
            && byte(cx.g, at + PICKED) >= byte(cx.g, at + MIN)
        {
            sink.push(code(class::DONE, 0));
        }
        return Ok(());
    }
    if let Some(cast_f) = super::cast::splice::Ops(cx).is_choose(at) {
        return super::cast::splice::Ops(cx).enumerate(cast_f, at, sink);
    }
    if let Some(j) = judged::of(cx, at) {
        return judged::list(cx, at, &j, sink);
    }
    if several::list(cx, f, sink) || discard::list(cx, at, sink) {
        return Ok(());
    }
    let v = cx.d.view();
    let g = &mut *cx.g;
    let k = byte(g, at + CKIND) & 0x0f;
    let seat = byte(g, at + SEAT);
    if answers(k) {
        let _ = sink.push(code(class::CHOOSE, 0)) && sink.push(code(class::CHOOSE, 1));
        return Ok(());
    }
    let base = slot_base(k);
    if !mixed::list(g, at, sink) {
        return Ok(());
    }
    // Engine point (CR 608.2d): a picked object is listed again.
    let again = gx_state::mutant::on("pick-offered-again");
    if framed(k) {
        let mut from = 0;
        while let Some(i) = cands::next_marked(g, at, from) {
            from = i + 1;
            let listed = open_marked(g, &v, at, k, seat, i)
                || (again && picked_slot(g, at, i) && cands::marked(g, &v, at, k, seat, i));
            if listed && !sink.push(code(class::CHOOSE, base + i as u32)) {
                return Ok(());
            }
        }
    } else {
        for i in 0..slots(g) {
            let listed = open(g, &v, at, k, seat, i) || (again && picked_slot(g, at, i));
            if listed && !sink.push(code(class::CHOOSE, base + i as u32)) {
                return Ok(());
            }
        }
    }
    // Engine point (CR 101.3, 609.3): `DONE` is listed before the minimum is picked.
    if byte(g, at + PICKED) >= byte(g, at + MIN) || gx_state::mutant::on("pick-done-before-min") {
        sink.push(code(class::DONE, 0));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::{Env, StoreRng};
    use gx_prog::op::choose_hand::rule as pick_rule;
    use gx_state::journal::NoJournal;
    use gx_state::scratch::n2::Scratch;
    use gx_state::store::d06_layers::ChEntry;
    use gx_state::store::n2;
    use gx_state::zone;
    use gx_view::derive::NoProgram;

    /// A `TOTAL_POWER` rule caps `max` by all marked candidates (CR 107.1b) so a negative-power
    /// pick can still make room for an object over the limit; `TOTAL_MANA_VALUE` (never negative)
    /// still caps by what fits at the start.
    #[test]
    fn clamp_bounds_keeps_room_for_signed_total_power_only() {
        let mut g = n2::Store::EMPTY;
        let mut d = n2::Derived::ZERO;
        let mut x = Scratch::ZERO;
        let bf = zone::battlefield(2);
        let set_entry = |d: &mut n2::Derived, slot: usize, pow: i16, mv: u8| {
            let base = slot * ChEntry::SIZE;
            let po = base + offset_of!(ChEntry, power);
            d.chars[po..po + 2].copy_from_slice(&pow.to_le_bytes());
            d.chars[base + offset_of!(ChEntry, mana_value)] = mv;
            // Mark slot as a creature (type bit 0 in signature) so `prop_of` reads its power.
            d.chars[base] = 1;
        };
        // Slot 0: power -3, mv 2. Slot 1: power 5, mv 5.
        for s in [0usize, 1] {
            g.slots[s].zone = bf;
            g.slots[s].incarnation = 1;
        }
        set_entry(&mut d, 0, -3, 2);
        set_entry(&mut d, 1, 5, 5);

        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &NoProgram, &mut x);
        let mut log = ();
        let mut cx =
            Ctx::<NoJournal, (), n2::Store, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);

        let push_set = |cx: &mut Ctx<'_, '_, NoJournal, (), n2::Store, StoreRng>, w: u16| {
            let at = push(
                cx,
                &Spec {
                    kind: kind::SET,
                    seat: 0,
                    min: 0,
                    max: 255,
                    apnap: false,
                    dest: 0,
                    reg: 0,
                },
            )
            .unwrap();
            set::begin_one(cx, at, 0).unwrap();
            set::begin_one(cx, at, 1).unwrap();
            rule::set(cx, at, w).unwrap();
            clamp_bounds(cx, at).unwrap();
            byte(cx.g, usize::from(at) + MAX)
        };

        let pow_max = push_set(&mut cx, pick_rule::pack(pick_rule::TOTAL_POWER, 4));
        assert_eq!(pow_max, 2, "total power keeps both marked objects");

        let mv_max = push_set(&mut cx, pick_rule::pack(pick_rule::TOTAL_MANA_VALUE, 4));
        assert_eq!(mv_max, 1, "total mana value caps to what fits at start");
    }

    /// The candidates and the picks are found by their sets' bits, in slot order, also those past the
    /// first bytes and words of a set and the very last slot.
    #[test]
    fn candidates_and_picks_past_the_first_word_are_met() {
        let mut g = n2::Store::EMPTY;
        let mut d = n2::Derived::ZERO;
        let mut x = Scratch::ZERO;
        let last = g.slots.len() - 1;
        let marked = [1usize, 70, 200, last];
        for s in marked {
            g.slots[s].zone = zone::battlefield(2);
            g.slots[s].incarnation = 1;
        }
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &NoProgram, &mut x);
        let mut log = ();
        let mut cx =
            Ctx::<NoJournal, (), n2::Store, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
        let spec = Spec {
            kind: kind::SET,
            seat: 0,
            min: 0,
            max: 255,
            apnap: false,
            dest: 0,
            reg: 0,
        };
        let at = push(&mut cx, &spec).unwrap();
        for s in marked {
            set::begin_one(&mut cx, at, s as u16).unwrap();
        }
        rule::set(&mut cx, at, pick_rule::pack(pick_rule::TOTAL_POWER, 4)).unwrap();
        let at = usize::from(at);
        let walk = |g: &mut n2::Store, next: fn(&mut n2::Store, usize, usize) -> Option<usize>| {
            let (mut met, mut from) = ([usize::MAX; 4], 0);
            for m in &mut met {
                let Some(i) = next(g, at, from) else { break };
                (*m, from) = (i, i + 1);
            }
            (met, next(g, at, from))
        };
        assert_eq!(walk(cx.g, cands::next_marked), (marked, None));
        assert_eq!(walk(cx.g, cands::next_picked).0, [usize::MAX; 4]);
        clamp_bounds(&mut cx, at as u16).unwrap();
        assert_eq!(byte(cx.g, at + MAX), 4, "all four candidates count");
        // The candidates in slots 200 and `last` are picked: two are left open.
        for s in [200, last] {
            let b = byte(cx.g, at + SET + s / 8) | 1 << (s % 8);
            cx.set(at + SET + s / 8, 1, u64::from(b)).unwrap();
        }
        assert_eq!(
            walk(cx.g, cands::next_picked).0,
            [200, last, usize::MAX, usize::MAX]
        );
        clamp_bounds(&mut cx, at as u16).unwrap();
        assert_eq!(byte(cx.g, at + MAX), 2, "a picked candidate is not open");
        // Something is left while one candidate is open, were it the one in the last slot: its pick is taken
        // back, and the two in the first words are picked.
        let b = byte(cx.g, at + SET + last / 8) & !(1 << (last % 8));
        cx.set(at + SET + last / 8, 1, u64::from(b)).unwrap();
        let pick = |cx: &mut Ctx<'_, '_, NoJournal, (), n2::Store, StoreRng>, s: usize| {
            let b = byte(cx.g, at + SET + s / 8) | 1 << (s % 8);
            cx.set(at + SET + s / 8, 1, u64::from(b)).unwrap();
            any_left(&mut *cx.g, &cx.d.view(), at, kind::SET, 0)
        };
        assert!(pick(&mut cx, 1));
        assert!(pick(&mut cx, 70), "the last slot's candidate is open");
        assert!(!pick(&mut cx, last), "every candidate is picked");
    }
}
