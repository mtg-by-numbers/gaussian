//! `gx-core::control::choose::mixed`: the seat half of a mixed `OBJECT`
//! choice ([`super::MIXED`]), the choice `CHOOSE_OBJS` poses (CR 701.34a:
//! "any number of permanents and/or players").
//!
//! The frame is the `OBJECT` kind's with the [`MIXED`](super::MIXED) bit in
//! its choice byte. Its permanent candidates are marked as for `CHOOSE_OBJ`
//! ([`super::object::begin`]) but kept only when they hold a counter, and
//! [`super::object::member`] offers them to the chooser whoever controls them.
//! Its seat candidates are the live seats holding a seat counter (poison, rad,
//! energy; CR 122.1), kept in [`TAIL`] bytes after the frame's two slot
//! bitsets: one byte of candidate seats and one of picked seats, so no
//! allocation is made. A seat is posed as `CHOOSE | seat` (below
//! `OBJECT_BASE`, so ahead of every object in the canonical order); a
//! permanent as `CHOOSE | OBJECT_BASE + slot`, as for every object choice.
//!
//! [`deliver_seats`] hands the picked seats, as a mask of `1 << seat`, to a
//! register of the destination `Resolve` frame; the permanents go to set
//! register 0 ([`SET_REG`]) as an `OBJECT` choice's picks do.
//!
//! Cost: one counter test per slot and seat when the choice is posed.

use gx_prog::filter as pf;
use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone;

use super::{CKIND, MIXED, PICKED, SET, byte, has, set_bytes};
use crate::control::{Ctx, GameStore, StepError};
use crate::legal::{Sink, class, code};

/// Bytes a mixed frame keeps after its two slot bitsets: candidate seats,
/// picked seats, and padding to 8.
pub(super) const TAIL: usize = 8;

/// The set register a mixed choice delivers its permanents to.
pub const SET_REG: u8 = 0;

/// A bit of an `ExecError::Choose` kind only, never a frame's (it shares
/// [`super::kind::GRAVE_ZONE`]'s value and is cleared before the push): the
/// mixed choice is plain, its candidates the permanents that pass the filter
/// whatever they hold and no seat (`exec::choice::objs`, CR 608.2d).
pub const PLAIN: u8 = 0x10;

/// A bit of an `ExecError::Choose` kind only, like [`PLAIN`] (cleared before
/// the push): the mixed choice is a source of damage (CR 120.7, 609.7a), one
/// pick among the permanents, the spells on the stack and the objects of the
/// command zone.
pub const SOURCE: u8 = 0x40;

/// A bit of an `ExecError::Choose` kind only, like [`PLAIN`] (cleared before
/// the push): the mixed choice picks from a seat's hand (`owner` carried in
/// `reg`, CR 608.2d, 701.9a).
pub const HAND: u8 = 0x80;

/// Both [`HAND`] and [`PLAIN`] bits, a kind only like them: the mixed choice
/// picks from a seat's hand or graveyard (CR 608.2d, 400.3).
pub const HAND_GRAVE: u8 = HAND | PLAIN;

/// Both [`SOURCE`] and [`PLAIN`] bits, a kind only like them: a fixed-object
/// "unless" sacrifice payment (`pay_object`, CR 118.12).
pub const PAY_UNLESS: u8 = SOURCE | PLAIN;

/// Both [`HAND`] and [`SOURCE`] bits, a kind only like them: a fixed-object
/// optional sacrifice payment with no consequence on declining (`pay_object`, CR 608.2d).
pub const PAY_MAY: u8 = HAND | SOURCE;

/// All three mode bits (`HAND | SOURCE | PLAIN`), a kind only like them: a
/// damage-recipient choice over one seat (`owner` carried in `reg`) and their
/// matching battlefield permanents (CR 608.2d).
pub const RECIPIENT: u8 = HAND | SOURCE | PLAIN;

/// Third tail byte: the mixed frame is a source-of-damage choice
/// ([`begin_source`], CR 120.7, 609.7a).
pub(super) const SOURCE_FLAG: u8 = gx_state::event::emit::choose_pick::SOURCE_FLAG;

/// Third tail byte: the mixed frame poses seats only (`CHOOSE_SEAT`,
/// [`begin_seats`], CR 608.2d, 102.3, 800.4a).
pub(super) const SEATS_ONLY: u8 = 2;

/// Third tail byte: the mixed frame picks from the hand of the seat in tail
/// byte 3 ([`begin_hand`], CR 608.2d, 701.9a).
pub(super) const HAND_FLAG: u8 = 3;

/// Third tail byte: the mixed frame picks from the hand or the graveyard of the
/// seat in tail byte 3 ([`begin_hand`], CR 608.2d, 400.3).
pub(super) const HAND_GRAVE_FLAG: u8 = 4;

/// Third tail byte: fixed-object "unless" sacrifice payment (CR 118.12).
pub(crate) const PAY_UNLESS_FLAG: u8 = 5;

