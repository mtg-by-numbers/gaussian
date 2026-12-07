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
use crate::derive::{DeriveError, Facts, Program, Refresh, Source, View, ViewId, seat_bit};
use gx_state::event::facet::{self, FacetSet};
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::{self, DREW_EMPTY, status};

pub mod attach;
pub mod battle;
pub mod follow_seen;
mod read;
pub mod role;
pub mod saga;
pub use battle::is_siege;
use read::read_summary;
pub use read::{SbaCand, pull, seat_summary_mask};
pub use role::is_role;

/// Object SBA checks (09 "Data"), in 09's order; summary bits 0 to 22.
pub const OBJ_CHECKS: usize = 24;
/// Seat SBA checks (09 "Data"); summary bits 23 to 28.
pub const SEAT_CHECKS: usize = 6;

/// A seat SBA check: its index among the seat masks, in 09's order.
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SeatCheck {
    /// CR 704.5a: life 0 or less.
    Life = 0,
    /// CR 704.5b: drew from an empty library since the last check.
    DrewEmpty = 1,
    /// CR 704.5c: ten or more poison counters.
    Poison = 2,
    /// CR 704.6a: not built (team life, two-headed giant).
    TeamLife = 3,
    /// CR 704.6b: not built (team poison, two-headed giant).
    TeamPoison = 4,
    /// CR 704.6c, 903.10a: 21 or more combat damage from one commander.
    CommanderDamage = 5,
}

impl SeatCheck {
    /// Every seat check, in mask order.
    pub const ALL: [SeatCheck; SEAT_CHECKS] = [
        SeatCheck::Life,
        SeatCheck::DrewEmpty,
        SeatCheck::Poison,
        SeatCheck::TeamLife,
        SeatCheck::TeamPoison,
        SeatCheck::CommanderDamage,
    ];

    /// Its bit in the summary word.
    pub const fn summary_bit(self) -> u32 {
        1 << (OBJ_CHECKS as u32 + self as u32)
    }

    /// Its read-set (09 "Read-sets and write-sets"). Every check reads
    /// `SEAT_STATUS` (a seat that has left the game takes no action); every
    /// built check also reads `GAME` (`seat_bits` reads `n_seats`, and
    /// `CommanderDamage` also reads the format row's threshold, 903.12h; F15):
    /// `Life` reads `LIFE | GAME`, `DrewEmpty` reads `GAME | SEAT_MARKS`, `Poison` reads
    /// `SEAT_COUNTERS | GAME`, `CommanderDamage` reads `CMDR_DAMAGE | GAME`;
    /// `TeamLife` and `TeamPoison` are not built.
    pub const fn reads(self) -> FacetSet {
        facet::SEAT_STATUS
            | match self {
                SeatCheck::Life => facet::LIFE | facet::GAME,
                SeatCheck::DrewEmpty => facet::GAME | facet::SEAT_MARKS,
                SeatCheck::Poison => facet::SEAT_COUNTERS | facet::GAME,
                // The threshold is the format row's (903.12h; F15).
                SeatCheck::CommanderDamage => facet::CMDR_DAMAGE | facet::GAME,
                SeatCheck::TeamLife | SeatCheck::TeamPoison => 0,
            }
    }

    /// Whether the check is built.
    pub const fn built(self) -> bool {
        !matches!(self, SeatCheck::TeamLife | SeatCheck::TeamPoison)
    }
}

/// Every seat facet the built seat checks read.
/// `GAME` holds the format row the commander damage threshold reads (F37).
/// `DESIGNATION` holds the commander pending-return bits 704.6d reads (13).
pub const SEAT_INPUTS: FacetSet = facet::LIFE
    | facet::SEAT_COUNTERS
    | facet::SEAT_STATUS
    | facet::CMDR_DAMAGE
    | facet::GAME
    | facet::DESIGNATION
    | facet::SEAT_MARKS;

/// Poison counters at which a player loses (CR 704.5c).
pub const POISON_LOSS: u16 = 10;

/// The commander damage threshold of format row `format` (CR 704.6c,
/// 903.10a, 903.12h), or `None` when the row has no 704.6c check.
pub fn commander_threshold(format: u8) -> Option<u8> {
    gx_prog::format::format(format).and_then(|f| f.damage_threshold())
}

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

