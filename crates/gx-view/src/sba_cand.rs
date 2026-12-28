//! `gx-view::sba_cand`: objects and seats that may need a state-based action.
//!
//! Design: [09-sba.md](../../../docs/hld/09-sba.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! The region is 09's part table in order (01 ledger row `sba_cand`):
//! the u32 summary word, 24 object slot sets of S bits, 6 seat masks of one
//! byte, then S/8 legend groups of 4 bytes, then the u32 control-follow stamp
//! ([`follow_seen`]; 06 "Control follow"). All little-endian bytes.
//!
//! Built: the seat SBA checks (CR 704.5a, 704.5b, 704.5c, 704.6c, whose threshold is the
//! format row's) and the object SBA checks of [`obj`] that [`OBJ_BUILT`] lists (704.5d,
//! 704.5f, 704.5g, 704.5h, 704.5i, 704.5j with its legend groups, 704.5m, 704.5n, 704.5p,
//! 704.5q, 704.5k with its world rebuild), read over `chars` and the store. Seats are re-tested per dirty seat; the object
//! checks re-test only the slots the dirty summary or the `chars` moves name (09
//! "Incremental behaviour"). Not built: 704.6a, 704.6b (no team formats), other objects'.

use crate::act_sets::{self, ActSets};
use crate::chars;
use crate::derive::{DeriveError, Facts, Program, Refresh, View, ViewId, seat_bit};
use gx_state::event::facet::{self, FacetSet};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::{self, status};

pub mod attach;
pub mod battle;
mod dungeon;
pub mod follow_seen;
mod read;
pub mod role;
pub mod saga;
mod seat;
pub use battle::is_siege;
use read::read_summary;
pub use read::{SbaCand, pull, seat_summary_mask};
pub use role::is_role;
use seat::seat_masks;
pub use seat::{
    POISON_LOSS, SEAT_INPUTS, SeatCheck, SeatSets, commander_threshold, recompute, seat_bits,
};

/// Object SBA checks (09 "Data"), in 09's order; summary bits 0 to 22.
pub const OBJ_CHECKS: usize = 24;
/// Seat SBA checks (09 "Data"); summary bits 23 to 28.
pub const SEAT_CHECKS: usize = 6;
/// Mark beside the summary's bits: the program has a ban ([`gx_prog::rare::CAST_BAN`]) and an Aura for a
/// player ([`gx_prog::side::PLAYER_AURA`]), so an Aura may be a candidate that these sets can't show
/// ([`SbaCand::has_bans`]).
pub(crate) const BANS: u32 = 1 << 31;
const _: () = assert!(OBJ_CHECKS + SEAT_CHECKS <= 31);

/// Byte offsets of the parts, from the region's length (09 part table).
#[derive(Clone, Copy)]
struct Layout {
    set_bytes: usize,
}

impl Layout {
    /// From the region length `4 + 24 x S/8 + 6 + 4 x S/8 + 4` (01 ledger):
    /// the stamp's 4 bytes are the only ones the S/8 scale does not reach.
    const fn of(len: usize) -> Option<Self> {
        if len < 14 || !(len - 14).is_multiple_of(28) {
            return None;
        }
        Some(Self {
            set_bytes: (len - 14) / 28,
        })
    }
    const fn obj(self, check: usize) -> usize {
        4 + check * self.set_bytes
    }
    const fn seat(self, check: usize) -> usize {
        4 + OBJ_CHECKS * self.set_bytes + check
    }
    /// Where the control-follow stamp starts: after the legend groups.
    const fn follow_seen(self) -> usize {
        4 + OBJ_CHECKS * self.set_bytes + SEAT_CHECKS + 4 * self.set_bytes
    }
}

const _: () = {
    assert!(match Layout::of(gx_state::store::n2::SBA_CAND) {
        Some(l) => l.set_bytes == gx_state::store::n2::S / 8,
        None => false,
    });
    assert!(Layout::of(gx_state::store::n4::SBA_CAND).is_some());
    assert!(Layout::of(gx_state::store::n8::SBA_CAND).is_some());
    assert!(match Layout::of(gx_state::store::n4::SBA_CAND) {
        Some(l) => l.set_bytes == gx_state::store::n4::S / 8,
        None => false,
    });
    assert!(match Layout::of(gx_state::store::n8::SBA_CAND) {
        Some(l) => l.set_bytes == gx_state::store::n8::S / 8,
        None => false,
    });
};

/// Object SBA check indexes: the slot set and summary bit of each, in 09's
/// order ("Data": 704.5d first, 704.6e and 704.6f sharing the last).
pub mod obj;

/// The object checks built today, a bit per [`obj`] index.
pub const OBJ_BUILT: u32 = 1 << obj::TOKEN_GONE
    | 1 << obj::COPY_GONE
    | 1 << obj::TOUGHNESS
    | 1 << obj::LETHAL
    | 1 << obj::DEATHTOUCH
    | 1 << obj::DEATHTOUCH_SEEN
    | 1 << obj::LOYALTY
    | 1 << obj::DEFENSE
    | 1 << obj::SIEGE_DEFENSE
    | 1 << obj::LEGEND
    | 1 << obj::WORLD
    | 1 << obj::AURA
    | 1 << obj::EQUIPMENT
    | 1 << obj::UNATTACHABLE
    | 1 << obj::COUNTERS
    | 1 << obj::PROTECTOR_NONE
    | 1 << obj::PROTECTOR_ILLEGAL
    | 1 << obj::ROLE
    | 1 << obj::SAGA_FINAL
    | 1 << obj::DUNGEON_DONE
    | 1 << obj::START_ENGINES
    | 1 << obj::COMMANDER_RETURN;

/// Object counter kinds the checks read. The program owns counter kinds and
/// has no table yet, so these ids are provisional (handoff, doc conflicts).
pub mod counter;
pub use counter::{counters_in, counters_of, counters_total, filter_count};