/// Third tail byte: fixed-object optional sacrifice payment with no consequence
/// on declining (CR 608.2d).
pub(crate) const PAY_MAY_FLAG: u8 = 6;

/// Third tail byte: damage-recipient choice over one seat and their matching
/// battlefield permanents (CR 608.2d).
pub(super) const RECIPIENT_FLAG: u8 = 7;

/// The most seats a mask byte holds.
const SEATS: usize = 8;

/// Byte offset of the seat bytes of the frame at `at`.
fn tail<G: EmitStore>(g: &mut G, at: usize) -> usize {
    at + SET + 2 * set_bytes(g.regions().slots.len())
}

/// Whether the frame at `at` is a mixed choice.
pub(super) fn is<G: EmitStore>(g: &mut G, at: usize) -> bool {
    byte(g, at + CKIND) & MIXED != 0
}

/// Whether the mixed frame at `at` is a fixed-object sacrifice payment: its
/// third tail byte is [`PAY_UNLESS_FLAG`] or [`PAY_MAY_FLAG`].
pub(super) fn is_pay<G: EmitStore>(g: &mut G, at: usize) -> bool {
    let t = tail(g, at);
    is(g, at) && matches!(byte(g, t + 2), PAY_UNLESS_FLAG | PAY_MAY_FLAG)
}

/// Whether the mixed frame at `at` is a source-of-damage choice: its third
/// tail byte is [`SOURCE_FLAG`], set by [`begin_source`].
pub(super) fn is_source<G: EmitStore>(g: &mut G, at: usize) -> bool {
    let t = tail(g, at);
    is(g, at) && byte(g, t + 2) == SOURCE_FLAG
}

/// Whether the mixed frame at `at` poses seats only (`CHOOSE_SEAT`): its
/// third tail byte is [`SEATS_ONLY`], set by [`begin_seats`].
pub(super) fn is_seats_only<G: EmitStore>(g: &mut G, at: usize) -> bool {
    let t = tail(g, at);
    is(g, at) && byte(g, t + 2) == SEATS_ONLY
}

/// The seat whose hand a hand-choice mixed frame at `at` picks from, and
/// whether its graveyard is picked from too.
pub(super) fn hand_owner<G: EmitStore>(g: &mut G, at: usize) -> Option<(u8, bool)> {
    let t = tail(g, at);
    let flag = byte(g, t + 2);
    (is(g, at) && matches!(flag, HAND_FLAG | HAND_GRAVE_FLAG))
        .then(|| (byte(g, t + 3), flag == HAND_GRAVE_FLAG))
}

/// Whether slot `sl` is where a source of damage may be (CR 120.7): a phased-in
/// permanent, a spell on the stack (never an ability) or an object of the
/// command zone.
pub(super) fn source_zone(sl: &Slot, n: usize) -> bool {
    if gx_state::mutant::on("source-pick-battlefield-only") {
        return sl.zone == zone::battlefield(n) && sl.status & zone::status::PHASED_OUT == 0;
    }
    // Engine point (CR 120.7): no object of the command zone is a source.
    if gx_state::mutant::on("source-pick-no-command-zone") && sl.zone == zone::command(n) {
        return false;
    }
    match sl.zone {
        z if z == zone::battlefield(n) => sl.status & zone::status::PHASED_OUT == 0,
        z if z == zone::stack(n) => sl.stack_source == 0,
        z => z == zone::command(n) && sl.status & zone::status::FACE_DOWN == 0,
    }
}

/// What a source-of-damage choice reads besides the slots (CR 609.7a): the
/// targets pool, the shield and delayed-trigger rows and their free masks.
#[derive(Clone, Copy)]
pub(super) struct Refs<'a> {
    /// Every slot.
    pub slots: &'a [Slot],
    /// The targets pool a stack object's `targets_at` run indexes.
    pub targets: &'a [gx_state::store::ObjRef],
    /// The shield pool and its free mask (set bit = free row).
    pub shields: &'a [gx_state::store::d07_replacement::Shield],
    pub shields_free: &'a [u32],
    /// The delayed triggers and their free mask (set bit = free row).
    pub delayed: &'a [gx_state::store::d08_triggers::Delayed],
    pub delayed_free: &'a [u32],
    /// The links pool, which holds the objects of a delayed trigger that names several, and its free
    /// mask (set bit = free row).
    pub links: &'a [gx_state::store::d05_cast_resolve::LinkedAbilityRecord],
    pub links_free: &'a [u32],
    /// The choices pool, which holds the group word of a triggered ability on the stack.
    pub choices: &'a [u32],
    /// The last-known-information rows, which the group of an event names once an object of it has left,
    /// and their free mask (set bit = free row).
    pub lki: &'a [gx_state::store::d01_store_identity_zones::Lki],
    pub lki_free: &'a [u32],
    /// The program, which holds the text of a triggered ability on the stack.
    pub prog: &'a dyn gx_view::derive::Program,
    /// Seats in the game.
    pub n: usize,
    /// The seats that have left it.
    pub left: u8,
}

