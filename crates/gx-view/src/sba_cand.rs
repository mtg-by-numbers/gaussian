//! `gx-view::sba_cand`: objects and seats that may need a state-based action.
//!
//! Design: [09-sba.md](../../../docs/hld/09-sba.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! The region is 09's part table in order (01 ledger row `sba_cand`):
//! the u32 summary word, 23 object slot sets of S bits, 6 seat masks of one
//! byte, then S/8 legend groups of 4 bytes. All little-endian bytes.
//!
//! Built: the seat SBA checks (CR 704.5a, 704.5b, 704.5c, 704.6c, whose
//! threshold is the format row's) and the object SBA checks of [`obj`] that
//! [`OBJ_BUILT`] lists (704.5d, 704.5f, 704.5g, 704.5h, 704.5i, 704.5j with
//! its legend groups, 704.5m, 704.5n, 704.5p, 704.5q), read over `chars`
//! and the store. Seats are
//! re-tested per dirty seat; the object checks re-test only the slots the
//! dirty summary or the `chars` moves name (09 "Incremental behaviour"). Not
//! built: 704.6a and 704.6b (no format row has teams) and every other object
//! check; their sets stay empty.

use crate::act_sets::{self, ActSets};
use crate::chars;
use crate::derive::{
    self, Buffer, DeriveError, Facts, Program, Refresh, Source, View, ViewId, Work, seat_bit,
};
use gx_state::event::facet::{self, FacetSet};
use gx_state::store::d01_store_identity_zones::{CounterCell, Slot};
use gx_state::zone::{self, DREW_EMPTY, status};

mod attach;

