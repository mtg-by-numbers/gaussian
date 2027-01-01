//! `gx-core::legal`: the legal list at a decision.
//!
//! Design: [04-control-stack.md](../../../docs/hld/04-control-stack.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! An action is a `u32` **action code**: its class in bits 24 to 31 and the
//! class's operand in bits 0 to 23 ([`code`]). A decision's legal list is its
//! codes in **canonical order**: strictly ascending code. Each posing frame's
//! enumerator emits its codes in that order into a [`Sink`], and the one
//! enumerator serves both [`fill`] (the whole list into `Scratch`, once per
//! decision) and [`nth`] (rebuild entry `i` on a tag miss), so the two cannot
//! disagree. A sink that sees a code out of order counts it
//! ([`Sink::disorder`]) and tests fail on it.
//!
//! The list lives in `Scratch` ([D2](../../../docs/hld/00-decisions.md)): 1,024
//! codes and a 16-byte tag ([`Id`]: store address, the decision's `CONTROL`
//! generation, posing frame, seat, kind and the count). A decision with more actions keeps no list and
//! `apply` uses `nth` (04 "Data"). Reads `CONTROL`, `TURN` and the posing
//! frame (04 "Read-sets"); writes only `Scratch`. No allocation.

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use crate::control::{
    Ctx, DecisionKind, FrameKind, FrameRef, GameStore, StepError, choose, game, priority, replace,
};

/// Action classes: bits 24 to 31 of an action code. Canonical order sorts by
/// class first, so a pass is always entry 0 of a priority decision.
pub mod class {
    /// Pass priority (CR 117.3d).
    pub const PASS: u8 = 0x00;
    /// Keep the opening hand (CR 103.5).
    pub const KEEP: u8 = 0x01;
    /// Take a mulligan (CR 103.5).
    pub const MULLIGAN: u8 = 0x02;
    /// A special action (CR 116); operand: the object's slot and action.
    pub const SPECIAL: u8 = 0x10;
    /// Activate a mana ability with priority (CR 605.3a, D17).
    pub const MANA: u8 = 0x20;
    /// Cast a spell (CR 601); operand: the object's slot and mode.
    pub const CAST: u8 = 0x30;
    /// Activate an ability (CR 602).
    pub const ACTIVATE: u8 = 0x40;
    /// An answer to a `Choose` frame; operand: the option index.
    pub const CHOOSE: u8 = 0x50;
    /// Put the pending trigger with this row next (CR 603.3b).
    pub const ORDER: u8 = 0x60;
    /// Declare this attacker at this target (CR 508.1, D16).
    pub const ATTACK: u8 = 0x70;
    /// Declare this blocker for this attacker (CR 509.1, D16).
    pub const BLOCK: u8 = 0x80;
    /// Finish a declaration (no more attackers or blockers).
    pub const DONE: u8 = 0xF0;
}

/// Action-code operand decoders, one per class (04 "the legal list"): what a
/// host or a policy reads from a listed code without its own copy of the
/// bit layout. Each is the inverse of the encoder its class's enumerator
/// uses; tests hold them equal.
pub mod operand {
    use super::{arg_of, class, class_of};

    /// Base added to every object operand of a `CHOOSE` or `ATTACK` action
    /// (targets, attack targets, `Choose` frame hand/permanent/object choices,
    /// activation cost choices, and `Sba` legend choices): for target choices,
    /// values below this name a seat; otherwise the object is in slot
    /// `x - OBJECT_BASE`.
    pub const OBJECT_BASE: u32 = 16;

    /// Base added to a slot for a `Choose` frame's hand/permanent choice or an
    /// `Sba` frame's legend choice: equals [`OBJECT_BASE`] (#642 option A).
    pub const CHOOSE_BASE: u32 = OBJECT_BASE;