impl<'a> Refs<'a> {
    /// What a choice reads of the store `r` under program `prog`.
    pub(super) fn new<B: ?Sized>(
        r: &'a gx_state::event::Regions<'_, B>,
        prog: &'a dyn gx_view::derive::Program,
    ) -> Self {
        Refs {
            slots: r.slots,
            targets: r.targets,
            shields: r.shields,
            shields_free: r.shields_free,
            delayed: r.delayed,
            delayed_free: r.delayed_free,
            links: r.links,
            links_free: r.links_free,
            choices: r.choices,
            lki: r.lki,
            lki_free: r.lki_free,
            prog,
            n: r.n,
            left: zone::left_seats(&r.header.seat_fields),
        }
    }
}

/// Whether slot `s` holds an object there is: one in a zone, and no phased-out
/// permanent, which is treated as though it does not exist (CR 702.26b).
fn there(s: &Slot) -> bool {
    // Engine point (CR 702.26b): wrong, a phased-out permanent something refers to is offered.
    let phased = s.status & zone::status::PHASED_OUT != 0
        && !gx_state::mutant::on("source-pick-offers-a-phased-out-object");
    s.zone != zone::NONE && !phased
}

/// The slot a raw object word names when it is an object still in a zone:
/// not a seat, not an unchosen target entry, not a slot that holds nothing
/// ([`there`]) or another object by now ([`another`]).
fn held(slots: &[Slot], raw: u32) -> Option<usize> {
    if raw < crate::exec::SEAT_LIMIT || raw == gx_state::event::stack_word::UNCHOSEN {
        return None;
    }
    let o = gx_state::store::ObjRef::from_u32(raw);
    let i = usize::from(o.slot);
    slots
        .get(i)
        .filter(|s| there(s) && !another(s, o.incarnation))
        .map(|_| i)
}

/// Whether slot `s`, once named with `incarnation`, holds an object that has nothing to do
/// with the one it held then. A card keeps its slot in every zone, so a later incarnation of it
/// is the same card (CR 400.7). A token, a copy and an ability free their slot when they
/// cease to exist (CR 111.7, 704.5e), and any of them may take it next.
fn another(s: &Slot, incarnation: u16) -> bool {
    // Engine point (CR 609.7a): wrong, whatever took the slot is offered as the object.
    s.incarnation != incarnation
        && !gx_state::mutant::on("source-pick-reads-a-reused-slot")
        && (s.stack_source != 0 || s.status & (zone::status::TOKEN | zone::status::COPY) != 0)
}

/// Whether row `k` of a pool is in use (its bit in `free` is clear).
pub(super) fn used(free: &[u32], k: usize) -> bool {
    free.get(k / 32).is_some_and(|w| w & (1 << (k % 32)) == 0)
}

/// The object that entry `t` of an event's group names: the object itself, or, once it has
/// left the zone it was in, the one its last-known-information row was taken from (CR 603.10a, 609.7a).
fn member(r: &Refs<'_>, t: gx_state::store::ObjRef) -> Option<u32> {
    if t.incarnation == 0 {
        departed(r, usize::from(t.slot))
    } else {
        Some(t.to_u32())
    }
}

/// The object that last-known-information row `row` was taken from.
fn departed(r: &Refs<'_>, row: usize) -> Option<u32> {
    // Engine point (CR 609.7a): wrong, an object of the event that has left is forgotten.
    if gx_state::mutant::on("source-pick-forgets-a-departed-event-object") {
        return None;
    }
    r.lki
        .get(row)
        .filter(|_| used(r.lki_free, row))
        .map(|l| l.old)
}

/// The object whose departure triggered the ability in slot `a`, when its text goes on with
/// that card ("return it", `FOLLOW`; CR 400.7, 603.10a). Such a text holds no group: it reads the
/// last-known-information row the ability keeps in `cast_x`.
fn followed(r: &Refs<'_>, a: &Slot) -> Option<u32> {
    use gx_prog::op::{FOLLOW_SUBJECT, Instr, Opcode};
    let triggered = a.stack_source != 0
        && a.cast_flags & gx_state::event::push_ability::ACTIVATED == 0
        && gx_state::event::emit::ability_host_row(a).is_none();
    let row = usize::from(a.cast_x.checked_sub(1).filter(|_| triggered)?);
    let t = r.prog.trigger_by_routine(a.stack_ability)?;
    let reads = t.effect.ops.iter().any(|op| {
        op.is(Opcode::Follow)
            && Instr::decode(*op).is_ok_and(|i| i.args.get(1) == Some(&FOLLOW_SUBJECT))
    });
    reads.then(|| departed(r, row)).flatten()
}