/// Card-type bits of `chars::types` (02-signature order).
pub mod ty;

/// Slot facets the object checks read (09 "Read-sets and write-sets"); the
/// `chars` fields come through the view dependency.
pub const SLOT_INPUTS: FacetSet = facet::ZONE
    | facet::INCARNATION
    | facet::CHARS_BASE
    | facet::DAMAGE
    | facet::DEATHTOUCHED
    | facet::COUNTERS
    | facet::CONTROLLER
    | facet::PHASING
    | facet::ATTACH
    | facet::TIMESTAMP
    | facet::DESIGNATION;

/// The supertype byte of a `chars` entry (02-signature).
pub fn supertypes(e: &gx_state::store::d06_layers::ChEntry) -> u8 {
    (u128::from_le_bytes(e.signature) >> chars::sig::SUPER) as u8
}

/// Whether slot `si` is a permanent the checks see (CR 110.1, 702.26b).
fn on_battlefield(f: &Facts<'_>, s: &Slot) -> bool {
    s.zone == zone::battlefield(f.n) && s.status & status::PHASED_OUT == 0
}

/// The slots on the battlefield, as a set in slot order: every permanent a
/// group check can see (CR 110.1), read from the zone's own list. A check that
/// looks at all permanents goes over these, never over the libraries.
#[derive(Clone, Copy)]
struct Field([u64; FIELD_WORDS]);

/// Words of [`Field`] at the largest layout.
const FIELD_WORDS: usize = gx_state::store::n8::S.div_ceil(64);

impl Field {
    fn of(f: &Facts<'_>) -> Field {
        let mut set = [0u64; FIELD_WORDS];
        for &si in zone::segment(f.order, f.zones, f.index, zone::battlefield(f.n)) {
            if let Some(w) = set.get_mut(usize::from(si) / 64) {
                *w |= 1 << (si % 64);
            }
        }
        Field(set)
    }

    /// The slots, ascending.
    fn slots(&self) -> impl Iterator<Item = usize> + '_ {
        let (mut live, mut at, mut rest) = (0u64, 0usize, self.0.as_slice());
        core::iter::from_fn(move || {
            while live == 0 {
                let (&w, tail) = rest.split_first()?;
                (live, rest) = (w, tail);
                at += 64;
            }
            let si = at - 64 + live.trailing_zeros() as usize;
            live &= live - 1;
            Some(si)
        })
    }
}

/// Engine point `copy-ceases-only-in-graveyard` (CR 707.10a), cold: wrong, a
/// copy off the stack and the battlefield ceases only in a graveyard, and stays
/// in any other zone. Engine point `copy-stays-in-graveyard` (CR 704.5e):
/// wrong, a copy in a graveyard stays there. Debug builds only.
#[inline(always)]
fn copy_ceases_in(n: usize, z: u8) -> bool {
    let yard = || (0..n).any(|i| z == zone::graveyard(i));
    if gx_state::mutant::on("copy-stays-in-graveyard") && yard() {
        return false;
    }
    !gx_state::mutant::on("copy-ceases-only-in-graveyard") || yard()
}

/// Object checks for a slot off the battlefield (or phased out): no `chars` decode.
#[inline]
fn obj_bits_off_bf(f: &Facts<'_>, prog: &dyn Program, s: &Slot) -> u32 {
    // Engine point (CR 704.5d): a token outside the battlefield stays.
    let gone = s.status & status::TOKEN != 0
        && s.zone != zone::battlefield(f.n)
        && !gx_state::mutant::on("token-outside-battlefield-stays");
    // CR 704.5e, 707.10a: a copy (not a token) off the stack and the
    // battlefield; one status test already loaded.
    let copy = !gone
        && s.status & status::COPY != 0
        && s.zone != zone::stack(f.n)
        && s.zone != zone::battlefield(f.n)
        && copy_ceases_in(f.n, s.zone);
    let done = if s.zone == zone::command(f.n) {
        dungeon::bit(f, prog, s)
    } else {
        0
    };
    u32::from(gone) << obj::TOKEN_GONE | u32::from(copy) << obj::COPY_GONE | done
}

/// Creature SBA bits (CR 704.5f, 704.5g, 704.5h) for a battlefield creature.
#[inline]
fn creature_bits(s: &Slot, e: &gx_state::store::d06_layers::ChEntry) -> u32 {
    // CR 702.12b: lethal and deathtouch damage destroy, which an
    // indestructible permanent ignores; 0 toughness is no destroy (704.5f).
    let t = e.toughness;
    let mut b = 0u32;
    if t <= 0 {
        // Engine point (CR 704.5f): a creature of toughness 0 stays.
        if !gx_state::mutant::on("zero-toughness-stays") {
            b |= 1 << obj::TOUGHNESS;
        }
    } else if i32::from(s.damage) >= lethal_line(e.power, t)
        && (!chars::has(e, chars::kw::INDESTRUCTIBLE) || overkill_point(s.damage, t))
        // Engine point (CR 704.5g): lethal damage destroys nothing.
        && !gx_state::mutant::on("lethal-damage-unread")
    {
        b |= 1 << obj::LETHAL;
    }
    // CR 704.5h: the mark is read by this check, destroyed or not.
    if s.status & status::DEATHTOUCHED != 0 {
        b |= 1 << obj::DEATHTOUCH_SEEN;
        // Engine point (CR 704.5h): a deathtouch mark destroys nothing.
        if t > 0
            && !chars::has(e, chars::kw::INDESTRUCTIBLE)
            && !gx_state::mutant::on("deathtouch-mark-unread")
        {
            b |= 1 << obj::DEATHTOUCH;
        }
    }
    b
}