/// Object SBA checks (09 "Data"), in 09's order; summary bits 0 to 22.
pub const OBJ_CHECKS: usize = 23;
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

    /// Its read-set (09 "Read-sets and write-sets"). Every check also reads
    /// `SEAT_STATUS`: a seat that has left the game takes no action.
    pub const fn reads(self) -> FacetSet {
        facet::SEAT_STATUS
            | match self {
                SeatCheck::Life => facet::LIFE,
                SeatCheck::DrewEmpty => 0,
                SeatCheck::Poison => facet::SEAT_COUNTERS,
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
    | facet::DESIGNATION;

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
    /// From the region length `4 + 23 x S/8 + 6 + 4 x S/8` (01 ledger).
    const fn of(len: usize) -> Option<Self> {
        if len < 10 || !(len - 10).is_multiple_of(27) {
            return None;
        }
        Some(Self {
            set_bytes: (len - 10) / 27,
        })
    }
    const fn obj(self, check: usize) -> usize {
        4 + check * self.set_bytes
    }
    const fn seat(self, check: usize) -> usize {
        4 + OBJ_CHECKS * self.set_bytes + check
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
    if seat >= f.n_seats
        || seat >= f.n
        || seat >= f.seats.len()
        || seat >= 8
        || f.left & seat_bit(seat) != 0
    {
        return 0;
    }
    let s = &f.seats[seat];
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
        let mut c = 0;
        while c < SEAT_CHECKS {
            if masks[c] != 0 {
                summary |= SeatCheck::ALL[c].summary_bit();
            }
            c += 1;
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
pub mod obj {
    /// CR 704.5d: a token in a zone other than the battlefield.
    pub const TOKEN_GONE: usize = 0;
    /// CR 704.5e: a copy of a card outside the stack (not built).
    pub const COPY_GONE: usize = 1;
    /// CR 704.5f: a creature with toughness 0 or less.
    pub const TOUGHNESS: usize = 2;
    /// CR 704.5g: a creature with lethal damage marked.
    pub const LETHAL: usize = 3;
    /// CR 704.5h: a creature dealt damage by a deathtouch source.
    pub const DEATHTOUCH: usize = 4;
    /// CR 704.5i: a planeswalker with 0 loyalty.
    pub const LOYALTY: usize = 5;
    /// CR 704.5j: two or more legendary permanents of one name and controller.
    pub const LEGEND: usize = 6;
    /// CR 704.5m: an Aura attached illegally or to nothing.
    pub const AURA: usize = 8;
    /// CR 704.5n: an Equipment or Fortification attached illegally.
    pub const EQUIPMENT: usize = 9;
    /// CR 704.5p: a battle, a creature or a non-attachment attached to something.
    pub const UNATTACHABLE: usize = 10;
    /// CR 704.5q: +1/+1 and -1/-1 counters on one permanent.
    pub const COUNTERS: usize = 11;
    /// CR 704.6d, 903.9a: a commander put into a graveyard or exile since
    /// the last check (its owner's pending-return bit is set).
    pub const COMMANDER_RETURN: usize = 21;
}

/// The object checks built today, a bit per [`obj`] index.
pub const OBJ_BUILT: u32 = 1 << obj::TOKEN_GONE
    | 1 << obj::TOUGHNESS
    | 1 << obj::LETHAL
    | 1 << obj::DEATHTOUCH
    | 1 << obj::LOYALTY
    | 1 << obj::LEGEND
    | 1 << obj::AURA
    | 1 << obj::EQUIPMENT
    | 1 << obj::UNATTACHABLE
    | 1 << obj::COUNTERS
    | 1 << obj::COMMANDER_RETURN;

/// Object counter kinds the checks read. The program owns counter kinds and
/// has no table yet, so these ids are provisional (handoff, doc conflicts).
pub mod counter {
    /// +1/+1 (CR 122.1a).
    pub const PLUS_ONE: u8 = 1;
    /// -1/-1 (CR 122.1a).
    pub const MINUS_ONE: u8 = 2;
    /// Loyalty (CR 306.5b).
    pub const LOYALTY: u8 = 3;
}

/// Card-type bits of `chars::types` (02-signature order).
pub mod ty {
    /// Creature.
    pub const CREATURE: u16 = 1 << 3;
    /// Planeswalker.
    pub const PLANESWALKER: u16 = 1 << 11;
    /// Every permanent card type: artifact, battle, creature, enchantment,
    /// land, planeswalker (CR 110.4).
    pub const PERMANENT: u16 = 1 | 1 << 1 | 1 << 3 | 1 << 5 | 1 << 8 | 1 << 11;
    /// Legendary, in the signature's supertype byte.
    pub const LEGENDARY: u8 = 1 << 1;
}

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
    | facet::ATTACH;

/// The count of counter kind `id` on a slot (CR 122): its inline cells,
/// then its spill chain in the store's counter pool (01; F16).
pub fn counters_of(f: &Facts<'_>, s: &Slot, id: u8) -> u32 {
    counters_in(f.counter_spill, s, id)
}

/// [`counters_of`] over the counter pool `pool` itself.
pub fn counters_in(pool: &[CounterCell], s: &Slot, id: u8) -> u32 {
    let hit = |c: u32| c != 0 && c & 0xff == u32::from(id);
    if let Some(c) = [s.counters_0, s.counters_1, s.counters_2]
        .into_iter()
        .find(|&c| hit(c))
    {
        return c >> 8;
    }
    let mut cell = s.spill;
    // A chain is at most the pool long; a longer walk is a corrupt chain.
    for _ in 0..pool.len() {
        let Some(c) = pool.get(usize::from(cell)) else {
            return 0;
        };
        if hit(c.cell) {
            return c.cell >> 8;
        }
        cell = c.next;
    }
    0
}

/// The supertype byte of a `chars` entry (02-signature).
pub fn supertypes(e: &gx_state::store::d06_layers::ChEntry) -> u8 {
    (u128::from_le_bytes(e.signature) >> chars::sig::SUPER) as u8
}

/// Whether slot `si` is a permanent the checks see: on the battlefield and
/// not phased out (CR 110.1, 702.26b).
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
        return u32::from(gone) << obj::TOKEN_GONE;
    }
    let Some(e) = chars::get(v, si) else {
        return 0;
    };
    let types = chars::types(&e);
    let mut b = 0u32;
    // CR 702.12b: lethal and deathtouch damage destroy, which an
    // indestructible permanent ignores; 0 toughness is no destroy (704.5f).
    let indestructible = chars::has(&e, chars::kw::INDESTRUCTIBLE);
    if types & ty::CREATURE != 0 {
        let t = e.toughness;
        if t <= 0 {
            b |= 1 << obj::TOUGHNESS;
        } else if !indestructible {
            if i32::from(s.damage) >= i32::from(t) {
                b |= 1 << obj::LETHAL;
            }
            if s.damage > 0 && s.status & status::DEATHTOUCHED != 0 {
                b |= 1 << obj::DEATHTOUCH;
            }
        }
    }
    if types & ty::PLANESWALKER != 0 && counters_of(f, s, counter::LOYALTY) == 0 {
        b |= 1 << obj::LOYALTY;
    }
    if counters_of(f, s, counter::PLUS_ONE) > 0 && counters_of(f, s, counter::MINUS_ONE) > 0 {
        b |= 1 << obj::COUNTERS;
    }
    b | attach::bits(f, v, prog, si, &e)
}

/// CR 704.6d, 903.9a: slot `s` is a commander (its physical `cmdr` marker,
/// not a token or a copy) in a graveyard or exile whose owner's
/// pending-return bit for it is set, and its owner is still in the game
/// (09 "704.6d is edge-triggered").
pub fn commander_returns(f: &Facts<'_>, s: &Slot) -> bool {
    use gx_state::event::emit::commander as cmdr;
    let Some(k) = cmdr::index_of(s.cmdr) else {
        return false;
    };
    let owner = s.owner() as usize;
    s.status & (status::TOKEN | status::COPY) == 0
        && cmdr::returns_from(s.zone, f.n)
        && owner < 8
        && f.left & seat_bit(owner) == 0
        && f.seats
            .get(owner)
            .is_some_and(|x| cmdr::flags(x) & cmdr::return_bit(k) != 0)
}

/// The 704.6d set (CR 903.9a): only when some seat has a pending-return
/// bit, and then only the graveyards' and exile's segments, so no check of
/// every slot is added to a refresh.
fn return_set(f: &Facts<'_>, set: &mut [u8]) {
    use gx_state::event::emit::commander as cmdr;
    let any = cmdr::return_bit(0) | cmdr::return_bit(1);
    if !f.seats.iter().take(f.n).any(|x| cmdr::flags(x) & any != 0) {
        return;
    }
    let zones = (0..f.n)
        .map(zone::graveyard)
        .chain(core::iter::once(zone::exile(f.n)));
    for z in zones {
        for &si in zone::segment(f.order, f.zones, f.index, z) {
            if f.slots
                .get(si as usize)
                .is_some_and(|s| commander_returns(f, s))
            {
                put_bit(set, si as usize, true);
            }
        }
    }
}

/// A legend group key of slot `si`: (name, controller) for a legendary
/// permanent the checks see (CR 704.5j), else `None`. Every object on the
/// battlefield is a permanent (CR 110.1); a nameless one shares a name
/// with nothing (CR 201.2a; F17); the name is the whole id.
pub fn legend_key(f: &Facts<'_>, v: &View<'_>, si: usize) -> Option<(u32, u8)> {
    let s = f.slots.get(si)?;
    if !on_battlefield(f, s) {
        return None;
    }
    let e = chars::get(v, si)?;
    let legend = supertypes(&e) & ty::LEGENDARY != 0 && e.name != 0;
    legend.then_some((e.name, e.controller()))
}

/// The 704.5j legend groups (09-legend-group): rebuilt from the slots on
/// every refresh. Returns the slot set's members through `set`. A full table
/// is a capacity stall (09 "Failure modes").
fn legend_groups(
    f: &Facts<'_>,
    v: &View<'_>,
    groups: &mut [u8],
    set: &mut [u8],
) -> Result<(), DeriveError> {
    groups.fill(0);
    let cap = groups.len() / 4;
    let mut used = 0usize;
    for si in 0..f.slots.len() {
        let Some((name, ctl)) = legend_key(f, v, si) else {
            continue;
        };
        // The table holds the name's low 16 bits (09-legend-group); a
        // group of two is confirmed by the whole key below (F17).
        let short = (name as u16, ctl);
        let at = (0..used).find(|&g| group_key(groups, g) == Some(short));
        let g = match at {
            Some(g) => g,
            None if used < cap => {
                used += 1;
                used - 1
            }
            None => return Err(DeriveError::Capacity(ViewId::SbaCand)),
        };
        if let Some([n0, n1, c, k]) = groups.get_mut(4 * g..4 * g + 4) {
            [*n0, *n1, *c, *k] = [name as u8, (name >> 8) as u8, ctl, k.saturating_add(1)];
        }
    }
    for si in 0..f.slots.len() {
        let Some(key) = legend_key(f, v, si) else {
            continue;
        };
        let short = (key.0 as u16, key.1);
        let many = (0..used).any(|g| {
            group_key(groups, g) == Some(short) && groups.get(4 * g + 3).is_some_and(|&n| n >= 2)
        }) && (0..f.slots.len()).any(|y| y != si && legend_key(f, v, y) == Some(key));
        put_bit(set, si, many);
    }
    Ok(())
}

fn group_key(groups: &[u8], g: usize) -> Option<(u16, u8)> {
    match groups.get(4 * g..4 * g + 4)? {
        &[n0, n1, c, _] => Some((u16::from_le_bytes([n0, n1]), c)),
        _ => None,
    }
}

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
const PER_SLOT: u32 = OBJ_BUILT & !(1 << obj::LEGEND | 1 << obj::COMMANDER_RETURN);

/// Writes slot `si`'s bits of the [`PER_SLOT`] sets from `bits`.
fn put_slot(sc: &mut [u8], lay: Layout, si: usize, bits: u32) {
    let mut m = PER_SLOT;
    while m != 0 {
        let c = m.trailing_zeros() as usize;
        m &= m - 1;
        if let Some(set) = sc.get_mut(lay.obj(c)..lay.obj(c + 1)) {
            put_bit(set, si, bits & (1 << c) != 0);
        }
    }
}

/// The activation sets and the program that classifies a slot for them
/// ([`act_sets`]), kept beside the object sets by the same re-tests.
struct ActPut<'a, 'p> {
    sets: Option<ActSets<'a>>,
    prog: &'p dyn Program,
}

impl ActPut<'_, '_> {
    /// Rewrites slot `si`'s membership.
    fn put(&mut self, f: &Facts<'_>, v: &View<'_>, si: usize) {
        if let Some(a) = self.sets.as_mut() {
            a.put(si, act_sets::classify(f, v, self.prog, si));
        }
    }

    /// Rebuilds every slot's membership from empty.
    fn rebuild(&mut self, f: &Facts<'_>, v: &View<'_>, s: usize) {
        if let Some(a) = self.sets.as_mut() {
            a.clear();
            for si in 0..s {
                a.add(si, act_sets::classify(f, v, self.prog, si));
            }
        }
    }
}

/// Re-tests the slots that changed since the last refresh (09 "Incremental
/// behaviour"): those the dirty summary names whose masks meet
/// [`SLOT_INPUTS`], and the `chars` moves. Takes their dirty bits and
/// returns how many it re-tested and whether one is legendary now.
fn retest_changed(
    f: &Facts<'_>,
    sc: &mut [u8],
    dr: &mut gx_state::event::DerivedRegions<'_>,
    take: FacetSet,
    v: &View<'_>,
    (lay, prog, mut act): (Layout, &dyn Program, ActPut<'_, '_>),
) -> (u32, bool) {
    let (mut tested, mut legend) = (0u32, false);
    for k in 0..dr.slot_words() {
        let mut m = dr.take_chars_moved(k);
        let mut d = dr.summary_word(k);
        while d != 0 {
            let b = d.trailing_zeros();
            d &= d - 1;
            if dr.dirty_slot(64 * k + b as usize) & SLOT_INPUTS != 0 {
                m |= 1 << b;
            }
        }
        while m != 0 {
            let si = 64 * k + m.trailing_zeros() as usize;
            m &= m - 1;
            put_slot(sc, lay, si, obj_bits(f, v, prog, si));
            act.put(f, v, si);
            // A changed host re-tests what is attached to it (704.5m to
            // 704.5p): its slot's chain, empty for most slots.
            for x in gx_state::event::emit::chain_of(f.slots, si) {
                put_slot(sc, lay, x, obj_bits(f, v, prog, x));
                tested += 1;
            }
            legend |= legend_key(f, v, si).is_some();
            dr.take_slot(si, take);
            tested += 1;
        }
    }
    (tested, legend)
}

/// Brings the object sets and the legend groups current (09 "Refresh"): a
/// full refresh tests every slot, otherwise only the changed ones. Takes the
/// slot dirty bits it may and returns the summary's object bits.
fn refresh_objects(r: &mut Refresh<'_, '_, '_>, lay: Layout) -> Result<(u32, u32), DeriveError> {
    let s = r.parts.dr.s;
    let v = View {
        n: r.parts.n,
        s,
        generations: &[],
        sba_cand: &[],
        repl_index: &[],
        mana_potential: &[],
        chars: &*r.parts.chars,
        ce_entries: &[],
        trig_index: &[],
        ce_orders: &[],
    };
    let legend_at = lay.seat(SEAT_CHECKS);
    let mut act = ActPut {
        sets: ActSets::new(&mut *r.parts.mana_potential, r.parts.n, s),
        prog: r.prog,
    };
    let (tested, legend) = if r.full {
        let sc = &mut *r.parts.sba_cand;
        if let Some(sets) = sc.get_mut(lay.obj(0)..lay.obj(OBJ_CHECKS)) {
            sets.fill(0);
        }
        // The sets are zero: only the checks a slot meets are written.
        for si in 0..s {
            let mut m = obj_bits(r.facts, &v, r.prog, si);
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
        (s as u32, true)
    } else {
        let take = r.take_slot & SLOT_INPUTS;
        let (tested, now) = retest_changed(
            r.facts,
            r.parts.sba_cand,
            &mut r.parts.dr,
            take,
            &v,
            (lay, r.prog, act),
        );
        // A legendary permanent at the last refresh has a group (09).
        let had = r.parts.sba_cand.get(legend_at + 3).is_some_and(|&c| c != 0);
        (tested, now || had)
    };
    let sc = &mut *r.parts.sba_cand;
    let ret = lay.obj(obj::COMMANDER_RETURN);
    if let Some(set) = sc.get_mut(ret..ret + lay.set_bytes) {
        set.fill(0);
        return_set(r.facts, set);
    }
    if legend {
        let (head, groups) = sc.split_at_mut(legend_at.min(sc.len()));
        let set = head
            .get_mut(lay.obj(obj::LEGEND)..lay.obj(obj::LEGEND + 1))
            .ok_or(DeriveError::Mismatch)?;
        set.fill(0);
        legend_groups(r.facts, &v, groups, set)?;
    }
    let mut summary = 0u32;
    let mut m = OBJ_BUILT;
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
    Ok((summary, tested))
}

/// The refresh `derive` runs (09 "Refresh"): per seat whose dirty facets
/// meet a check's read-set, re-test that check; then take the dirty bits it
/// may. Returns the seats re-tested. A full refresh rebuilds from zero (F5);
/// a region of the wrong length is [`DeriveError::Mismatch`] (F4).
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
    let mut entries = 0;
    for seat in 0..n {
        let dirty = if r.full {
            SEAT_INPUTS
        } else {
            r.parts.dr.dirty_seat(seat) & SEAT_INPUTS
        };
        if dirty == 0 {
            continue;
        }
        let bits = seat_bits(r.facts, seat);
        for chk in SeatCheck::ALL {
            if chk.built() && chk.reads() & dirty != 0 {
                let c = chk as usize;
                if bits & (1 << c) != 0 {
                    masks[c] |= seat_bit(seat);
                } else {
                    masks[c] &= !seat_bit(seat);
                }
            }
        }
        if r.full {
            r.parts.dr.take_seat(seat, r.take_seat);
        } else {
            r.parts.dr.take_seat(seat, dirty & r.take_seat);
        }
        entries += 1;
    }
    if r.full {
        r.parts.sba_cand.fill(0);
    }
    let (objs, tested) = refresh_objects(r, lay)?;
    entries += tested;
    let mut summary = (read_summary(r.parts.sba_cand) & seat_summary_mask()) | objs;
    for chk in SeatCheck::ALL {
        let c = chk as usize;
        if let Some(b) = r.parts.sba_cand.get_mut(lay.seat(c)) {
            *b = masks[c];
        }
        if masks[c] != 0 {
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
pub(crate) fn region_fits(len: usize, s: usize) -> bool {
    Layout::of(len).is_some_and(|l| l.set_bytes * 8 == s)
}

fn read_summary(b: &[u8]) -> u32 {
    let mut w = [0u8; 4];
    if let Some(s) = b.get(0..4) {
        w.copy_from_slice(s);
    }
    u32::from_le_bytes(w)
}

/// A read of a current `sba_cand` (what the `Sba` frame gathers from).
#[derive(Clone, Copy)]
pub struct SbaCand<'a> {
    bytes: &'a [u8],
    lay: Layout,
}

impl SbaCand<'_> {
    /// The summary word: a bit per non-empty SBA check; zero means no action (09).
    pub fn summary(&self) -> u32 {
        read_summary(self.bytes)
    }
    /// The seats that meet `check`, a bit per seat.
    pub fn seats(&self, check: SeatCheck) -> u8 {
        self.bytes[self.lay.seat(check as usize)]
    }
    /// Every seat mask, in [`SeatCheck`] order, with the seat summary bits.
    pub fn seat_sets(&self) -> SeatSets {
        let mut masks = [0u8; SEAT_CHECKS];
        for (c, m) in masks.iter_mut().enumerate() {
            *m = self.bytes[self.lay.seat(c)];
        }
        SeatSets {
            masks,
            summary: self.summary() & seat_summary_mask(),
        }
    }
    /// Object SBA check `check`'s slot set (S bits, little-endian bytes); empty until built.
    pub fn slots(&self, check: usize) -> &[u8] {
        if check >= OBJ_CHECKS {
            return &[];
        }
        let at = self.lay.obj(check);
        &self.bytes[at..at + self.lay.set_bytes]
    }
}

/// Summary bits of the seat checks.
pub const fn seat_summary_mask() -> u32 {
    ((1 << SEAT_CHECKS) - 1) << OBJ_CHECKS
}

/// Pulls `sba_cand` current (refreshing it if stale) and reads it: the
/// `Sba` frame's one call (09 "Flow": pull, then one compare on the summary).
pub fn pull<'d, G, D, P, W>(
    g: &G,
    d: &'d mut D,
    p: &P,
    w: &mut W,
) -> Result<SbaCand<'d>, DeriveError>
where
    G: Source + ?Sized,
    D: Buffer + ?Sized,
    P: Program,
    W: Work + ?Sized,
{
    derive::pull(g, d, p, w, ViewId::SbaCand)?;
    let bytes = d.view().sba_cand;
    let lay = Layout::of(bytes.len()).ok_or(DeriveError::Mismatch)?;
    Ok(SbaCand { bytes, lay })
}