/// Whether the triggered ability in slot `a` holds the objects of its event though its text refers to none
/// of them (CR 603.2c, 609.7a): it only counts them ("that many"), or only asks which player they attack
/// ([`asks_defender`]). A text that goes through them one by one for anything else, or names the event's
/// object in a filter, refers to them.
fn refers_to_none(prog: &dyn gx_view::derive::Program, a: &Slot) -> bool {
    use gx_prog::op::{Arg, Instr, Opcode};
    // Engine point (CR 609.7a): wrong, what a trigger only counts is offered.
    if gx_state::mutant::on("source-pick-offers-what-a-trigger-counts") {
        return false;
    }
    let Some(t) = prog.trigger_by_routine(a.stack_ability) else {
        return false;
    };
    let (mut holds, mut names) = (false, false);
    for (at, op) in t.effect.ops.iter().enumerate() {
        let count = op.is(Opcode::Count);
        if !(count || op.is(Opcode::ForEachObj)) {
            continue;
        }
        let f = Instr::decode(*op).ok().and_then(|ins| match ins.args {
            [_, Arg::Imm(k), _] => t.effect.consts.get(usize::from(k)..),
            _ => None,
        });
        let Some(f) = f.and_then(pf::Filter::decode) else {
            continue;
        };
        let reads_none = count || asks_defender(t.effect.ops, at);
        holds |= reads_none && f.is_event_group();
        names |= (!reads_none && f.is_event_group()) || f.reads_event_object();
    }
    holds && !names
}

/// Whether the loop at `at` of `ops` only reads which player its members attack: the defending player is
/// what the text names, not the attacker (CR 508.5, 609.7a).
fn asks_defender(ops: &[gx_prog::op::d02_ir_program_filters::Op], at: usize) -> bool {
    use gx_prog::op::{Arg, Instr, Opcode};
    // Engine point (CR 609.7a): wrong, the attacker of a trigger that names the defending player is offered.
    if gx_state::mutant::on("source-pick-offers-whose-defender-is-named") {
        return false;
    }
    let ins = |i: usize| ops.get(i).and_then(|op| Instr::decode(*op).ok());
    let (Some(head), Some(get), Some(next)) = (ins(at), ins(at + 1), ins(at + 2)) else {
        return false;
    };
    let [member, _, end] = head.args;
    get.op == Opcode::Get
        && get.args.get(1) == Some(&member)
        && get.args.get(2) == Some(&Arg::Imm(u16::from(pf::prop::DEFENDING)))
        && next.op == Opcode::Next
        && end == Arg::Imm(at as u16 + 3)
}

/// An object that something waiting to act names ([`names`]).
#[derive(Clone, Copy)]
pub(super) enum Named {
    /// By its whole word.
    Word(u32),
    /// By its 16-bit tag: the slot and the low four bits of the incarnation (`marks::link::tag`).
    Tag(u16),
}

impl Named {
    /// The slot of the object while it, or the card it was, is in a zone ([`held`]).
    fn slot(self, slots: &[Slot]) -> Option<usize> {
        let tag = match self {
            Named::Word(raw) => return held(slots, raw),
            Named::Tag(tag) => tag,
        };
        let i = usize::from(tag & 0x0FFF);
        let s = slots.get(i).filter(|s| there(s))?;
        // The tag keeps the low bits of the incarnation: enough to tell a token from what took its slot.
        let then = if s.incarnation & 0xF == tag >> 12 {
            s.incarnation
        } else {
            !s.incarnation
        };
        (!another(s, then)).then_some(i)
    }

    /// Whether the object is `raw`. A tag also fits an object that had the slot sixteen incarnations
    /// before or after ([`super::departed::is_named`] tells the two apart).
    pub(super) fn is(self, raw: u32) -> bool {
        match self {
            Named::Word(w) => w == raw,
            Named::Tag(tag) => tag == crate::marks::link::tag(raw),
        }
    }
}

