//! `gx-view::seat_view`: what each seat may know.
//!
//! Design: [12-state-blob.md](../../../docs/hld/12-state-blob.md) ("Redact",
//! "Seat view agreement"); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! One rule (CR 400.2, 708.2, 708.5): a seat knows a live object's identity
//! when the slot's `known` mask holds it. The `ZoneMove` fold keeps the mask
//! (every seat in a public zone, the owner in its hand, nobody in a
//! library), `TurnFaceDown` narrows it to the controller, `Conceal` and `LookAt`
//! hand a card exiled face down to the one seat that may look at it (CR 406.3)
//! and `TurnFaceUp` widens it to all, so no face-down test is needed here. An object a seat
//! does not know is shown as [`redact_slot`] leaves it: the unknown card,
//! with its zone, owner, controller, counters, damage and public status.
//!
//! The control stack names hidden cards too (CR 400.2): a `Choose` frame's
//! pick set, and for a framed kind its candidate set, and a `Resolve` frame's
//! set registers are slot bitsets. [`redact_frames`] clears the bit of every
//! hidden slot in them, [`redact_counts`] zeroes what counts or tests hidden cards, and
//! [`redact_drawn`] takes away the question about a card just drawn; every other frame byte is
//! public (12 "Redact").
//!
//! [`sees`] and [`hidden`] are the per-slot query a session calls;
//! [`redact_slot`], [`redact_links`], [`redact_left`], [`redact_piles`] and [`redact_frames`] are the store-side
//! half of 12's agreement check, whose blob-side half is `gx-blob::redact`. Both read only `KNOWN` and `ZONE`
//! and write nothing in the store. Cost: one byte test per slot asked; no
//! game state, no derived buffer, nothing per event: a game with no
//! session pays nothing.
//!
//! The derived view [`pull`] stays [`DeriveError::NotBuilt`]: the seat view
//! is computed on demand, not kept per transition.

use crate::derive::{self, Buffer, DeriveError, Program, Pull, Source, ViewId, Work};
use gx_state::event::emit::pile::{COMP_FACE_DOWN, comp_flags, cover_comp, pile_comp};
use gx_state::event::emit::{
    CHOOSE_KIND, DECISION_PENDING, GAME_KIND, MAX_SETS, REDACTED_RESOLVE, RESOLVE_KIND,
    SECRET_LINK, TURN_KIND, choose_pick, frame, secret, set_tail,
};
use gx_state::store::d01_store_identity_zones::{SeatFacts, Slot};
use gx_state::store::d04_control_stack::{
    Control, FrameChoose, FrameGame, FrameResolve, FrameTurn,
};
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::store::d10_combat::Combatant;
use gx_state::store::d11_copy_faces::Pile;
use gx_state::zone::{self, ZoneKind, status};

mod hidden;
pub use hidden::{redact_hidden, redact_rows};

/// This view's id in derive's dependency order (D4).
pub const ID: ViewId = ViewId::SeatView;

/// The card id a seat sees for an object it does not know (12: the unknown
/// card key). Card id 0 is never a card definition.
pub const UNKNOWN_CARD: u16 = 0;

/// The "picked this round" bit of an object's status word in the seat
/// encoding (CR 101.4b): view-derived, never in a store slot (a slot's
/// `status` stops at bit 12); no event writes it.
pub const PICKED_ROUND: u16 = 1 << 15;

/// The `origin` of a redacted slot: none (15's subgame origin).
pub const NO_ORIGIN: u16 = 0xFFFF;

/// Status bits every seat sees of every object (12 "Redact": the public
/// status bits): tapped, face down, phased out, token, copy, summoning
/// sick, attacking, blocking. Flipped and transformed name a face, so a seat
/// that does not know the object does not see them.
pub const PUBLIC_STATUS: u16 = status::TAPPED
    | status::FACE_DOWN
    | status::PHASED_OUT
    | status::TOKEN
    | status::COPY
    | status::SICK
    | status::ATTACKING
    | status::BLOCKING;

/// Whether slot `s` holds an object (it is in a zone).
pub const fn live(s: &Slot, n: usize) -> bool {
    !matches!(zone::kind(s.zone, n), ZoneKind::None)
}