/// Program-level SBA feature flags hoisted once per refresh so per-slot checks
/// pay no indirect vtable calls for absent mechanics.
#[derive(Clone, Copy)]
struct ProgFlags {
    has_counter_limits: bool,
    has_sagas: bool,
    has_roles: bool,
    has_start_engines: bool,
    /// Some player may have protection from an Aura on them ([`BANS`]).
    has_bans: bool,
}

impl ProgFlags {
    #[inline]
    fn of(prog: &dyn Program) -> Self {
        Self {
            has_counter_limits: prog.has_counter_limits(),
            has_sagas: prog.has_sagas(),
            has_roles: prog.role_subtype() != 0,
            has_start_engines: prog.has_start_engines(),
            has_bans: prog.rare() & gx_prog::rare::CAST_BAN != 0
                && prog.side_flags() & gx_prog::side::flag(gx_prog::side::PLAYER_AURA) != 0
                // Engine point (CR 702.16c): wrong, no card enchants a player.
                && !gx_state::mutant::on("player-aura-flag-off"),
        }
    }
}

/// Counter and saga/attachment/role/engines checks for a battlefield permanent.
#[inline]
fn obj_bits_extra(
    f: &Facts<'_>,
    v: &View<'_>,
    prog: &dyn Program,
    flags: ProgFlags,
    (si, s, types, has_counters): (usize, &Slot, u16, bool),
    e: &gx_state::store::d06_layers::ChEntry,
) -> u32 {
    let mut b = 0u32;
    // Engine point (CR 704.5q): +1/+1 and -1/-1 counters stay side by side.
    if has_counters
        && counters_of(f, s, counter::PLUS_ONE) > 0
        && counters_of(f, s, counter::MINUS_ONE) > 0
        && !gx_state::mutant::on("opposed-counters-stay")
    {
        b |= 1 << obj::COUNTERS;
    }
    // CR 704.5r: more counters of a kind than the card states it may carry.
    if flags.has_counter_limits
        && counter::over_limit(prog, v, (s, si), e, |k| counters_of(f, s, k)).is_some()
    {
        b |= 1 << obj::COUNTERS;
    }
    if flags.has_sagas && types & ty::ENCHANTMENT != 0 {
        b |= saga::bit(f, v, prog, s, si, e);
    }
    let attached = s.attached != ObjRef::NONE.to_u32();
    if attached || types & ty::ENCHANTMENT != 0 {
        b |= attach::bits(f, v, prog, si, e);
    }
    if flags.has_roles && attached {
        b |= role::bits(f, v, prog, si, s, e);
    }
    if flags.has_start_engines {
        b |= seat::start_engines_bit(f, v, prog, s, si, e);
    }
    b
}

/// Object checks for a phased-in battlefield permanent with an already-decoded
/// `ChEntry` (09 "Refresh": pure function of the store and `chars`).
#[inline]
fn obj_bits_bf(
    f: &Facts<'_>,
    v: &View<'_>,
    prog: &dyn Program,
    flags: ProgFlags,
    (si, s): (usize, &Slot),
    e: &gx_state::store::d06_layers::ChEntry,
) -> u32 {
    let types = chars::types(e);
    let mut b = 0u32;
    // CR 110.4c: a permanent that loses all its permanent types stays a
    // permanent; engine point puts it into its owner's graveyard instead.
    if gx_state::mutant::on("typeless-permanent-leaves") && types & ty::PERMANENT == 0 {
        b |= 1 << obj::TOUGHNESS;
    }
    if types & ty::CREATURE != 0 {
        b |= creature_bits(s, e);
    }
    let has_counters = (s.counters_0 | s.counters_1 | s.counters_2) != 0
        || usize::from(s.spill) < f.counter_spill.len();
    if types & ty::PLANESWALKER != 0 && (!has_counters || counters_of(f, s, counter::LOYALTY) == 0)
    {
        b |= 1 << obj::LOYALTY;
    }
    if types & ty::BATTLE != 0 {
        b |= battle::defense_bit(f, prog, s, e) | battle::protector_bits(f, prog, s, e);
    } else if battle::kept_protector_checked(s) {
        b |= battle::protector_bits(f, prog, s, e);
    }
    b | obj_bits_extra(f, v, prog, flags, (si, s, types, has_counters), e)
}

/// The object checks other than 704.5j that slot `si` meets now, a bit per
/// [`obj`] index (09 "Refresh": a pure function of the store and `chars`).
pub fn obj_bits(f: &Facts<'_>, v: &View<'_>, prog: &dyn Program, si: usize) -> u32 {
    obj_bits_flags(f, v, prog, ProgFlags::of(prog), si)
}

#[inline]
fn obj_bits_flags(
    f: &Facts<'_>,
    v: &View<'_>,
    prog: &dyn Program,
    flags: ProgFlags,
    si: usize,
) -> u32 {
    let Some(s) = f.slots.get(si) else {
        return 0;
    };
    if s.zone == zone::NONE {
        return 0;
    }
    if !on_battlefield(f, s) {
        return obj_bits_off_bf(f, prog, s);
    }
    let Some(e) = chars::get(v, si) else {
        return 0;
    };
    obj_bits_bf(f, v, prog, flags, (si, s), &e)
}

mod commander;
pub use commander::commander_returns;
use commander::return_set;

mod legend;
#[cfg(debug_assertions)]
#[doc(hidden)]
pub use legend::group_probes;
use legend::*;
pub use legend::{legend_key, same_legend};
mod world;

#[inline]
fn put_bit(set: &mut [u8], i: usize, on: bool) {
    if let Some(b) = set.get_mut(i / 8) {
        if on {
            *b |= 1 << (i % 8);
        } else {
            *b &= !(1 << (i % 8));
        }
    }
}

/// The checks [`obj_bits`] decides, each a slot set a changed slot rewrites.
const PER_SLOT: u32 =
    OBJ_BUILT & !(1 << obj::LEGEND | 1 << obj::WORLD | 1 << obj::COMMANDER_RETURN);