/// The objects an object waiting to act refers to (CR 609.7a: "any object
/// referred to by an object on the stack, by a replacement or prevention effect
/// waiting to apply, or by a delayed triggered ability waiting to trigger ...
/// even if that object is no longer in the zone"): the `stack_source` of an
/// ability on the stack, each target of a spell
/// or ability on the stack, the source a "next time" shield names, and the
/// object or the objects a delayed trigger names, while it waits and once it is on
/// the stack, and an object given up for the cost of a spell or ability on the
/// stack whose text refers to it (`cast::paid_object`). An "until" return is no trigger (CR 610.3), so what it returns is no
/// choice. An object may be listed twice, and one may have ceased to exist
/// ([`super::departed`]); a word that names no object is listed too.
pub(super) fn names<'a>(r: &'a Refs<'a>) -> impl Iterator<Item = Named> + 'a {
    let on = !gx_state::mutant::on("source-pick-ignores-stack-refs");
    let n = r.n;
    // CR 800.4a: a spell or ability that only finishes its text is no object on the stack.
    let stacked = move |a: &Slot| a.zone == zone::stack(n) && !zone::ceased(a, n, r.left);
    let stack = r.slots.iter().filter(move |a| stacked(a));
    let src = stack.clone().map(|a| a.stack_source).filter(|&raw| {
        // Engine point (CR 609.7a): wrong, a card still where its ability was activated, such as in a
        // graveyard, is not offered.
        raw != gx_state::event::emit::SOURCELESS
            && !(gx_state::mutant::on("source-pick-forgets-a-card-that-stayed")
                && gx_state::store::resolve(r.slots, gx_state::store::ObjRef::from_u32(raw))
                    .is_some())
    });
    let targets = stack.flat_map(|a| {
        let (first, k) = gx_state::event::stack_word::run(a.targets_at).unwrap_or((0, 0));
        (first..first + k).filter_map(|j| r.targets.get(j).map(|t| t.to_u32()))
    });
    // The objects a triggered ability on the stack took with it: a delayed trigger's own, or the
    // group of its event, which it holds only when its text reads it (`this::GROUP`). An event object
    // that has left its zone since is found by its last-known-information row ([`member`]); one that the
    // text only counts, or whose defender it names, is none it refers to ([`refers_to_none`]).
    // Engine point (CR 609.7a): wrong, none of them is offered.
    let groups = !gx_state::mutant::on("source-pick-ignores-a-stack-group");
    let on_stack = r.slots.iter().enumerate();
    let group = on_stack.flat_map(move |(si, a)| {
        let (first, k) = (groups && stacked(a))
            .then(|| gx_state::event::emit::ability_group(r.slots, r.choices, si))
            .flatten()
            .and_then(|(at, _)| gx_state::event::stack_word::run(at))
            .filter(|_| !refers_to_none(r.prog, a))
            .unwrap_or((0, 0));
        (first..first + k).filter_map(|j| r.targets.get(j).and_then(|&t| member(r, t)))
    });
    let followed = r
        .slots
        .iter()
        .filter(move |a| groups && stacked(a))
        .filter_map(|a| followed(r, a));
    let shields = r.shields.iter().enumerate().filter_map(|(k, sh)| {
        let once = sh.flags & gx_state::event::emit::shield_flag::ONCE != 0;
        let named = matches!(
            gx_view::repl_index::filter::shield_code(sh.source_filter),
            gx_view::repl_index::filter::SHIELD_SOURCE
                | gx_view::repl_index::filter::SHIELD_SOURCE_ANY
        );
        if !once || !used(r.shields_free, k) {
            return None;
        }
        // CR 609.7a: a body row has its maker as its source and keeps the chosen one beside it.
        let named = named.then_some(sh.source);
        // Engine point: wrong, it is not offered.
        if gx_state::mutant::on("source-pick-forgets-a-made-replacement") {
            return named;
        }
        named.or_else(|| gx_view::repl_index::body_source(r.prog, sh))
    });
    let waits = |k: usize| {
        let d = r.delayed.get(k).filter(|_| used(r.delayed_free, k))?;
        // Engine point (CR 610.3): wrong, a card exiled "until this leaves" is offered.
        let waits = !crate::trigger::link::returns_alone(d)
            || gx_state::mutant::on("source-pick-offers-an-until-return");
        waits.then_some(d)
    };
    let delayed = (0..r.delayed.len()).filter_map(move |k| waits(k).map(|d| d.named));
    // Engine point (CR 609.7a): wrong, of a trigger that names several objects none is offered.
    let sets = !gx_state::mutant::on("source-pick-ignores-a-held-set");
    let several = r.links.iter().enumerate().filter_map(move |(k, l)| {
        (sets && l.link == crate::trigger::link::HELD_ID && used(r.links_free, k)).then_some(())?;
        waits(usize::from(l.value)).map(|_| l.owner)
    });
    let paid = crate::control::cast::paid_object::tags(r.slots, (r.links, r.links_free), n);
    src.chain(targets)
        .chain(group)
        .chain(followed)
        .chain(shields)
        .chain(delayed)
        .chain(several)
        .map(Named::Word)
        .chain(paid.map(Named::Tag))
        .filter(move |_| on)
}

/// The slots of the objects [`names`] lists, besides the [`source_zone`] ones, that are still in a
/// zone: a card, wherever it is, not what took a freed slot. A slot may be listed twice.
pub(super) fn referred<'a>(r: &'a Refs<'a>) -> impl Iterator<Item = usize> + 'a {
    names(r).filter_map(|o| o.slot(r.slots))
}

/// Whether the mixed frame at `at` is a fixed-object sacrifice payment
/// (`pay_object`, CR 118.12, 608.2d): `Some(true)` for an "unless" election,
/// `Some(false)` for an optional payment with no consequence on declining,
/// `None` for any other frame.
pub fn fixed_pay(frames: &[u8], used: u16, slots: usize, at: u16) -> Option<bool> {
    let f = crate::control::frame_at(frames, used, at)?;
    if f.kind != crate::control::FrameKind::Choose {
        return None;
    }
    let off = usize::from(f.at);
    if frames.get(off + CKIND).is_none_or(|&c| c & MIXED == 0) {
        return None;
    }
    let t = off + SET + 2 * set_bytes(slots);
    match frames.get(t + 2).copied() {
        Some(PAY_UNLESS_FLAG) => Some(true),
        Some(PAY_MAY_FLAG) => Some(false),
        _ => None,
    }
}