/// Whether `seat` knows the identity of the object in `s` (CR 400.2,
/// 708.5): a live slot whose `known` mask holds `seat`. A seat past the
/// mask's eight bits knows nothing.
pub const fn sees(s: &Slot, seat: u8, n: usize) -> bool {
    live(s, n) && seat < 8 && s.known & (1u8 << (seat & 7)) != 0
}

/// Whether every seat may read the characteristics of the object in `s`
/// whether or not it knows the object: a face-down permanent or spell (CR
/// 708.2, 708.4). Its identity stays hidden (708.5), but what it is, the
/// profile its `down` byte names as modified by the effects that apply to
/// it, is public; its `chars` entry is computed from that profile (layer 1b,
/// 708.10) and none of the hidden face's abilities apply (708.2a), so it
/// carries no characteristic of the hidden face. A card face down in another
/// zone (exile, CR 406.3) has no public characteristics: `false` there.
pub const fn public_chars(s: &Slot, n: usize) -> bool {
    live(s, n)
        && s.status & status::FACE_DOWN != 0
        && (s.zone == zone::battlefield(n) || s.zone == zone::stack(n))
}

/// Whether the live object in `s` is hidden from `seat`.
pub const fn hidden(s: &Slot, seat: u8, n: usize) -> bool {
    live(s, n) && !sees(s, seat, n)
}

/// Whether `seat` knows slot `slot` of `slots`; `false` for a slot past the end.
pub fn sees_at(slots: &[Slot], slot: usize, seat: u8, n: usize) -> bool {
    slots.get(slot).is_some_and(|s| sees(s, seat, n))
}

/// `s` as a seat that does not know it sees it (12 "Redact"): the unknown
/// card, no face, no copiable values, no commander marker, no subgame
/// origin, public status bits only. Zone, owner, controller, position,
/// counters, damage and attachments stay.
pub fn redact_slot(s: &mut Slot) {
    s.card = UNKNOWN_CARD;
    s.face = 0;
    s.base = 0;
    s.cmdr = 0;
    s.origin = NO_ORIGIN;
    s.status &= PUBLIC_STATUS;
}

/// Redacts, in place, every slot of `slots` hidden from `seat` (a copy the
/// caller owns for export, never the game's store). Returns how many.
pub fn redact_slots(slots: &mut [Slot], seat: u8, n: usize) -> usize {
    let mut k = 0;
    for s in slots.iter_mut().filter(|s| hidden(s, seat, n)) {
        redact_slot(s);
        k += 1;
    }
    k
}

/// The link ids whose record keeps its value when its owner is hidden from a
/// seat, in a redacted copy and in a world a search deals
/// (`gx-core::marks::link`; `gx-core`'s `marks_registry` test pins each id to
/// its name). A record here holds only facts every seat sees: who may play the
/// card, since which turn, which row of a public table; it never names a card.
/// Foretelling and plotting are special actions everyone sees (CR 702.143a,
/// 702.143b, 702.170a), so a face-down card's seat and turn are public while
/// which card it is stays hidden (CR 406.3, 406.3a). A kind not listed is
/// blanked: a hidden object's named card lives there (CR 702.106b).
///
/// - `FORETOLD`: seat and turn of the foretelling. Public.
/// - `PLOTTED`: seat and turn of the plotting. Public.
/// - `WARPED`: owner and turn it was exiled by warp. Public.
/// - `PLAY_PERMIT`: seat and program row of a play permission. Public.
/// - `HELD`: the row of the delayed record that holds the object, a row
///   of a public table. Public.
pub const PUBLIC_LINKS: &[u16] = &[
    0x7F5B, // FORETOLD
    0x7F5A, // PLOTTED
    0x7F6E, // WARPED
    0x7F58, // PLAY_PERMIT
    0x7F69, // HELD
];

/// Whether a record of link `id` keeps its value when its owner is hidden
/// ([`PUBLIC_LINKS`]).
pub fn link_is_public(id: u16) -> bool {
    PUBLIC_LINKS.contains(&id)
}