/// Writes slot `si`'s bits of the [`PER_SLOT`] sets that are non-empty in
/// `live` or turned on in `bits`, skipping all-zero sets.
#[inline]
fn put_slot(sc: &mut [u8], lay: Layout, si: usize, bits: u32, live: u32) {
    let mut m = (live | bits) & PER_SLOT;
    while m != 0 {
        let c = m.trailing_zeros() as usize;
        m &= m - 1;
        if let Some(set) = sc.get_mut(lay.obj(c)..lay.obj(c + 1)) {
            put_bit(set, si, bits & (1 << c) != 0);
        }
    }
}

/// The facets the activation sets depend on besides `chars`.
const ACT_INPUTS: FacetSet =
    facet::ZONE | facet::INCARNATION | facet::CHARS_BASE | facet::CONTROLLER | facet::FACE_DOWN;
/// Slot facets that can change a permanent's legend group key (`name`,
/// `controller`, `supertypes`, or battlefield presence) without `chars_moved`.
const LEGEND_INPUTS: FacetSet = facet::ZONE
    | facet::INCARNATION
    | facet::CHARS_BASE
    | facet::CONTROLLER
    | facet::PHASING
    | facet::FACE_DOWN;
/// This view's owed set (gx-state `OWED_READS`).
const OWED: usize = 2;
/// The activation sets and the program that classifies a slot for them
/// ([`act_sets`]), kept beside the object sets by the same re-tests.
struct ActPut<'a, 'p> {
    sets: Option<ActSets<'a>>,
    prog: &'p dyn Program,
    /// Cached `chars::copies(v.ce_orders)` for the refresh.
    copies: bool,
    /// One-entry cache of a `(card, face)` known to have zero printed
    /// activated abilities (avoids repeated vtable calls across duplicate
    /// tokens/creatures in one refresh).
    no_ability: (u16, u8),
    /// A slot passed the activated-ability index space (a capacity stall).
    stall: bool,
}

/// Fast-classifies a phased-in battlefield permanent using its already-decoded
/// `ChEntry` (no second 56-byte decode unless granted abilities or intrinsic
/// basic-land mana require the full `act_sets::try_classify` path).
#[inline]
fn classify_with(
    f: &Facts<'_>,
    v: &View<'_>,
    prog: &dyn Program,
    copies: bool,
    (si, s): (usize, &Slot),
    e: &gx_state::store::d06_layers::ChEntry,
) -> Result<Option<act_sets::Class>, DeriveError> {
    let face = chars::ability_face(prog, copies, s, v.chars, si);
    let mut m = [0u8; 3];
    if let Some((card, f_idx)) = face {
        if let Some((pm, _)) = prog.printed_ability_masks(card, f_idx) {
            m = pm;
        } else {
            for i in 0..act_sets::MAX_ABILITIES {
                let Some(ab) = prog.ability(card, f_idx, i) else {
                    break;
                };
                let bit = 1u8 << i;
                if ab.mana {
                    m[1] |= bit;
                } else {
                    m[0] |= bit;
                }
                if ab.tap {
                    m[2] |= bit;
                }
            }
        }
    }
    let granted = e.granted != 0;
    let has_sub = e.flags & chars::ch_flag::SUBTYPES != 0;
    if m == [0; 3] && !granted && !has_sub {
        return Ok(None);
    }
    let kept = !act_sets::printed_lost(prog, e, face);
    m = m.map(|x| x & kept);
    let basic = if has_sub {
        act_sets::basic_mana_mask(prog, e, face)
    } else {
        0
    };
    if granted || basic != 0 {
        return act_sets::try_classify(f, v, prog, si);
    }
    let [nonmana, mana, _] = m;
    let seat = usize::from(e.controller());
    Ok(
        (nonmana | mana != 0 && seat < f.n).then_some(act_sets::Class {
            seat,
            nonmana_any: nonmana != 0,
            mana_any: mana != 0,
            masks: m,
        }),
    )
}

/// True when a phased-in battlefield permanent with `sf` has zero SBA bits
/// without decoding its full 56-byte `ChEntry`.
#[inline(always)]
fn fast_bf_zero(f: &Facts<'_>, flags: ProgFlags, s: &Slot, sf: chars::SbaFields) -> bool {
    const SPECIAL_TYPES: u16 = ty::PLANESWALKER | ty::BATTLE | ty::ENCHANTMENT;
    !gx_state::mutant::LIVE
        && !flags.has_counter_limits
        && !flags.has_start_engines
        && sf.types & SPECIAL_TYPES == 0
        && s.attached == ObjRef::NONE.to_u32()
        && (s.counters_0 | s.counters_1 | s.counters_2) == 0
        && usize::from(s.spill) >= f.counter_spill.len()
        && !battle::kept_protector_checked(s)
        && (sf.types & ty::CREATURE == 0
            || (sf.toughness > 0 && s.damage == 0 && s.status & status::DEATHTOUCHED == 0))
}

impl ActPut<'_, '_> {
    /// True when a non-copy, face-up battlefield permanent with `sf` has no
    /// printed, granted, or basic-land activated abilities (no `ChEntry` decode).
    #[inline(always)]
    fn is_vanilla_bf(&mut self, s: &Slot, sf: chars::SbaFields) -> bool {
        if self.copies
            || sf.granted != 0
            || sf.flags & chars::ch_flag::SUBTYPES != 0
            || s.status & status::FACE_DOWN != 0
            || s.face & crate::ce::part::copy_val::PROFILE != 0
        {
            return false;
        }
        let key = (s.card, s.face);
        if key == self.no_ability {
            return true;
        }
        let f_idx = chars::printed_face(self.prog, s.card, s.face);
        let none = match self.prog.printed_ability_masks(s.card, f_idx) {
            Some((_, own)) => own == 0,
            None => self.prog.ability(s.card, f_idx, 0).is_none(),
        };
        if none {
            self.no_ability = key;
            return true;
        }
        false
    }