    /// A seat or an object named by an operand.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Ref {
        /// A seat.
        Seat(u8),
        /// The object in this slot.
        Object(u16),
    }

    /// The seat or object a target operand `x` names (the seat/object split).
    pub const fn target(x: u32) -> Ref {
        if x < OBJECT_BASE {
            Ref::Seat(x as u8)
        } else {
            Ref::Object((x - OBJECT_BASE) as u16)
        }
    }

    /// What the engine adds to a slot for a `CHOOSE` object operand posed by a
    /// frame of `kind` at stage `pc` (with `sba_choice` the `Sba` frame's open
    /// check byte, unread for other kinds), or `None` when the decision is not
    /// an object operand.
    ///
    /// - `(Hand | Permanent, FrameKind::Choose)`: `Some(OBJECT_BASE)`.
    /// - `(Permanent, FrameKind::Activate)` at `activate::stage::COSTS`:
    ///   `Some(OBJECT_BASE)`.
    /// - `(Permanent, FrameKind::Cast)` at `cast::stage::COSTS` (an
    ///   alternative cost's tap or a kick's sacrifice, CR 601.2h), or at
    ///   `cast::stage::TOTAL` (harmonize's creature, CR 702.180b):
    ///   `Some(OBJECT_BASE)`.
    /// - `(StateBased, FrameKind::Sba)` when `sba_choice == obj::LEGEND as u8`:
    ///   `Some(OBJECT_BASE)`.
    pub const fn object_base(
        topic: crate::control::Topic,
        kind: crate::control::FrameKind,
        pc: u16,
        sba_choice: u8,
    ) -> Option<u32> {
        use crate::control::combat::attack;
        use crate::control::{FrameKind, Topic, activate, cast};
        match (topic, kind) {
            (Topic::Hand | Topic::Permanent, FrameKind::Choose) => Some(OBJECT_BASE),
            (Topic::Permanent, FrameKind::Activate) if pc == activate::stage::COSTS => {
                Some(OBJECT_BASE)
            }
            (Topic::Permanent, FrameKind::Cast)
                if matches!(pc, cast::stage::COSTS | cast::stage::TOTAL) =>
            {
                Some(OBJECT_BASE)
            }
            (Topic::Permanent, FrameKind::DeclareAttackers) if pc == attack::pc::ENLIST => {
                Some(OBJECT_BASE)
            }
            (Topic::StateBased, FrameKind::Sba)
                if sba_choice == gx_view::sba_cand::obj::LEGEND as u8 =>
            {
                Some(OBJECT_BASE)
            }
            _ => None,
        }
    }

    /// One listed action, decoded.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Action {
        /// Pass priority.
        Pass,
        /// Keep the opening hand.
        Keep,
        /// Take a mulligan.
        Mulligan,
        /// Play the land in `slot` with face `face` up (a special action;
        /// CR 305.1, 712.9).
        PlayLand {
            /// The land.
            slot: u16,
            /// The face it enters with: 0 the main face, 1 a modal card's back.
            face: u8,
            /// Which of the permissions that cover it, and differ, is used: 0 the first (CR 601.3).
            permit: u8,
        },
        /// Turn the face-down permanent in `slot` face up by paying its mana
        /// cost (a special action; CR 116.2b, 701.40b, 701.58b, 708.7).
        TurnFaceUp {
            /// The face-down permanent.
            slot: u16,
        },
        /// Exile the card with suspend in `slot` from hand with its time
        /// counters (a special action; CR 116.2f, 702.62a).
        Suspend {
            /// The card.
            slot: u16,
        },
        /// Pay {2} and exile the card with foretell in `slot` from hand face
        /// down (a special action; CR 116.2h, 702.143a).
        Foretell {
            /// The card.
            slot: u16,
        },
        /// Pay the plot cost and exile the card with plot in `slot` from hand
        /// face up (a special action; CR 116.2k, 702.170a).
        Plot {
            /// The card.
            slot: u16,
        },
        /// Pay for the end of an effect on the object in `slot` (a special action;
        /// CR 116.2c, 611.2a).
        EndEffect {
            /// The object.
            slot: u16,
        },
        /// Activate mana ability `ability` of `slot`.
        Mana {
            /// The source.
            slot: u16,
            /// The ability's index.
            ability: u8,
        },
        /// Cast the card in `slot` as face `face` in cast-as mode `mode`
        /// (CR 601.2a; 11 "Choosing a face").
        Cast {
            /// The card.
            slot: u16,
            /// The face cast (0 for a card with one face).
            face: u8,
            /// The cast-as mode (`gx_state` `cast_as`; 0 normal).
            mode: u8,
        },
        /// Activate ability `ability` of `slot`.
        Activate {
            /// The source.
            slot: u16,
            /// The ability's index.
            ability: u8,
        },
        /// Answer `n` to a `Choose` decision; for a target, [`target`] names it.
        Choose {
            /// The option.
            n: u32,
        },
        /// Put the pending trigger in row `row` next.
        Order {
            /// The row.
            row: u32,
        },
        /// Declare `slot` attacking `target`.
        Attack {
            /// The attacker.
            slot: u16,
            /// The seat or permanent attacked.
            target: Ref,
        },
        /// Declare `slot` blocking the attacker in combat row `attacker_row`.
        Block {
            /// The blocker.
            slot: u16,
            /// The attacker's row.
            attacker_row: u32,
        },
        /// Finish a declaration, or pay now in a mana window.
        Done,
        /// Abandon a cast its mana window can never pay (CR 601.2h, 734.1;
        /// `DONE` with operand [`crate::control::cast::ABANDON`]).
        Abandon,
        /// A class this build does not list.
        Other,
    }

    /// Decodes action code `code`.
    pub fn decode(code: u32) -> Action {
        let arg = arg_of(code);
        match class_of(code) {
            class::PASS => Action::Pass,
            class::KEEP => Action::Keep,
            class::MULLIGAN => Action::Mulligan,
            class::SPECIAL => {
                let (slot, act) = crate::control::land::split(arg);
                match act as u32 {
                    crate::control::land::action::PLAY_LAND
                    | crate::control::land::action::PLAY_BACK => Action::PlayLand {
                        slot,
                        face: act,
                        permit: 0,
                    },
                    // The same play with another use of a permission.
                    0x40..=0x7F => {
                        let (face, k) = crate::control::land::face_and_use(act);
                        // Engine point (CR 601.3): wrong, the plays of one land are told as one.
                        let k = if gx_state::mutant::on("land-permissions-told-as-one") {
                            0
                        } else {
                            k
                        };
                        Action::PlayLand {
                            slot,
                            face,
                            permit: k as u8,
                        }
                    }
                    crate::control::land::action::TURN_FACE_UP => Action::TurnFaceUp { slot },
                    crate::control::land::action::SUSPEND => Action::Suspend { slot },
                    crate::control::land::action::FORETELL => Action::Foretell { slot },
                    // For its own plot cost, or the one a rule gives it: the byte tells them apart.
                    crate::control::land::action::PLOT
                    | crate::control::land::action::GIVEN_PLOT => Action::Plot { slot },
                    crate::control::land::action::END_EFFECT => Action::EndEffect { slot },
                    _ => Action::Other,
                }
            }
            class::CAST => {
                let (slot, face, mode) = crate::control::cast::split(arg);
                Action::Cast { slot, face, mode }
            }
            class::MANA | class::ACTIVATE => {
                let (slot, ability) = crate::control::activate::split(arg);
                if class_of(code) == class::MANA {
                    Action::Mana { slot, ability }
                } else {
                    Action::Activate { slot, ability }
                }
            }
            class::CHOOSE => Action::Choose { n: arg },
            class::ORDER => Action::Order { row: arg },
            class::ATTACK => {
                let (slot, t) = crate::control::combat::split(arg);
                Action::Attack {
                    slot,
                    target: target(t),
                }
            }
            class::BLOCK => {
                let (slot, attacker_row) = crate::control::combat::split(arg);
                Action::Block { slot, attacker_row }
            }
            class::DONE if arg == crate::control::cast::ABANDON => Action::Abandon,
            class::DONE => Action::Done,
            _ => Action::Other,
        }
    }
}