/// Blanks the value of every linked-ability record (CR 607) whose owning
/// object is hidden from `seat` (12 "Redact": a hidden object's named card
/// lives there, 702.106b), in a copy the caller owns, except a kind of
/// [`PUBLIC_LINKS`], and takes the answer out of every secret choice (CR 101.4) of a seat whose answers
/// `seat` doesn't know ([`secret::known`], read from `facts`). Returns how many.
pub fn redact_links(
    links: &mut [LinkedAbilityRecord],
    (slots, facts): (&[Slot], &[SeatFacts]),
    seat: u8,
    n: usize,
) -> usize {
    let mut k = 0;
    let known = secret::known(facts, seat);
    for l in links.iter_mut() {
        if l.link == SECRET_LINK {
            // The object it belongs to resolves: that it is there is no secret.
            if l.owner != 0 && secret::hidden(l.value, known) {
                l.value = secret::covered(l.value);
                k += 1;
            }
            continue;
        }
        let owner = usize::from(l.owner as u16);
        if l.owner != 0
            && !link_is_public(l.link)
            && slots.get(owner).is_some_and(|s| hidden(s, seat, n))
        {
            l.value = 0;
            k += 1;
        }
    }
    k
}

/// Takes out which card each part of a merged permanent is that lies face down (CR 708.5, 731.2e): the top one for
/// a seat that may not look at the permanent, one under it for all but the permanent's controller. In a copy the
/// caller owns.
pub fn redact_piles(piles: &mut [Pile], slots: &[Slot], seat: u8, n: usize) {
    for p in piles.iter_mut().filter(|p| p.len != 0) {
        let Some(s) = slots.get(usize::from(p.obj as u16)) else {
            continue;
        };
        for i in 0..usize::from(p.len) {
            let blind = if i == 0 {
                hidden(s, seat, n)
            } else {
                s.controller() != seat
            };
            if blind && comp_flags(pile_comp(p, i)) & COMP_FACE_DOWN != 0 {
                cover_comp(p, i);
            }
        }
    }
}

/// Clears the creature of every left row of the combat table (a row of no combatant, CR 508.5)
/// whose slot holds an object hidden from `seat` now (12 "Redact"), in a copy the caller owns.
/// Returns how many.
pub fn redact_left(rows: &mut [Combatant], slots: &[Slot], seat: u8, n: usize) -> usize {
    let mut k = 0;
    for c in rows.iter_mut().filter(|c| c.obj == 0) {
        let now = slots.get(usize::from(c.declared_target as u16));
        if c.declared_target != 0 && now.is_some_and(|s| hidden(s, seat, n)) {
            c.declared_target = 0;
            k += 1;
        }
    }
    k
}

/// The `ckind` of a choice between options (`gx-core::control::choose::kind::OPTION`, pinned equal by a `gx-core`
/// test).
pub const OPTION_KIND: u8 = 13;

/// The `ckind` bit of an APNAP round (`gx-core::control::choose::APNAP`,
/// pinned equal by a `gx-core` test): every live seat chooses, in turn order.
pub const APNAP: u8 = 0x80;

/// Calls `f(slot, card)` for each object that players in turn order have picked so far, as `seat` sees it (CR 101.4b,
/// 101.4a): the sets of [`round_pick_sets`] for the `Choose` frame at `at`, in slot order, with the card id `seat`
/// sees: the pick's own card when it knows the object ([`sees`]), else [`UNKNOWN_CARD`] (a pick 101.4a leaves face
/// down, which is still shown as a card). `None` when the frame is no such pick; otherwise the number of picks. A
/// caller reads the frame of the decision it is showing (`gx-core::control::frame_at`); nothing here writes, so a seat
/// that asks costs a few byte tests per slot. The last operand of `f` is how many votes the object has where the picks
/// are votes (CR 701.38a), 0 where they aren't.
pub fn round_picks(
    frames: &[u8],
    at: usize,
    slots: &[Slot],
    seat: u8,
    n: usize,
    mut f: impl FnMut(usize, u16, u32),
) -> Option<usize> {
    let sets = round_pick_sets(frames, at, slots.len())?;
    let mut picked = 0;
    for (i, s) in slots.iter().enumerate() {
        // Engine point (CR 101.4b): wrong, a later seat is shown none of the
        // round's earlier picks.
        if !sets.has(frames, i)
            || (gx_state::mutant::LIVE && gx_state::mutant::on("earlier-picks-hidden"))
        {
            continue;
        }
        // Engine point (CR 101.4a): wrong, a pick left face down is named.
        let named = gx_state::mutant::LIVE && gx_state::mutant::on("face-down-pick-named");
        let card = if named || sees(s, seat, n) {
            s.card
        } else {
            UNKNOWN_CARD
        };
        f(i, card, told(sets.votes(frames, i)));
        picked += 1;
    }
    Some(picked)
}