    /// Rewrites slot `si`'s membership using `SbaFields` first, decoding the
    /// full 56-byte `ChEntry` only when the permanent may have abilities.
    #[inline]
    fn put_bf_sba(
        &mut self,
        f: &Facts<'_>,
        v: &View<'_>,
        (si, s, sf): (usize, &Slot, chars::SbaFields),
        entry: Option<&gx_state::store::d06_layers::ChEntry>,
    ) {
        if self.sets.is_none() {
            return;
        }
        if self.is_vanilla_bf(s, sf) {
            if let Some(a) = self.sets.as_mut() {
                a.put(si, None);
                a.put_face_down(si, false);
            }
            return;
        }
        let c = match entry {
            Some(e) => classify_with(f, v, self.prog, self.copies, (si, s), e),
            None => act_sets::try_classify(f, v, self.prog, si),
        };
        self.stall |= c.is_err();
        if let Some(a) = self.sets.as_mut() {
            a.put(si, c.ok().flatten());
            a.put_face_down(si, s.status & status::FACE_DOWN != 0);
        }
    }

    /// Clears slot `si` from activation sets when off-battlefield or free.
    #[inline]
    fn put_off_bf(&mut self, si: usize) {
        if let Some(a) = self.sets.as_mut() {
            a.put(si, None);
            a.put_face_down(si, false);
        }
    }

    /// Rewrites slot `si`'s membership, reusing an already-decoded `ChEntry`
    /// when available.
    #[inline]
    fn put_with(
        &mut self,
        f: &Facts<'_>,
        v: &View<'_>,
        si: usize,
        slot: Option<&Slot>,
        entry: Option<&gx_state::store::d06_layers::ChEntry>,
    ) {
        let Some(a) = self.sets.as_mut() else {
            return;
        };
        let Some(s) = slot else {
            a.put(si, None);
            a.put_face_down(si, false);
            return;
        };
        if s.zone != zone::battlefield(f.n) {
            a.put(si, None);
            a.put_face_down(si, false);
            return;
        }
        let c = match entry {
            Some(e) => classify_with(f, v, self.prog, self.copies, (si, s), e),
            None => act_sets::try_classify(f, v, self.prog, si),
        };
        self.stall |= c.is_err();
        a.put(si, c.ok().flatten());
        a.put_face_down(si, s.status & status::FACE_DOWN != 0);
    }

    /// Adds a battlefield slot `si` into empty sets during a full rebuild,
    /// checking `SbaFields` first to avoid decoding `ChEntry` for vanilla slots.
    #[inline]
    fn add_bf_sba(
        &mut self,
        f: &Facts<'_>,
        v: &View<'_>,
        (si, s, sf): (usize, &Slot, chars::SbaFields),
        entry: Option<&gx_state::store::d06_layers::ChEntry>,
    ) {
        if self.sets.is_none() || self.is_vanilla_bf(s, sf) {
            return;
        }
        let c = match entry {
            Some(e) => classify_with(f, v, self.prog, self.copies, (si, s), e),
            None => act_sets::try_classify(f, v, self.prog, si),
        };
        self.stall |= c.is_err();
        if let Some(a) = self.sets.as_mut() {
            a.add(si, c.ok().flatten());
            a.add_face_down(si, s.status & status::FACE_DOWN != 0);
        }
    }

    /// Adds a battlefield slot `si` into empty sets during a full rebuild,
    /// reusing an already-decoded `ChEntry` when available.
    #[inline]
    fn add_bf_with(
        &mut self,
        f: &Facts<'_>,
        v: &View<'_>,
        si: usize,
        s: &Slot,
        entry: Option<&gx_state::store::d06_layers::ChEntry>,
    ) {
        let Some(a) = self.sets.as_mut() else {
            return;
        };
        let c = match entry {
            Some(e) => classify_with(f, v, self.prog, self.copies, (si, s), e),
            None => act_sets::try_classify(f, v, self.prog, si),
        };
        self.stall |= c.is_err();
        a.add(si, c.ok().flatten());
        a.add_face_down(si, s.status & status::FACE_DOWN != 0);
    }
}

/// Collects `(sba_mask, act_mask, legend_mask, world_mask)` for slot word `k`.
#[inline]
fn dirty_word_masks(
    dr: &mut gx_state::event::DerivedRegions<'_>,
    k: usize,
) -> (u64, u64, u64, u64) {
    // Owed slots (another view took their bit) re-test like dirty ones.
    let mut m = dr.take_chars_moved(k) | dr.owed_word(OWED, k);
    let (mut a, mut lg, mut wg) = (m, m, m);
    let mut d = dr.summary_word(k);
    if d == 0 {
        return (m, a, lg, wg);
    }
    let dirty = dr.dirty.as_chunks::<8>().0;
    let base = 64 * k;
    while d != 0 {
        let b = d.trailing_zeros();
        let bit = 1u64 << b;
        d ^= bit;
        let mask = dirty
            .get(base + b as usize)
            .map_or(0, |w| u64::from_le_bytes(*w));
        if mask & SLOT_INPUTS != 0 {
            m |= bit;
        }
        if mask & ACT_INPUTS != 0 {
            a |= bit;
        }
        if mask & LEGEND_INPUTS != 0 {
            lg |= bit;
            wg |= bit;
        } else if mask & facet::TIMESTAMP != 0 {
            wg |= bit;
        }
    }
    (m, a, lg, wg)
}