/// Records fixed-object payment `flag` ([`PAY_UNLESS_FLAG`] or [`PAY_MAY_FLAG`])
/// in tail byte 2 of mixed frame `at`.
pub(crate) fn set_pay_flag<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    flag: u8,
) -> Result<(), StepError> {
    let t = tail(cx.g, usize::from(at));
    cx.set(t + 2, 1, u64::from(flag))
}

/// Marks the candidates of the source-of-damage frame `at` ([`source_zone`]
/// slots that pass `f`) and flags the frame.
pub(crate) fn begin_source<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    seat: u8,
    f: &pf::Filter,
    src: (u32, i16),
    ctl: u8,
) -> Result<(), StepError> {
    super::object::begin(cx, at, seat, f, src, ctl, super::kind::SOURCE_ZONES)?;
    let t = tail(cx.g, usize::from(at));
    cx.set(t + 2, 1, u64::from(SOURCE_FLAG))
}

/// Reads anew what may be chosen at the object choice `f` after a player has left the game
/// (CR 609.7a, 800.4a): the card a departed player's permanent had exiled can come back in the
/// same step (CR 610.3), and what a departed object named is a choice no more. Picks already made
/// stay made while their object is still a candidate. Another slot may stand for a token that is
/// gone ([`super::departed`]), so the marks go with it. A pick among the objects of a set register
/// reads them from the ops that filled it ([`super::set::again`]). Payments ([`is_pay`]),
/// seats-only choices ([`is_seats_only`]), a pile and a choice of a card to cast keep their list as
/// it was before the departure.
pub(in crate::control) fn again<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: crate::control::FrameRef,
) -> Result<(), StepError> {
    use super::kind;
    let at = usize::from(f.at);
    let ck = byte(cx.g, at + super::CKIND);
    // A pick within a set keeps its list in the frame's register: the ops that filled it say it again.
    if ck & 0x0f == kind::SET && ck & super::set::BOOL_REG == 0 {
        return super::set::again(cx, f.at);
    }
    if ck & 0x0f != kind::OBJECT || is_pay(cx.g, at) || is_seats_only(cx.g, at) {
        return Ok(());
    }
    // Engine point (CR 800.4a, 610.3): wrong, a list of objects built before a player left is not built again.
    if gx_state::mutant::on("choice-list-not-built-again") {
        return Ok(());
    }
    // Engine point (CR 609.7a, 800.4a): wrong, what was a choice before a player left stays one.
    if is_source(cx.g, at) && gx_state::mutant::on("source-pick-is-read-once") {
        return Ok(());
    }
    let dest = cx.read(at + super::DEST, 2) as u16;
    // With no text left to go on there is nothing the pick could do.
    let Some((op, filter, src, ctl, x, raw)) = crate::exec::choice::posed_choice(cx, dest) else {
        return Ok(());
    };
    let parent = cx.frame(dest).ok_or(StepError::BadFrame(dest))?;
    let last = parent.pc.wrapping_sub(1);
    let pc = parent.pc;
    let regs = crate::control::resolve::load_regs(cx, usize::from(dest));
    let seat = byte(cx.g, at + super::SEAT);
    let reg = byte(cx.g, at + super::REG);
    let r = Repose {
        parent,
        frame: f.at,
        last,
        pc,
        regs: &regs,
        op,
        kind: ck,
        seat,
        reg,
        raw,
        filter: &filter,
        src: (src, x),
        ctl,
    };
    repose(cx, &r)
}

/// What an open choice carries into [`repose`]: the parent frame's stop, the frame to fill, the
/// instruction and its operand word, and the filter's source seat and controller.
struct Repose<'a> {
    parent: crate::control::FrameRef,
    frame: u16,
    last: u16,
    pc: u16,
    regs: &'a crate::exec::Regs,
    op: gx_prog::op::Opcode,
    kind: u8,
    seat: u8,
    reg: u8,
    raw: u32,
    filter: &'a gx_prog::filter::Filter,
    src: (u32, i16),
    ctl: u8,
}