/// The number `n` of votes as it is told. Engine point (CR 101.4b): wrong, more than one vote is told as one.
fn told(n: u32) -> u32 {
    if gx_state::mutant::LIVE && gx_state::mutant::on("votes-told-as-one") {
        return n.min(1);
    }
    n
}

/// The `ckind` of a "you may" (`gx-core::control::choose::kind::FLOW`, pinned equal by a `gx-core` test).
pub const MAY_KIND: u8 = 3;

/// How many votes each word has so far, in the order of the options, for the `Choose` frame at `at` of `options`
/// options: what the players before know of a vote for a word (CR 701.38b, 101.4b). `None` for any other choice.
/// They are registers of the `Resolve` frame below, from the one that `FrameChoose::earlier` names on.
pub fn word_votes(frames: &[u8], at: usize, options: usize) -> Option<impl Iterator<Item = u32>> {
    let byte = |o: usize| frames.get(at + o).copied();
    let option = byte(core::mem::offset_of!(FrameChoose, ckind))? & 0x0f == OPTION_KIND;
    if byte(0) != Some(CHOOSE_KIND) || !option {
        return None;
    }
    let first = usize::from(byte(core::mem::offset_of!(FrameChoose, earlier))?).checked_sub(1)?;
    let host = below(frames, at)?;
    let regs = host + core::mem::offset_of!(FrameResolve, regs);
    let end = host + core::mem::offset_of!(FrameResolve, iter);
    let (numbers, _) = frames.get(regs + 4 * first..end)?.as_chunks::<4>();
    let votes = numbers.get(..options)?.iter();
    Some(votes.map(|b| told(u32::from_le_bytes(*b))))
}

/// The `Resolve` frame that the answer of the `Choose` frame at `at` goes to.
fn below(frames: &[u8], at: usize) -> Option<usize> {
    let d = at + core::mem::offset_of!(FrameChoose, dest);
    let &[lo, hi] = frames.get(d..d + 2)? else {
        return None;
    };
    let host = usize::from(u16::from_le_bytes([lo, hi]));
    (frames.get(host) == Some(&RESOLVE_KIND)).then_some(host)
}

/// Where the picks of players in turn order lie among the bytes of the control stack: slot bitsets, one bit per
/// slot. The bytes are the store's, unredacted: a caller shows only the slots its seat lists ([`round_picks`] names a
/// hidden one without its card).
#[derive(Clone, Copy, Debug)]
pub struct PickSets {
    /// Bytes of one set.
    len: usize,
    /// Its start in the `Choose` frame.
    own: usize,
    /// The start of the register with the earlier picks, and how many there are from it on: more than one hold the
    /// votes of each object in binary, the lowest digit first; none for an APNAP round.
    earlier: (usize, usize),
    /// Whether they are votes.
    votes: bool,
}

impl PickSets {
    /// Whether the object in `slot` is picked.
    #[inline]
    pub fn has(&self, frames: &[u8], slot: usize) -> bool {
        slot / 8 < self.len
            && (self.bit(frames, self.own, slot)
                || (0..self.earlier.1).any(|k| self.bit(frames, self.digit(k), slot)))
    }

    /// How many votes the players before gave the object in `slot`; 0 where the picks are no votes.
    pub fn votes(&self, frames: &[u8], slot: usize) -> u32 {
        if !self.votes || slot / 8 >= self.len {
            return 0;
        }
        (0..self.earlier.1)
            .map(|k| u32::from(self.bit(frames, self.digit(k), slot)) << k)
            .sum()
    }