/// Updates `legend` and `world` flags for a slot with no legendary/world
/// supertype (either off-battlefield or non-legendary battlefield).
#[inline(always)]
fn note_plain_group(
    (sc, lay, si): (&[u8], Layout, usize),
    (lg_bit, wg_bit): (bool, bool),
    (grouped, world_live): (bool, bool),
    (legend, world): (&mut bool, &mut bool),
) {
    if lg_bit || wg_bit {
        bump_probe();
        if lg_bit && grouped {
            *legend |= was_in_group(sc, lay, si);
        }
        if wg_bit {
            *world |= world_live;
        }
    } else {
        *world |= world_live;
    }
}

/// Re-tests a phased-in battlefield permanent using 7-byte `SbaFields` first,
/// decoding the full 56-byte `ChEntry` only when needed.
#[inline(always)]
fn retest_bf_slot(
    (f, v, prog, flags, lay): (&Facts<'_>, &View<'_>, &dyn Program, ProgFlags, Layout),
    (sc, act, live): (&mut [u8], &mut ActPut<'_, '_>, &mut u32),
    (si, s, sf): (usize, &Slot, chars::SbaFields),
    (act_bit, lg_bit, wg_bit, grouped, world_live): (bool, bool, bool, bool, bool),
    (legend, world): (&mut bool, &mut bool),
) {
    let mut entry = None;
    let b = if fast_bf_zero(f, flags, s, sf) {
        0
    } else {
        let e = chars::get(v, si);
        let b = e
            .as_ref()
            .map_or(0, |e| obj_bits_bf(f, v, prog, flags, (si, s), e));
        entry = e;
        b
    };
    if !(lg_bit || wg_bit) || sf.supertypes & (ty::LEGENDARY | ty::WORLD) == 0 {
        note_plain_group(
            (sc, lay, si),
            (lg_bit, wg_bit),
            (grouped, world_live),
            (legend, world),
        );
    } else {
        let e = entry.get_or_insert_with(|| chars::entry_at(v.chars, si));
        let (key, is_world) = group_probe_with(f, si, Some(e));
        if lg_bit {
            *legend |= key.is_some() | (grouped && was_in_group(sc, lay, si));
        }
        if wg_bit {
            *world |= world_live | is_world;
        }
    }
    put_slot(sc, lay, si, b, *live);
    *live |= b;
    if act_bit {
        act.put_bf_sba(f, v, (si, s, sf), entry.as_ref());
    }
}

/// Re-tests one dirty slot `si` (reading 7-byte `SbaFields` first and decoding
/// the full 56-byte `ChEntry` only when needed), updating its SBA bits, group
/// flags, activation set, and attachment chain.
#[inline]
fn retest_slot(
    (f, v, prog, flags, lay, bf): (&Facts<'_>, &View<'_>, &dyn Program, ProgFlags, Layout, u8),
    (sc, act, live): (&mut [u8], &mut ActPut<'_, '_>, &mut u32),
    (si, act_bit, lg_bit, wg_bit): (usize, bool, bool, bool),
    (grouped, world_live): (bool, bool),
    (legend, world): (&mut bool, &mut bool),
) -> u32 {
    let Some(s) = f.slots.get(si) else {
        note_plain_group(
            (sc, lay, si),
            (lg_bit, wg_bit),
            (grouped, world_live),
            (legend, world),
        );
        put_slot(sc, lay, si, 0, *live);
        if act_bit {
            act.put_off_bf(si);
        }
        return 1;
    };
    let on_bf = s.zone == bf && s.status & status::PHASED_OUT == 0;
    if on_bf && let Some(sf) = chars::sba_fields(v, si) {
        retest_bf_slot(
            (f, v, prog, flags, lay),
            (sc, act, live),
            (si, s, sf),
            (act_bit, lg_bit, wg_bit, grouped, world_live),
            (legend, world),
        );
    } else {
        let b = if s.zone != zone::NONE && !on_bf {
            obj_bits_off_bf(f, prog, s)
        } else {
            0
        };
        note_plain_group(
            (sc, lay, si),
            (lg_bit, wg_bit),
            (grouped, world_live),
            (legend, world),
        );
        put_slot(sc, lay, si, b, *live);
        *live |= b;
        if act_bit {
            if s.zone == bf {
                act.put_with(f, v, si, Some(s), None);
            } else {
                act.put_off_bf(si);
            }
        }
    }
    let mut tested = 1u32;
    // A changed host re-tests what is attached to it (704.5m to 704.5p, 704.5z).
    if s.attach_head != 0 {
        for x in gx_state::event::emit::chain_of(f.slots, si) {
            let xb = obj_bits_flags(f, v, prog, flags, x);
            put_slot(sc, lay, x, xb, *live);
            *live |= xb;
            tested += 1;
        }
    }
    tested
}

/// Full rebuild of every slot's object SBA bits and activation sets, using
/// 7-byte `SbaFields` first and decoding the full 56-byte `ChEntry` only when needed.
fn rebuild_full(
    f: &Facts<'_>,
    sc: &mut [u8],
    v: &View<'_>,
    (lay, prog, flags): (Layout, &dyn Program, ProgFlags),
    act: &mut ActPut<'_, '_>,
    live: &mut u32,
) {
    if let Some(a) = act.sets.as_mut() {
        a.clear();
    }
    let bf = zone::battlefield(f.n);
    for (si, s) in f.slots.iter().enumerate().take(f.slot_high) {
        if s.zone == zone::NONE {
            continue;
        }
        let in_bf = s.zone == bf;
        let mut m = if in_bf && s.status & status::PHASED_OUT == 0 {
            if let Some(sf) = chars::sba_fields(v, si) {
                let (m, entry) = if fast_bf_zero(f, flags, s, sf) {
                    (0, None)
                } else {
                    let e = chars::get(v, si);
                    let m = e
                        .as_ref()
                        .map_or(0, |e| obj_bits_bf(f, v, prog, flags, (si, s), e));
                    (m, e)
                };
                act.add_bf_sba(f, v, (si, s, sf), entry.as_ref());
                m
            } else {
                act.add_bf_with(f, v, si, s, None);
                0
            }
        } else {
            let m = obj_bits_off_bf(f, prog, s);
            if in_bf {
                act.add_bf_with(f, v, si, s, None);
            }
            m
        };
        *live |= m;
        while m != 0 {
            let c = m.trailing_zeros() as usize;
            m &= m - 1;
            if let Some(set) = sc.get_mut(lay.obj(c)..lay.obj(c + 1)) {
                put_bit(set, si, true);
            }
        }
    }
}