/// The list of an open choice built again along the one path that posed it (CR 608.2d, 610.3,
/// 800.4a): its instruction, frame bytes and operand word decide which list and its bounds.
fn repose<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    r: &Repose<'_>,
) -> Result<(), StepError> {
    use crate::control::choose::kind;
    use crate::exec::choice::{Pose, hand_bounds, mixed_bounds, mixed_flag, mixed_owner_mode};
    use gx_prog::op::{Opcode, choose_objs};
    let (bounds, flag, owner, reg) = match r.op {
        Opcode::ChooseObjs => {
            let (_, _, _, mode, owner) = choose_objs::unpack(r.raw);
            let Some(flag) = mixed_flag(mode) else {
                return Ok(());
            };
            let owner = mixed_owner_mode(mode).then_some(owner);
            (
                mixed_bounds(r.raw),
                kind::OBJECT | super::MIXED | flag,
                owner,
                r.reg,
            )
        }
        Opcode::ChooseObj => (crate::exec::choice::obj_bounds(r.raw), r.kind, None, r.reg),
        Opcode::ChooseHand => {
            let (min, max, mode) = hand_bounds(r.raw);
            if r.kind & (kind::HAND_ZONE | kind::GRAVE_ZONE) == kind::SET_ZONE
                || !matches!(
                    mode,
                    gx_prog::op::choose_hand::HAND | gx_prog::op::choose_hand::GRAVE
                )
            {
                return Ok(());
            }
            ((min, max), r.kind, None, r.reg)
        }
        _ => return Ok(()),
    };
    let pose = Pose {
        kind: flag,
        seat: r.seat,
        reg,
        bounds,
        filter: r.filter,
        src: r.src,
        ctl: r.ctl,
        owner,
        again: true,
    };
    if r.op == Opcode::ChooseObjs {
        crate::exec::choice::pose_mixed(cx, r.parent, r.frame, (r.last, r.pc), r.regs, &pose)
    } else {
        crate::exec::choice::pose_object(cx, r.parent, r.frame, (r.last, r.pc), r.regs, &pose)
    }
}

/// Marks the seat candidates of the seats-only mixed frame `at`
/// (`CHOOSE_SEAT`, CR 608.2d, 102.3, 800.4a): writes the live candidate mask
/// to tail byte 0 and [`SEATS_ONLY`] to tail byte 2; the frame's object
/// bitsets stay zero.
pub(crate) fn begin_seats<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    cands: u8,
) -> Result<(), StepError> {
    let mask = cands & cx.live_mask();
    let t = tail(cx.g, usize::from(at));
    cx.set(t, 1, u64::from(mask))?;
    cx.set(t + 2, 1, u64::from(SEATS_ONLY))
}

/// Marks the candidates of a damage-recipient mixed frame `at` (`CHOOSE_OBJS`
/// with `choose_objs::RECIPIENT`, CR 608.2d): `owner` (if still in the game) in
/// tail byte 0 and the battlefield permanents controlled by `owner` passing `f`
/// in the object bitset, posing one pick list.
pub(crate) fn begin_recipient<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    owner: u8,
    f: &pf::Filter,
    src: (u32, i16),
) -> Result<(), StepError> {
    // Engine point (CR 608.2d): wrong, only the player is offered and never their planeswalkers.
    if !gx_state::mutant::on("recipient-choice-player-only") {
        super::object::begin(cx, at, owner, f, src, owner, 0)?;
    }
    let live = cx.live_mask();
    let mask = if has(live, owner) { 1u8 << owner } else { 0 };
    let t = tail(cx.g, usize::from(at));
    cx.set(t, 1, u64::from(mask))?;
    cx.set(t + 2, 1, u64::from(RECIPIENT_FLAG))
}

/// Marks the candidates of the hand-choice mixed frame `at`: the cards in
/// `owner`'s hand that pass `f` (tested against `ctl`), and with `yard` those in
/// their graveyard too, and records `owner` in tail byte 3 (CR 608.2d, 701.9a,
/// 400.3).
pub(crate) fn begin_hand<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    owner: u8,
    f: &pf::Filter,
    src: (u32, i16),
    ctl: u8,
    yard: bool,
) -> Result<(), StepError> {
    super::object::begin(cx, at, owner, f, src, ctl, super::kind::HAND_ZONE)?;
    if yard {
        // `begin` writes whole words, so the hand's marks are kept and joined.
        let base = usize::from(at) + SET + set_bytes(cx.g.regions().slots.len());
        let words = (cx.g.regions().slots.len() / 8).div_ceil(8);
        let mut hand = [0u64; crate::control::activate::SLOT_WORDS / 2];
        for (k, w) in hand.iter_mut().enumerate().take(words) {
            *w = cx.read(base + 8 * k, 8);
        }
        super::object::begin(cx, at, owner, f, src, ctl, super::kind::GRAVE_ZONE)?;
        for (k, w) in hand.iter().enumerate().take(words) {
            let now = cx.read(base + 8 * k, 8);
            if now | w != now {
                cx.set(base + 8 * k, 8, now | w)?;
            }
        }
    }
    let t = tail(cx.g, usize::from(at));
    cx.set(
        t + 2,
        1,
        u64::from(if yard { HAND_GRAVE_FLAG } else { HAND_FLAG }),
    )?;
    cx.set(t + 3, 1, u64::from(owner))
}