/// An action code from a class and a 24-bit operand.
pub const fn code(class: u8, arg: u32) -> u32 {
    (class as u32) << 24 | (arg & 0x00ff_ffff)
}

/// The class of an action code.
pub const fn class_of(code: u32) -> u8 {
    (code >> 24) as u8
}

/// The operand of an action code.
pub const fn arg_of(code: u32) -> u32 {
    code & 0x00ff_ffff
}

/// Codes the `Scratch` legal list holds (01 ledger, 14).
pub const LIST: usize = 1024;

/// What a list tag names (W3-13, W5-3): the store key ([`store_addr`]: the
/// address folded with the header's generator and timestamp), the decision's
/// `CONTROL` generation, the posing frame, the seat and the decision kind.
/// With the count these fill the 16-byte tag, so a list cached for one
/// decision is not read for another decision of another state that reached
/// the same buffer at the same generation (a search sibling), unless that
/// decision has the same frame, seat, kind and count. A caller that copies a
/// different state into a store in place still clears the tag (04 "Flow").
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Id {
    /// The store key ([`store_addr`]).
    pub addr: u64,
    /// The decision's `CONTROL` generation.
    pub generation: u32,
    /// The posing frame's offset.
    pub frame: u16,
    /// Whose decision it is.
    pub seat: u8,
    /// The decision kind.
    pub kind: u8,
}