    fn digit(&self, k: usize) -> usize {
        self.earlier.0 + k * self.len
    }

    #[inline]
    fn bit(&self, frames: &[u8], set: usize, slot: usize) -> bool {
        frames
            .get(set + slot / 8)
            .is_some_and(|b| b & (1 << (slot % 8)) != 0)
    }
}

/// The picks that the players before know of (CR 101.4b) for the `Choose` frame at `at`, in a game of `slots` slots.
/// Of an APNAP round over objects that is the frame's own pick set. Of a pick in a loop over the players it is that
/// one, with what this player has picked so far, and the set register of the frame below that `FrameChoose::earlier`
/// names, or with [`DIGITS`](gx_prog::op::choose_hand::DIGITS) that one and all after it, the votes. A "you may" in
/// such a loop picks nothing itself and shows that register alone.
/// `None` when the frame is neither.
pub fn round_pick_sets(frames: &[u8], at: usize, slots: usize) -> Option<PickSets> {
    let &[kind, _, s0, s1, _, _, _, _] = frames.get(at..at + frame::HEADER)? else {
        return None;
    };
    let size = usize::from(u16::from_le_bytes([s0, s1]));
    if kind != CHOOSE_KIND || size < FrameChoose::SIZE {
        return None;
    }
    let byte = |o: usize| frames.get(at + o).copied();
    let ck = byte(core::mem::offset_of!(FrameChoose, ckind))?;
    let earlier = usize::from(byte(core::mem::offset_of!(FrameChoose, earlier))?);
    let may = ck & 0x0f == MAY_KIND && earlier != 0;
    if choose_pick::OBJECT_KINDS >> (ck & 0x0f) & 1 == 0 && !may {
        return None;
    }
    let (own, len) = (at + FrameChoose::SIZE, slots.div_ceil(8));
    if earlier == 0 {
        return (ck & APNAP != 0).then_some(PickSets {
            len,
            own,
            earlier: (0, 0),
            votes: false,
        });
    }
    let digits = usize::from(gx_prog::op::choose_hand::DIGITS);
    let (votes, set) = (earlier & digits != 0, earlier & !digits);
    let tail = below(frames, at)? + FrameResolve::SIZE;
    let held = usize::from(*frames.get(tail + set_tail::K)?).min(MAX_SETS);
    let first = set.checked_sub(1).filter(|&k| k < held)?;
    let set = tail + set_tail::SETS + first * (slots / 8);
    Some(PickSets {
        len,
        own: if may { set } else { own },
        earlier: (set, if votes { held - first } else { 1 }),
        votes,
    })
}

/// Clears, in the slot bitset `set`, the bit of every slot hidden from `seat`;
/// returns how many.
fn clear_hidden(set: &mut [u8], slots: &[Slot], seat: u8, n: usize) -> usize {
    let mut k = 0;
    for (i, s) in slots.iter().enumerate() {
        if let Some(b) = set.get_mut(i / 8)
            && *b & (1 << (i % 8)) != 0
            && hidden(s, seat, n)
        {
            *b &= !(1 << (i % 8));
            k += 1;
        }
    }
    k
}