/// Re-tests the slots that changed since the last refresh (09 "Incremental
/// behaviour"): those the dirty summary names whose masks meet
/// [`SLOT_INPUTS`], and the `chars` moves. Takes their dirty bits word-by-word
/// and returns how many it re-tested, whether one is legendary now and whether
/// the 704.5k set owes a rebuild.
fn retest_changed(
    f: &Facts<'_>,
    sc: &mut [u8],
    dr: &mut gx_state::event::DerivedRegions<'_>,
    take: FacetSet,
    v: &View<'_>,
    (lay, prog, flags, act, live): (
        Layout,
        &dyn Program,
        ProgFlags,
        &mut ActPut<'_, '_>,
        &mut u32,
    ),
) -> (u32, bool, bool) {
    let (mut tested, mut legend, mut world) = (0u32, false, false);
    // While the 704.5k set holds a bit, any re-test may free it (the newest
    // world permanent can be the slot that left), so it owes a rebuild.
    let world_live = *live & (1 << obj::WORLD) != 0;
    // A slot can only have been in a group while the LEGEND summary bit says
    // the set is non-empty, so a game with no group pays nothing for (b).
    let grouped = *live & (1 << obj::LEGEND) != 0;
    let bf = zone::battlefield(f.n);
    let mut role_hosts = None;
    let words = dr.slot_words();
    for k in 0..words {
        let (m_orig, a, lg, wg) = dirty_word_masks(dr, k);
        let mut m = m_orig;
        while m != 0 {
            let bit = m.trailing_zeros();
            let si = 64 * k + bit as usize;
            m &= m - 1;
            let slot_flags = (
                si,
                a & (1 << bit) != 0,
                lg & (1 << bit) != 0,
                wg & (1 << bit) != 0,
            );
            tested += retest_slot(
                (f, v, prog, flags, lay, bf),
                (sc, act, live),
                slot_flags,
                (grouped, world_live),
                (&mut legend, &mut world),
            );
            if prog.rare() & gx_prog::rare::PRINTED_BAN != 0 {
                tested += attach::retest_siblings(f, sc, v, (lay, prog), si, live);
            }
            if flags.has_roles {
                tested += role::retest_siblings(f, sc, v, (lay, prog), si, live, &mut role_hosts);
            }
        }
        if m_orig != 0 && take != 0 {
            dr.take_word_for(k, m_orig, take, OWED);
        }
    }
    (tested, legend, world)
}

/// Brings the object sets and the legend groups current (09 "Refresh"): a
/// full refresh tests every slot, otherwise only the changed ones. Takes the
/// slot dirty bits it may and returns the summary's object bits.
fn refresh_objects(
    r: &mut Refresh<'_, '_, '_>,
    lay: Layout,
    (seat_left_dirty, seat_desig_dirty): (bool, bool),
) -> Result<(u32, u32), DeriveError> {
    let s = r.parts.dr.s;
    let v = View {
        n: r.parts.n,
        s,
        generations: &[],
        sba_cand: &[],
        repl_index: &[],
        mana_potential: &[],
        cast_cand: &[],
        chars: &*r.parts.chars,
        // `act_sets::try_classify` reads the granted abilities (CR 113.10a).
        chars_spill: &*r.parts.chars_spill,
        // The world rule reads the records that grant the supertype (CR 704.5k).
        ce_entries: &*r.parts.ce_entries,
        trig_index: &[],
        // `act_sets::try_classify` reads a copy's face (CR 707.2).
        ce_orders: &*r.parts.ce_orders,
    };
    let legend_at = lay.seat(SEAT_CHECKS);
    let flags = ProgFlags::of(r.prog);
    let mut act = ActPut {
        sets: ActSets::new(&mut *r.parts.mana_potential, r.parts.n, s),
        prog: r.prog,
        copies: chars::copies(v.ce_orders),
        no_ability: (u16::MAX, 0),
        stall: false,
    };
    let mut live = if r.full {
        0
    } else {
        read_summary(r.parts.sba_cand) & OBJ_BUILT
    };
    let (tested, legend, mut world) = if r.full {
        rebuild_full(
            r.facts,
            r.parts.sba_cand,
            &v,
            (lay, r.prog, flags),
            &mut act,
            &mut live,
        );
        for k in 0..r.parts.dr.slot_words() {
            r.parts.dr.take_chars_moved(k);
        }
        r.parts.dr.take_slots_for(r.take_slot & SLOT_INPUTS, OWED);
        (s as u32, true, false)
    } else {
        let take = r.take_slot & SLOT_INPUTS;
        let (mut tested, now, world) = retest_changed(
            r.facts,
            r.parts.sba_cand,
            &mut r.parts.dr,
            take,
            &v,
            (lay, r.prog, flags, &mut act, &mut live),
        );
        let sd = (seat_left_dirty, seat_desig_dirty);
        tested +=
            seat::retest_seat_driven(r.facts, r.parts.sba_cand, &v, lay, r.prog, &mut live, sd);

        // A seat that left owes the 704.5k set a rebuild only if it holds a bit.
        let owed = seat_left_dirty && live & (1 << obj::WORLD) != 0;
        (tested, now || seat_left_dirty, world || owed)
    };
    if act.stall {
        return Err(DeriveError::Capacity(crate::derive::ViewId::SbaCand));
    }
    let sc = &mut *r.parts.sba_cand;
    let ret = lay.obj(obj::COMMANDER_RETURN);
    let held = live & (1 << obj::COMMANDER_RETURN) != 0;
    let mut cmdr_ret = false;
    if let Some(set) = sc.get_mut(ret..ret + lay.set_bytes) {
        if held {
            set.fill(0);
        }
        cmdr_ret = return_set(r.facts, set);
    }
    live &= !(1 << obj::COMMANDER_RETURN);
    if legend {
        let (head, tail) = sc.split_at_mut(legend_at.min(sc.len()));
        // Only the legend groups: the u32 control-follow stamp after them is a cache.
        let groups = tail
            .get_mut(..4 * lay.set_bytes)
            .ok_or(DeriveError::Mismatch)?;
        let set = head
            .get_mut(lay.obj(obj::LEGEND)..lay.obj(obj::LEGEND + 1))
            .ok_or(DeriveError::Mismatch)?;
        if !r.full {
            set.fill(0);
        }
        let seen = legend_groups(r.facts, &v, groups, set).inspect_err(|_| {
            let keep = read_summary(sc) | (live & OBJ_BUILT) | (1 << obj::LEGEND);
            if let Some(b) = sc.get_mut(0..4) {
                b.copy_from_slice(&keep.to_le_bytes());
            }
        })?;
        world |= r.full && seen;
        live |= 1 << obj::LEGEND;
    }
    if world {
        live = world::refresh(r.facts, &v, r.prog, sc, (lay, live))?;
    }
    let marks = if flags.has_bans { BANS } else { 0 };
    let summary =
        marks | (u32::from(cmdr_ret) << obj::COMMANDER_RETURN) | obj_summary(sc, lay, live);
    Ok((summary, tested))
}