/// The seat checks of one seat that hold now, as a bit per [`SeatCheck`]
/// (09 "Refresh": the predicate, a pure function of the store).
pub fn seat_bits(f: &Facts<'_>, seat: usize) -> u8 {
    if seat >= f.n_seats || seat >= f.n || seat >= 8 || f.left & seat_bit(seat) != 0 {
        return 0;
    }
    let Some(s) = f.seats.get(seat) else {
        return 0;
    };
    let mut b = 0u8;
    if s.life <= 0 {
        b |= 1 << SeatCheck::Life as u8;
    }
    if s.flags & DREW_EMPTY != 0 {
        b |= 1 << SeatCheck::DrewEmpty as u8;
    }
    if s.poison >= POISON_LOSS {
        b |= 1 << SeatCheck::Poison as u8;
    }
    let row = 2 * f.n;
    if let Some(t) = commander_threshold(f.format)
        && let Some(cells) = f.cmd_damage.get(seat * row..seat * row + row)
        && cells.iter().any(|&c| c >= t)
    {
        b |= 1 << SeatCheck::CommanderDamage as u8;
    }
    b
}

/// The seat masks and summary of a full recompute from the store alone
/// (09 "Invariants and verify"): no `derived` read.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct SeatSets {
    /// One seat mask per [`SeatCheck`].
    pub masks: [u8; SEAT_CHECKS],
    /// The seat bits of the summary word.
    pub summary: u32,
}

impl SeatSets {
    /// The sets whose summary bits come from the masks.
    const fn with_summary(masks: [u8; SEAT_CHECKS]) -> Self {
        let mut summary = 0;
        let (mut ms, mut chks): (&[u8], &[SeatCheck]) = (&masks, &SeatCheck::ALL);
        while let ([m, ms_tail @ ..], [chk, chks_tail @ ..]) = (ms, chks) {
            if *m != 0 {
                summary |= chk.summary_bit();
            }
            ms = ms_tail;
            chks = chks_tail;
        }
        Self { masks, summary }
    }
}

/// Recomputes every seat check from the store (`verify`'s full recompute).
pub fn recompute<G: Source + ?Sized>(g: &G) -> SeatSets {
    let f = g.facts();
    let mut masks = [0u8; SEAT_CHECKS];
    for seat in 0..f.n {
        let b = seat_bits(&f, seat);
        for (c, m) in masks.iter_mut().enumerate() {
            if b & (1 << c) != 0 {
                *m |= seat_bit(seat);
            }
        }
    }
    SeatSets::with_summary(masks)
}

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

/// The object checks other than 704.5j that slot `si` meets now, a bit per
/// [`obj`] index (09 "Refresh": a pure function of the store and `chars`).
pub fn obj_bits(f: &Facts<'_>, v: &View<'_>, prog: &dyn Program, si: usize) -> u32 {
    let Some(s) = f.slots.get(si) else {
        return 0;
    };
    if s.zone == zone::NONE {
        return 0;
    }
    if !on_battlefield(f, s) {
        let gone = s.status & status::TOKEN != 0 && s.zone != zone::battlefield(f.n);
        // CR 704.5e, 707.10a: a copy (not a token) off the stack and the
        // battlefield; one status test already loaded.
        let copy = !gone
            && s.status & status::COPY != 0
            && s.zone != zone::stack(f.n)
            && s.zone != zone::battlefield(f.n);
        return u32::from(gone) << obj::TOKEN_GONE | u32::from(copy) << obj::COPY_GONE;
    }
    let Some(e) = chars::get(v, si) else {
        return 0;
    };
    let types = chars::types(&e);
    let mut b = 0u32;
    // CR 110.4c: a permanent that loses all its permanent types stays a
    // permanent; engine point puts it into its owner's graveyard instead.
    if gx_state::mutant::on("typeless-permanent-leaves") && types & ty::PERMANENT == 0 {
        b |= 1 << obj::TOUGHNESS;
    }
    // CR 702.12b: lethal and deathtouch damage destroy, which an
    // indestructible permanent ignores; 0 toughness is no destroy (704.5f).
    let indestructible = chars::has(&e, chars::kw::INDESTRUCTIBLE);
    if types & ty::CREATURE != 0 {
        let t = e.toughness;
        if t <= 0 {
            b |= 1 << obj::TOUGHNESS;
        } else if !indestructible && i32::from(s.damage) >= i32::from(t) {
            b |= 1 << obj::LETHAL;
        }
        // CR 704.5h: the mark is read by this check, destroyed or not.
        if s.status & status::DEATHTOUCHED != 0 {
            b |= 1 << obj::DEATHTOUCH_SEEN;
            if t > 0 && !indestructible {
                b |= 1 << obj::DEATHTOUCH;
            }
        }
    }
    if types & ty::PLANESWALKER != 0 && counters_of(f, s, counter::LOYALTY) == 0 {
        b |= 1 << obj::LOYALTY;
    }
    if types & ty::BATTLE != 0 {
        b |= battle::defense_bit(f, prog, s, &e) | battle::protector_bits(f, prog, s, &e);
    }
    if counters_of(f, s, counter::PLUS_ONE) > 0 && counters_of(f, s, counter::MINUS_ONE) > 0 {
        b |= 1 << obj::COUNTERS;
    }
    if types & ty::ENCHANTMENT != 0 && prog.has_sagas() {
        b |= saga::bit(f, v, prog, s, si, &e);
    }
    b | attach::bits(f, v, prog, si, &e) | role::bits(f, v, prog, si, s, &e)
}