/// Clears the bit of every slot hidden from `seat` in the control stack's
/// slot bitsets (12 "Redact"): the pick set, and for a framed kind the
/// candidate set, of every `Choose` frame of an object kind, and the set
/// registers of every `Resolve` frame (CR 400.2). Answer kinds, headers and
/// every other frame are public and stay. Walks `below` from the top frame,
/// at most `depth` frames, and stops at a header that runs past `used`; works
/// on a copy the caller owns. Returns how many bits it cleared.
pub fn redact_frames(
    frames: &mut [u8],
    control: &Control,
    slots: &[Slot],
    seat: u8,
    n: usize,
) -> usize {
    let used = usize::from(control.used).min(frames.len());
    let mut at = usize::from(control.top);
    let mut cleared = 0;
    for _ in 0..control.depth {
        let Some(&[kind, _, s0, s1, _, _, b0, b1]) = frames.get(at..at + frame::HEADER) else {
            break;
        };
        let size = usize::from(u16::from_le_bytes([s0, s1]));
        let below = u16::from_le_bytes([b0, b1]);
        let end = at + size;
        if size < frame::HEADER || end > used {
            break;
        }
        let mut sets = None;
        if kind == CHOOSE_KIND && size >= FrameChoose::SIZE {
            let k = frames
                .get(at + core::mem::offset_of!(FrameChoose, ckind))
                .map_or(0x0f, |c| c & 0x0f);
            let bytes = slots.len().div_ceil(8).next_multiple_of(8);
            let count = 1 + usize::from(choose_pick::FRAMED_KINDS >> k & 1);
            if choose_pick::OBJECT_KINDS >> k & 1 != 0 {
                sets = Some((at + FrameChoose::SIZE, bytes, count));
            }
        } else if kind == RESOLVE_KIND && size > FrameResolve::SIZE {
            let t = at + FrameResolve::SIZE;
            let k = usize::from(frames.get(t + set_tail::K).copied().unwrap_or(0)).min(MAX_SETS);
            sets = Some((t + set_tail::SETS, slots.len() / 8, k));
        }
        if let Some((from, bytes, count)) = sets
            && bytes > 0
            && from + count * bytes <= end
            && let Some(sets) = frames.get_mut(from..from + count * bytes)
        {
            for set in sets.chunks_mut(bytes) {
                cleared += clear_hidden(set, slots, seat, n);
            }
        }
        if below == frame::NONE_BELOW {
            break;
        }
        at = usize::from(below);
    }
    cleared
}

/// Takes a question that only the holder of a certain card is asked off the control stack of a seat that is not
/// asked, as if nobody were asked anything yet: the question itself tells what is in the hand. It is the one about a
/// card just drawn (CR 402.3, 702.94a), or the one about the cards of an opening hand (CR 103.6, 400.2); below that
/// one the game stands as if its first turn were next, where a game in which nobody holds such a card is. Call it
/// after [`redact_frames`] and [`redact_counts`].
pub fn redact_drawn(frames: &mut [u8], control: &mut Control, seat: u8) {
    let (top, used) = (usize::from(control.top), usize::from(control.used));
    let Some(f) = frames.get_mut(top..used) else {
        return;
    };
    let kindx = core::mem::offset_of!(FrameChoose, kindx);
    let drawn = control.depth != 0
        && f.first() == Some(&CHOOSE_KIND)
        && f.get(kindx) == Some(&choose_pick::DRAWN_KIND);
    let Some(&[_, _, _, _, _, _, b0, b1]) = f.get(..frame::HEADER) else {
        return;
    };
    let below = u16::from_le_bytes([b0, b1]);
    if control.depth == 0 || control.seat == seat || control.answerer == seat {
        return;
    }
    let opening = !drawn && opening_at(frames, control, below);
    if !drawn && !opening {
        return;
    }
    if let Some(f) = frames.get_mut(top..used) {
        f.fill(0);
    }
    if opening && let Some(g) = frames.get_mut(usize::from(below)..) {
        let pc = choose_pick::TURNS_PC.to_le_bytes();
        if let Some(at) = g.get_mut(frame::PC..frame::PC + 2) {
            at.copy_from_slice(&pc);
        }
        let done = core::mem::offset_of!(FrameGame, reserve);
        zero(g, done..done + 2);
    }
    *control = Control {
        top: if below == frame::NONE_BELOW { 0 } else { below },
        used: control.top,
        depth: control.depth - 1,
        flags: control.flags & !DECISION_PENDING,
        reserve: control.reserve,
        ..Control::ZERO
    };
}

/// Whether the question on top of the control stack, over the frame at `below`, is one about the cards of an opening
/// hand (`gx-core::control::game::opening`): a `Choose` frame on the `Game` frame at that stage.
fn opening_at(frames: &[u8], control: &Control, below: u16) -> bool {
    let choose = frames.get(usize::from(control.top)) == Some(&CHOOSE_KIND);
    let game = (frames.get(usize::from(below)..)).filter(|g| g.len() >= FrameGame::SIZE);
    choose
        && game.is_some_and(|g| {
            let pc = choose_pick::OPENING_PC.to_le_bytes();
            g.first() == Some(&GAME_KIND) && g.get(frame::PC..frame::PC + 2) == Some(&pc[..])
        })
}