impl Id {
    fn bytes(self, count: u16) -> [u8; 16] {
        // User-space addresses fit 48 bits; seat and kind take the top 16.
        let a = self.addr ^ ((self.seat as u64) << 56 | (self.kind as u64) << 48);
        let mut t = [0u8; 16];
        let (head, tail) = t.split_at_mut(8);
        head.copy_from_slice(&a.to_le_bytes());
        let (g, rest) = tail.split_at_mut(4);
        g.copy_from_slice(&self.generation.to_le_bytes());
        let (c, f) = rest.split_at_mut(2);
        c.copy_from_slice(&count.wrapping_add(1).to_le_bytes());
        f.copy_from_slice(&self.frame.to_le_bytes());
        t
    }
}

/// The store key, the first part of the list tag (04 "Flow"): the store's
/// address folded with a digest of the header's generator state and next
/// timestamp. A state copied into the buffer from another game, or from a
/// branch that drew or stamped differently, carries other header bytes and
/// misses (W5-3). Cost: the generator's four words and the timestamp, one
/// multiply each, per pose and per `apply` (a byte-wise digest of the same
/// 36 bytes cost about 700 instructions a decision, 6% of a transition).
pub fn store_addr<G: gx_view::derive::Source>(g: &G) -> u64 {
    let f = g.facts();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ u64::from(f.next_ts);
    for w in f.rng.as_chunks::<8>().0 {
        h = (h ^ u64::from_le_bytes(*w)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        h ^= h >> 29;
    }
    // Seat and kind take the top 16 bits of the key (`Id::bytes`).
    let addr = core::ptr::from_ref(g).cast::<u8>().addr() as u64;
    addr ^ (h & 0x0000_ffff_ffff_ffff) ^ (h >> 48)
}

/// Tags the list for decision `id` with `count` codes (count + 1 is stored,
/// so an all-zero tag never matches). A count over the list's `cap` keeps no
/// list.
pub fn set_tag(tag: &mut [u8; 16], id: Id, count: u16, cap: usize) {
    if count as usize > cap || count == u16::MAX {
        clear_tag(tag);
        return;
    }
    *tag = id.bytes(count);
}

/// Whether the list is the list of decision `id` with `count` codes.
pub fn hit(tag: &[u8; 16], id: Id, count: u16) -> bool {
    count != u16::MAX && *tag != [0; 16] && *tag == id.bytes(count)
}

/// The last eight bytes of the tag of a list its handler made before the
/// decision is posed: no [`Id`] has them (a frame at the last offset, the
/// highest generation and the largest count at once), the first four hold
/// the count.
const LISTED: [u8; 8] = [0xFF; 8];

/// Tells `control::pose` that `env.legal` holds the list of the decision the
/// handler returns next, `n` codes long. Last thing before `Flow::Decide`:
/// whatever can fail runs before it, or the marker would meet the next
/// decision of another frame.
pub(crate) fn keep_listed(tag: &mut [u8; 16], n: u32) {
    *tag = [0xFF; 16];
    if let Some(x) = tag.first_chunk_mut::<4>() {
        *x = n.to_le_bytes();
    }
}

/// Takes what [`keep_listed`] left: the count, and the tag is forgotten.
#[inline]
pub(crate) fn take_listed(tag: &mut [u8; 16]) -> Option<u32> {
    if tag.last_chunk::<8>() != Some(&LISTED) {
        return None;
    }
    let n = tag.first_chunk::<4>().map_or(0, |x| u32::from_le_bytes(*x));
    clear_tag(tag);
    Some(n)
}

/// Forgets the list (the decision it served was answered).
pub fn clear_tag(tag: &mut [u8; 16]) {
    *tag = [0; 16];
}

/// The posed decision `d`'s legal list, when the caller's `Scratch` still
/// holds it: `step` fills it once when it poses `d` (04 "Flow"), so a policy
/// or a search reads the codes here instead of listing them a second time.
/// `None` when the list did not fit or is not `d`'s (another store or
/// decision, a fork, a rollback): then [`enumerate`] or [`nth`] lists it. A
/// slice of the caller's own buffer; nothing is copied or allocated.
#[inline(always)]
pub fn posed<'x, X: crate::control::CoreScratch + ?Sized, G: gx_view::derive::Source>(
    scratch: &'x X,
    g: &G,
    d: &crate::control::Decision,
) -> Option<&'x [u32]> {
    let (list, tag) = scratch.legal_list();
    let id = Id {
        addr: store_addr(g),
        generation: d.tag,
        frame: d.frame,
        seat: d.seat,
        kind: d.kind as u8,
    };
    if hit(tag, id, d.count) {
        list.get(..d.count as usize)
    } else {
        None
    }
}