mod commander;
pub use commander::commander_returns;
use commander::return_set;

mod legend;
pub use legend::legend_key;
use legend::*;
mod world;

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
/// This view's owed set (gx-state `OWED_READS`).
const OWED: usize = 2;
/// The activation sets and the program that classifies a slot for them
/// ([`act_sets`]), kept beside the object sets by the same re-tests.
struct ActPut<'a, 'p> {
    sets: Option<ActSets<'a>>,
    prog: &'p dyn Program,
    /// A slot passed the activated-ability index space (a capacity stall).
    stall: bool,
}

impl ActPut<'_, '_> {
    /// Rewrites slot `si`'s membership.
    fn put(&mut self, f: &Facts<'_>, v: &View<'_>, si: usize) {
        if let Some(a) = self.sets.as_mut() {
            let c = act_sets::try_classify(f, v, self.prog, si);
            self.stall |= c.is_err();
            a.put(si, c.ok().flatten());
            a.put_face_down(si, act_sets::is_face_down(f, si));
        }
    }

    /// Rebuilds every slot's membership from empty.
    fn rebuild(&mut self, f: &Facts<'_>, v: &View<'_>, s: usize) {
        if let Some(a) = self.sets.as_mut() {
            a.clear();
            for si in 0..s {
                let c = act_sets::try_classify(f, v, self.prog, si);
                self.stall |= c.is_err();
                a.add(si, c.ok().flatten());
                a.add_face_down(si, act_sets::is_face_down(f, si));
            }
        }
    }
}