/// Zeroes what the control stack counts about cards `seat` may not look at (CR 402.3, 401.2, 708.5).
/// For a seat that neither decides nor answers: the number of legal actions, and the least and the
/// most of a choice of objects, both cut to what is there to choose. For every seat: the registers
/// and the saved word of a resolution, which no player is told (a test of a card another player
/// looks at, the order of a scry), how many
/// answers of the turn had a second option, and the loop detection's count and fingerprints, which
/// are taken over every hidden card. Call it before [`redact_drawn`].
pub fn redact_counts(frames: &mut [u8], control: &mut Control, seat: u8) {
    let asked = control.seat == seat || control.answerer == seat;
    if !asked {
        control.count = 0;
    }
    let used = usize::from(control.used).min(frames.len());
    let mut at = usize::from(control.top);
    let mut has_resolve = false;
    for _ in 0..control.depth {
        let Some(&[kind, _, s0, s1, _, _, b0, b1]) = frames.get(at..at + frame::HEADER) else {
            break;
        };
        let end = at + usize::from(u16::from_le_bytes([s0, s1]));
        let Some(f) = frames.get_mut(at..end).filter(|_| end <= used) else {
            break;
        };
        if kind == RESOLVE_KIND && f.len() >= FrameResolve::SIZE {
            has_resolve = true;
        }
        redact_frame_counts(f, asked);
        let below = u16::from_le_bytes([b0, b1]);
        if below == frame::NONE_BELOW {
            break;
        }
        at = usize::from(below);
    }
    if has_resolve {
        control.flags |= REDACTED_RESOLVE;
    }
}

/// Zeroes the bytes `run` of `f`.
fn zero(f: &mut [u8], run: core::ops::Range<usize>) {
    f.get_mut(run).unwrap_or(&mut []).fill(0);
}

/// [`redact_counts`] for the one frame `f`, header included.
fn redact_frame_counts(f: &mut [u8], asked: bool) {
    use core::mem::offset_of;
    let size = f.len();
    match f.first().copied() {
        Some(GAME_KIND) if size >= FrameGame::SIZE => {
            // Not armed, the ring may hold the mulligans' counts, which all players see.
            let armed = offset_of!(FrameGame, forced)..offset_of!(FrameGame, reserve);
            if f.get(armed.clone())
                .is_some_and(|b| b.iter().any(|&b| b != 0))
            {
                zero(f, armed);
                zero(f, offset_of!(FrameGame, ring)..FrameGame::SIZE);
            }
        }
        Some(TURN_KIND) if size >= FrameTurn::SIZE => {
            let at = offset_of!(FrameTurn, choices);
            zero(f, at..at + 2);
        }
        Some(RESOLVE_KIND) if size >= FrameResolve::SIZE => {
            let aux = offset_of!(FrameResolve, aux);
            zero(
                f,
                offset_of!(FrameResolve, regs)..offset_of!(FrameResolve, iter),
            );
            zero(f, aux..aux + 4);
        }
        Some(CHOOSE_KIND) if !asked && size >= FrameChoose::SIZE => {
            let k = f
                .get(offset_of!(FrameChoose, ckind))
                .map_or(0x0f, |c| c & 0x0f);
            if choose_pick::OBJECT_KINDS >> k & 1 != 0 {
                let min = offset_of!(FrameChoose, min);
                zero(f, min..min + 2);
            }
        }
        _ => {}
    }
}

/// Pulls the view current; reports [`DeriveError::NotBuilt`]: the seat view
/// is a query, not a kept view.
pub fn pull<G, D, P, W>(g: &G, d: &mut D, p: &P, w: &mut W) -> Result<Pull, DeriveError>
where
    G: Source + ?Sized,
    D: Buffer + ?Sized,
    P: Program,
    W: Work + ?Sized,
{
    derive::pull(g, d, p, w, ID)
}