/// Gives a `Scratch`'s `list` the legal list `codes` of the posed decision `d`, as if
/// `step` had just posed it: for a caller that listed `d` itself (or copied the
/// state it was listed in) and so knows the list, so `apply` reads its code
/// there instead of listing again. `codes` must be `d`'s whole list in this
/// state. A list over the buffer is not kept.
pub fn keep<G: gx_view::derive::Source>(
    (list, tag): (&mut [u32], &mut [u8; 16]),
    g: &G,
    d: &crate::control::Decision,
    codes: &[u32],
) {
    clear_tag(tag);
    let cap = list.len();
    let Some(kept) = list.get_mut(..codes.len()) else {
        return;
    };
    if codes.len() != usize::from(d.count) {
        return;
    }
    kept.copy_from_slice(codes);
    let id = Id {
        addr: store_addr(g),
        generation: d.tag,
        frame: d.frame,
        seat: d.seat,
        kind: d.kind as u8,
    };
    set_tag(tag, id, d.count, cap);
}

/// Where an enumerator puts its codes.
pub struct Sink<'a> {
    out: &'a mut [u32],
    want: u32,
    pub(crate) n: u32,
    pub(crate) last: Option<u32>,
    pub(crate) found: Option<u32>,
    pub(crate) disorder: u32,
}

impl<'a> Sink<'a> {
    /// A sink that keeps every code (up to `out.len()`) and counts them all.
    pub fn all(out: &'a mut [u32]) -> Self {
        Self {
            out,
            want: u32::MAX,
            n: 0,
            last: None,
            found: None,
            disorder: 0,
        }
    }

    /// A sink that keeps the first `out.len()` codes and stops at the last of
    /// them: whether a list holds more than `out.len() - 1` codes, read
    /// without listing the rest.
    pub fn head(out: &'a mut [u32]) -> Self {
        let want = (out.len() as u32).saturating_sub(1);
        Self {
            out,
            want,
            n: 0,
            last: None,
            found: None,
            disorder: 0,
        }
    }