/// Summary bits of every built check in `live` whose slot set holds a bit.
fn obj_summary(sc: &[u8], lay: Layout, live: u32) -> u32 {
    let mut summary = 0u32;
    let mut m = OBJ_BUILT & live;
    while m != 0 {
        let c = m.trailing_zeros() as usize;
        m &= m - 1;
        if sc.get(lay.obj(c)..lay.obj(c + 1)).is_some_and(|b| {
            b.as_chunks::<8>()
                .0
                .iter()
                .any(|w| u64::from_ne_bytes(*w) != 0)
        }) {
            summary |= 1 << c;
        }
    }
    summary
}

/// The refresh `derive` runs (09 "Refresh"): per seat whose dirty facets
/// meet a check's read-set, re-test that check; then take the dirty bits it
/// may. Returns the seats re-tested. A full refresh rebuilds from zero (F5);
/// a region of the wrong length is [`DeriveError::Mismatch`] (F4).
#[inline(never)]
pub(crate) fn refresh(r: &mut Refresh<'_, '_, '_>) -> Result<u32, DeriveError> {
    let lay = Layout::of(r.parts.sba_cand.len())
        .filter(|l| l.set_bytes * 8 == r.parts.dr.s)
        .ok_or(DeriveError::Mismatch)?;
    let n = r.facts.n_seats.min(r.facts.n).min(8);
    // Seats past the game's count are never in a mask, whatever they held
    // before a `GameSetup` (F5).
    let used = ((1u16 << n) - 1) as u8;
    let mut masks = [0u8; SEAT_CHECKS];
    if !r.full {
        for (c, m) in masks.iter_mut().enumerate() {
            *m = r.parts.sba_cand.get(lay.seat(c)).copied().unwrap_or(0) & used;
        }
    }
    let mut taken = [0 as FacetSet; 8];
    let (mut entries, status_dirty, desig_dirty) = seat_masks(r, n, &mut masks, &mut taken);
    if r.full {
        r.parts.sba_cand.fill(0);
    }
    let (objs, tested) = refresh_objects(r, lay, (status_dirty, desig_dirty))?;
    r.parts.dr.clear_owed(OWED);
    // Seat dirty bits are taken only once the object refresh, which can
    // stall, has succeeded: a stalled refresh leaves them (REVIEW F15).
    for (seat, &t) in taken.iter().enumerate().take(n) {
        if t != 0 {
            r.parts.dr.take_seat(seat, t);
        }
    }
    entries += tested;
    let mut summary = (read_summary(r.parts.sba_cand) & seat_summary_mask()) | objs;
    for (chk, mask) in SeatCheck::ALL.into_iter().zip(masks) {
        if let Some(b) = r.parts.sba_cand.get_mut(lay.seat(chk as usize)) {
            *b = mask;
        }
        if mask != 0 {
            summary |= chk.summary_bit();
        } else {
            summary &= !chk.summary_bit();
        }
    }
    if let Some(b) = r.parts.sba_cand.get_mut(0..4) {
        b.copy_from_slice(&summary.to_le_bytes());
    }
    Ok(entries)
}

/// Whether a region of `len` bytes is `sba_cand`'s at S = `s` (F4).
#[inline(always)]
pub(crate) fn region_fits(len: usize, s: usize) -> bool {
    Layout::of(len).is_some_and(|l| l.set_bytes * 8 == s)
}

/// Engine point (CR 702.12b): wrong, an indestructible creature is
/// destroyed once its marked damage reaches twice its toughness. Debug builds
/// only.
#[cold]
fn overkill_point(damage: u16, t: i16) -> bool {
    gx_state::mutant::on("indestructible-dies-to-overkill") && i32::from(damage) >= 2 * i32::from(t)
}

/// The damage that is lethal to a creature of toughness `t` (CR 302.7). Engine
/// point `lethal-line-is-power` (wrong): its power instead. Cold; debug only.
#[inline(always)]
fn lethal_line(power: i16, t: i16) -> i32 {
    if gx_state::mutant::on("lethal-line-is-power") {
        i32::from(power)
    } else {
        i32::from(t)
    }
}