/// Re-tests the slots that changed since the last refresh (09 "Incremental
/// behaviour"): those the dirty summary names whose masks meet
/// [`SLOT_INPUTS`], and the `chars` moves. Takes their dirty bits and
/// returns how many it re-tested, whether one is legendary now and whether
/// the 704.5k set owes a rebuild.
fn retest_changed(
    f: &Facts<'_>,
    sc: &mut [u8],
    dr: &mut gx_state::event::DerivedRegions<'_>,
    take: FacetSet,
    v: &View<'_>,
    (lay, prog, act, live): (Layout, &dyn Program, &mut ActPut<'_, '_>, &mut u32),
) -> (u32, bool, bool) {
    let (mut tested, mut legend, mut world) = (0u32, false, false);
    // While the 704.5k set holds a bit, any re-test may free it (the newest
    // world permanent can be the slot that left), so it owes a rebuild.
    let world_live = *live & (1 << obj::WORLD) != 0;
    // A slot can only have been in a group while the LEGEND summary bit says
    // the set is non-empty, so a game with no group pays nothing for (b):
    // one load of the word the caller already read.
    let grouped = *live & (1 << obj::LEGEND) != 0;
    let has_roles = prog.role_subtype() != 0;
    let mut role_hosts = None;
    for k in 0..dr.slot_words() {
        // Owed slots (another view took their bit) re-test like dirty ones.
        let mut m = dr.take_chars_moved(k) | dr.owed_word(OWED, k);
        // The activation sets read only these (328-F17): a moved or owed
        // slot, or one whose dirty mask meets them.
        let mut a = m;
        let mut d = dr.summary_word(k);
        while d != 0 {
            let b = d.trailing_zeros();
            d &= d - 1;
            let mask = dr.dirty_slot(64 * k + b as usize);
            if mask & SLOT_INPUTS != 0 {
                m |= 1 << b;
            }
            if mask & ACT_INPUTS != 0 {
                a |= 1 << b;
            }
        }
        while m != 0 {
            let bit = m.trailing_zeros();
            let si = 64 * k + bit as usize;
            m &= m - 1;
            let b = obj_bits(f, v, prog, si);
            // A re-tested slot may join a group (its key is `Some` now) or
            // leave one (its bit was set): either changes who is a member,
            // and only a rebuild can move the set (09 "Refresh"). A slot
            // that was alone and is no legend now changes nobody's.
            let (key, is_world) = group_probe(f, v, si);
            legend |= key.is_some() | (grouped && was_in_group(sc, lay, si));
            world |= world_live | is_world;
            put_slot(sc, lay, si, b, *live);
            *live |= b;
            if a & (1 << bit) != 0 {
                act.put(f, v, si);
            }
            // A changed host re-tests what is attached to it (704.5m to
            // 704.5p, 704.5z): its slot's chain, empty for most slots.
            for x in gx_state::event::emit::chain_of(f.slots, si) {
                let xb = obj_bits(f, v, prog, x);
                put_slot(sc, lay, x, xb, *live);
                *live |= xb;
                tested += 1;
            }
            if has_roles {
                tested += role::retest_siblings(f, sc, v, (lay, prog), si, live, &mut role_hosts);
            }
            dr.take_slot(si, take);
            tested += 1;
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
    seat_left_dirty: bool,
) -> Result<(u32, u32), DeriveError> {
    let s = r.parts.dr.s;
    let v = View {
        n: r.parts.n,
        s,
        generations: &[],
        sba_cand: &[],
        repl_index: &[],
        mana_potential: &[],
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
    let mut act = ActPut {
        sets: ActSets::new(&mut *r.parts.mana_potential, r.parts.n, s),
        prog: r.prog,
        stall: false,
    };
    let mut live = if r.full {
        0
    } else {
        read_summary(r.parts.sba_cand) & OBJ_BUILT
    };
    let (tested, legend, mut world) = if r.full {
        let sc = &mut *r.parts.sba_cand;
        // The sets are zero (`refresh` zeroed the whole region, 328-F18):
        // only the checks a slot meets are written.
        for si in 0..r.facts.slot_high {
            let mut m = obj_bits(r.facts, &v, r.prog, si);
            live |= m;
            while m != 0 {
                let c = m.trailing_zeros() as usize;
                m &= m - 1;
                if let Some(set) = sc.get_mut(lay.obj(c)..lay.obj(c + 1)) {
                    put_bit(set, si, true);
                }
            }
        }
        act.rebuild(r.facts, &v, s);
        for k in 0..r.parts.dr.slot_words() {
            r.parts.dr.take_chars_moved(k);
        }
        r.parts.dr.take_slots(r.take_slot & SLOT_INPUTS);
        (s as u32, true, false)
    } else {
        let take = r.take_slot & SLOT_INPUTS;
        let (mut tested, now, world) = retest_changed(
            r.facts,
            r.parts.sba_cand,
            &mut r.parts.dr,
            take,
            &v,
            (lay, r.prog, &mut act, &mut live),
        );
        if seat_left_dirty {
            tested +=
                battle::retest_departed(r.facts, r.parts.sba_cand, &v, lay, r.prog, &mut live);
        }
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
    let summary = (u32::from(cmdr_ret) << obj::COMMANDER_RETURN) | obj_summary(sc, lay, live);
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

/// The seat checks of seats `0..n` whose dirty facets meet a check's
/// read-set, re-tested into `masks`; the dirty bits each seat may give up
/// go to `taken`, taken by the caller only once the object refresh has
/// succeeded (REVIEW F15). Returns the seats re-tested.
fn seat_masks(
    r: &mut Refresh<'_, '_, '_>,
    n: usize,
    masks: &mut [u8; SEAT_CHECKS],
    taken: &mut [FacetSet; 8],
) -> (u32, bool) {
    let mut entries = 0;
    let mut status_dirty = false;
    for seat in 0..n {
        let dirty = if r.full {
            SEAT_INPUTS
        } else {
            r.parts.dr.dirty_seat(seat) & SEAT_INPUTS
        };
        if dirty == 0 {
            continue;
        }
        if dirty & facet::SEAT_STATUS != 0 {
            status_dirty = true;
        }
        let bits = seat_bits(r.facts, seat);
        for chk in SeatCheck::ALL {
            if chk.built() && chk.reads() & dirty != 0 {
                let c = chk as usize;
                if let Some(m) = masks.get_mut(c) {
                    if bits & (1 << c) != 0 {
                        *m |= seat_bit(seat);
                    } else {
                        *m &= !seat_bit(seat);
                    }
                }
            }
        }
        if let Some(t) = taken.get_mut(seat) {
            *t = if r.full {
                r.take_seat
            } else {
                dirty & r.take_seat
            };
        }
        entries += 1;
    }
    (entries, status_dirty)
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
    let (mut entries, status_dirty) = seat_masks(r, n, &mut masks, &mut taken);
    if r.full {
        r.parts.sba_cand.fill(0);
    }
    let (objs, tested) = refresh_objects(r, lay, status_dirty)?;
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