/// The seats of `mask` still in the game: a player who has left can't be chosen (CR 608.2d, 800.4a).
fn staying<G: EmitStore>(g: &mut G, mask: u8) -> u8 {
    // Engine point (CR 800.4a): wrong, a player who has left stays on the list and in the picks.
    if gx_state::mutant::on("departed-seat-still-offered") {
        return mask;
    }
    (0..SEATS as u8).fold(0, |m, s| {
        m | (mask & 1 << s & !(u8::from(crate::exec::each::left(g, s)) << s))
    })
}

/// The candidate seats of the mixed frame at `at` that are still in the game and not yet picked.
fn seats_open<G: EmitStore>(g: &mut G, at: usize) -> u8 {
    let t = tail(g, at);
    let open = byte(g, t) & !byte(g, t + 1);
    if open == 0 { 0 } else { staying(g, open) }
}

/// Whether seat `s` is a candidate of the mixed frame at `at` not yet picked.
fn seat_open<G: EmitStore>(g: &mut G, at: usize, s: usize) -> bool {
    seats_open(g, at) >> s & 1 != 0
}

/// Takes the seats that have left out of the picked seats of the frame at `at`; returns how many.
pub(super) fn drop_seats<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> Result<u8, StepError> {
    if !is(cx.g, at) {
        return Ok(0);
    }
    let t = tail(cx.g, at) + 1;
    let picked = byte(cx.g, t);
    let stay = staying(cx.g, picked);
    if stay != picked {
        cx.set(t, 1, u64::from(stay))?;
    }
    Ok((picked & !stay).count_ones() as u8)
}

/// Whether the mixed frame at `at` has a seat left to pick.
pub(super) fn seat_left<G: EmitStore>(g: &mut G, at: usize) -> bool {
    is(g, at) && seats_open(g, at) != 0
}

/// Number of candidate seats of the mixed frame at `at` still in the game, picked or not.
pub(super) fn cand_seats<G: EmitStore>(g: &mut G, at: usize) -> usize {
    if !is(g, at) {
        return 0;
    }
    let t = tail(g, at);
    let cands = byte(g, t);
    staying(g, cands).count_ones() as usize
}

/// Lists `CHOOSE | seat` for every open seat of a mixed frame, ascending;
/// `false` once the sink is full. A frame that is not mixed lists nothing.
pub(super) fn list<G: EmitStore>(g: &mut G, at: usize, sink: &mut Sink) -> bool {
    if !is(g, at) {
        return true;
    }
    let open = seats_open(g, at);
    (0..SEATS)
        .filter(|&s| open >> s & 1 != 0)
        .all(|s| sink.push(code(class::CHOOSE, s as u32)))
}

/// Picks seat `s` of the mixed frame at `at`.
pub(super) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    s: u32,
) -> Result<(), StepError> {
    let s = s as usize;
    if s >= SEATS || !seat_open(cx.g, at, s) {
        return Err(StepError::OutOfRange);
    }
    let t = tail(cx.g, at) + 1;
    let b = byte(cx.g, t);
    cx.set(t, 1, u64::from(b | 1 << s))?;
    let picked = byte(cx.g, at + PICKED);
    cx.set(at + PICKED, 1, u64::from(picked.saturating_add(1)))
}

/// Marks the candidates of the mixed frame `at`: the battlefield permanents
/// that pass `f` and hold a counter, and the live seats that hold a seat
/// counter.
pub(crate) fn begin<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    seat: u8,
    f: &pf::Filter,
    src: (u32, i16),
    ctl: u8,
) -> Result<(), StepError> {
    super::object::begin(cx, at, seat, f, src, ctl, 0)?;
    let at = usize::from(at);
    let s = cx.g.regions().slots.len();
    let base = at + SET + set_bytes(s);
    for i in 0..s {
        let b = byte(cx.g, base + i / 8);
        if b >> (i % 8) & 1 != 0
            && !cx
                .g
                .regions()
                .slots
                .get(i)
                .is_some_and(gx_state::event::emit::KeptCells::any)
        {
            cx.set(base + i / 8, 1, u64::from(b & !(1 << (i % 8))))?;
        }
    }
    let live = cx.live_mask();
    let mut mask = 0u8;
    for k in 0..cx.seats().min(SEATS) {
        let held = gx_state::event::counter::SEAT_KINDS
            .iter()
            .any(|&id| crate::exec::counters::seat_counter(cx.g, k, id) != 0);
        mask |= u8::from(held && has(live, k as u8)) << k;
    }
    let t = tail(cx.g, at);
    cx.set(t, 1, u64::from(mask))
}

/// Hands the picked seats of the frame at `at`, as a mask of `1 << seat` of
/// the seats still in the game, to register `reg` of the `Resolve` frame
/// `dest`.
pub(super) fn deliver_seats<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    dest: u16,
    reg: u8,
) -> Result<(), StepError> {
    let t = tail(cx.g, at);
    let picked = byte(cx.g, t + 1) & cx.live_mask();
    let seat = byte(cx.g, at + super::SEAT);
    let val = super::option::known_to(cx, at as u16, u32::from(picked), seat);
    crate::control::resolve::put_reg(cx, dest, reg, val)
}