    /// A sink that keeps nothing and stops at entry `i`.
    pub fn nth(i: u32) -> Sink<'static> {
        Sink {
            out: &mut [],
            want: i,
            n: 0,
            last: None,
            found: None,
            disorder: 0,
        }
    }

    /// Adds the next code; `false` means stop enumerating.
    pub fn push(&mut self, code: u32) -> bool {
        if self.last.is_some_and(|l| code <= l) {
            self.disorder += 1;
        }
        self.last = Some(code);
        if let Some(o) = self.out.get_mut(self.n as usize) {
            *o = code;
        }
        if self.n == self.want {
            self.found = Some(code);
            self.n += 1;
            return false;
        }
        self.n += 1;
        true
    }

    /// Adds the ascending run `base..base + len`, as `len` calls of
    /// [`push`](Self::push) would, in O(1) besides the codes the buffer
    /// keeps; `false` means stop enumerating. For an operand range whose
    /// codes are contiguous (a `Choose NAME` list is tens of thousands).
    pub fn push_range(&mut self, base: u32, len: u32) -> bool {
        if len == 0 {
            return true;
        }
        let last = base.saturating_add(len - 1);
        if self.last.is_some_and(|l| base <= l) {
            self.disorder += 1;
        }
        self.last = Some(last);
        let room = self.out.len().saturating_sub(self.n as usize);
        for (k, o) in self
            .out
            .iter_mut()
            .skip(self.n as usize)
            .take(room.min(len as usize))
            .enumerate()
        {
            *o = base + k as u32;
        }
        if self.want >= self.n && self.want - self.n < len {
            self.found = Some(base + (self.want - self.n));
            self.n = self.want + 1;
            return false;
        }
        self.n += len;
        true
    }

    /// Codes seen.
    pub fn count(&self) -> u32 {
        self.n
    }

    /// The code at the wanted index, once seen.
    pub fn found(&self) -> Option<u32> {
        self.found
    }

    /// Codes that broke canonical order (an enumerator bug).
    pub fn disorder(&self) -> u32 {
        self.disorder
    }

    /// Whether a bounded sink (`nth` or `head`) already hit its target index.
    #[inline]
    pub(crate) fn stopped(&self) -> bool {
        self.found.is_some()
    }

    /// Where the list stands, for [`Self::back`].
    pub(crate) fn mark(&self) -> (u32, Option<u32>, u32) {
        (self.n, self.last, self.disorder)
    }

    /// Takes back every code since `mark`, taken when the sink had not stopped.
    pub(crate) fn back(&mut self, mark: (u32, Option<u32>, u32)) {
        (self.n, self.last, self.disorder) = mark;
        self.found = None;
    }

    /// The slice of codes written from index `start` to `self.n`, when this
    /// sink captures every code (`Sink::all`) and fit all of them in `out`.
    #[inline]
    pub(crate) fn kept_since(&self, start: u32) -> Option<&[u32]> {
        if self.want != u32::MAX || (self.n as usize) > self.out.len() {
            return None;
        }
        self.out.get(start as usize..self.n as usize)
    }
}

/// Codes an enumerator has produced ahead of another's, held to merge into
/// the other's by operand so the list stays in canonical order: a second
/// walk (a zone other than the first's) is run into a `Held`, and the first
/// walk [`flush`](Self::flush)es the held codes below each of its own.
pub struct Held {
    buf: [u32; 32],
    n: usize,
    at: usize,
}

impl Held {
    /// Nothing held.
    pub const fn new() -> Self {
        Self {
            buf: [0; 32],
            n: 0,
            at: 0,
        }
    }

    /// Whether no codes are held.
    #[inline(always)]
    pub const fn is_empty(&self) -> bool {
        self.n == 0
    }

    /// Runs `walk` into the hold; false when it made more codes than fit
    /// (nothing is then held, and the caller lists the plain way).
    pub fn fill(&mut self, walk: impl FnOnce(&mut Sink)) -> bool {
        let mut s = Sink::all(&mut self.buf);
        walk(&mut s);
        self.n = s.count() as usize;
        self.n <= self.buf.len()
    }

    /// Holds `code` in its sorted place; false when the hold is full.
    pub fn insert(&mut self, code: u32) -> bool {
        let at = self
            .buf
            .iter()
            .take(self.n)
            .take_while(|&&c| c < code)
            .count();
        let Some(tail) = self.buf.get_mut(at..=self.n) else {
            return false;
        };
        tail.rotate_right(1);
        if let Some(first) = tail.first_mut() {
            *first = code;
        }
        self.n += 1;
        true
    }

    /// Pushes every held code below `limit` to `sink`; false when it stops.
    pub fn flush(&mut self, limit: u32, sink: &mut Sink) -> bool {
        while let Some(&c) = self
            .buf
            .get(self.at)
            .filter(|&&c| self.at < self.n && c < limit)
        {
            self.at += 1;
            if !sink.push(c) {
                return false;
            }
        }
        true
    }
}

impl Default for Held {
    fn default() -> Self {
        Self::new()
    }
}

/// Runs the posing frame's enumerator over the whole context, propagating
/// view-pool capacity stalls to `step` and `apply`.
#[inline]
pub(crate) fn try_enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    posing: FrameRef,
    kind: DecisionKind,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let before = cfg!(debug_assertions).then(|| crate::control::control_generation(cx.d));
    match posing.kind {
        FrameKind::Game => game::enumerate(cx, posing, kind, sink),
        FrameKind::Priority => priority::enumerate(cx, posing, kind, sink)?,
        FrameKind::Resolve => crate::control::resolve::enumerate(cx, posing, kind, sink),
        FrameKind::Choose => choose::enumerate(cx, posing, kind, sink)?,
        FrameKind::Replace => replace::enumerate(cx, posing, kind, sink)?,
        FrameKind::Sba => crate::control::sba::enumerate(cx, posing, kind, sink)?,
        FrameKind::TriggerOrder => crate::control::trigger::enumerate(cx, posing, kind, sink)?,
        FrameKind::Cast => crate::control::cast::run::enumerate(cx, posing, kind, sink)?,
        FrameKind::Activate => crate::control::activate::enumerate(cx, posing, kind, sink)?,
        FrameKind::DeclareAttackers => {
            crate::control::combat::attack::enumerate(cx, posing, kind, sink)?;
        }
        FrameKind::DeclareBlockers => {
            crate::control::combat::block::enumerate(cx, posing, kind, sink)?;
        }
        _ => {}
    }
    // A listing writes nothing: the posed tag is this generation (04 apply).
    debug_assert_eq!(
        before,
        Some(crate::control::control_generation(cx.d)),
        "a listing wrote: {kind:?}"
    );
    Ok(())
}

/// Runs the posing frame's enumerator over the whole context: the store,
/// `derived` (views pulled through `cx.pull`) and the env (W3-1). Frame
/// kinds with no enumerator yet enumerate nothing.
pub fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    posing: FrameRef,
    kind: DecisionKind,
    sink: &mut Sink,
) {
    let _ = try_enumerate(cx, posing, kind, sink);
}

/// [`fill`] propagating view-pool capacity stalls to `control::pose`.
#[inline]
pub(crate) fn try_fill<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    posing: FrameRef,
    kind: DecisionKind,
) -> Result<u32, StepError> {
    let out = core::mem::take(&mut cx.env.legal);
    let mut s = Sink::all(out);
    let res = try_enumerate(cx, posing, kind, &mut s);
    let n = s.count();
    cx.env.legal = s.out;
    res.map(|()| n)
}

/// Fills `cx.env.legal` by `list` for a handler that has to know whether its
/// list is empty before it asks, so the list is made once; returns the count.
/// The handler calls [`keep_listed`] right before it returns `Decide`.
pub(crate) fn listed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    list: impl FnOnce(&mut Ctx<'_, '_, J, L, G, C>, &mut Sink) -> Result<(), StepError>,
) -> Result<u32, StepError> {
    clear_tag(cx.env.legal_tag);
    let out = core::mem::take(&mut cx.env.legal);
    let mut s = Sink::all(out);
    let res = list(cx, &mut s);
    let n = s.count();
    cx.env.legal = s.out;
    res.map(|()| n)
}

/// Enumerates the whole list into `cx.env.legal` (as much as fits) and
/// returns the count (04 "Algorithms": `legal::fill`).
pub fn fill<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    posing: FrameRef,
    kind: DecisionKind,
) -> u32 {
    try_fill(cx, posing, kind).unwrap_or(0)
}

/// [`nth`] propagating view-pool capacity stalls to `control::answer`.
pub(crate) fn try_nth<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    posing: FrameRef,
    kind: DecisionKind,
    i: u32,
) -> Result<Option<u32>, StepError> {
    let mut s = Sink::nth(i);
    try_enumerate(cx, posing, kind, &mut s)?;
    Ok(s.found())
}

/// Rebuilds entry `i` of the list (04: `legal::nth`): one enumeration up to `i`.
pub fn nth<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    posing: FrameRef,
    kind: DecisionKind,
    i: u32,
) -> Option<u32> {
    try_nth(cx, posing, kind, i).ok().flatten()
}

/// Enumerates the whole list and returns (count, disorder): for tests and
/// `verify`, which re-enumerates at every `apply` (04 "Invariants").
pub fn check<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    posing: FrameRef,
    kind: DecisionKind,
) -> (u32, u32) {
    let mut s = Sink::all(&mut []);
    enumerate(cx, posing, kind, &mut s);
    (s.count(), s.disorder())
}
