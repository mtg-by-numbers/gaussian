//! `gx-core::control::combat`: DeclareAttackers, DeclareBlockers, CombatDamage (CR 506 to 511).
//!
//! Design: [10-combat.md](../../../../../docs/hld/10-combat.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).
//!
//! The `Step` frame pushes one combat frame per combat step that needs one
//! ([`attack::push`] in the declare attackers step, [`block::push`] in the
//! declare blockers step, [`damage::push`] in the combat damage step) and
//! proposes the end of combat's removals itself ([`end_rows`], CR 511.3).
//! Declarations are one creature per action (D16): an option is offered only
//! when it is legal, every declaration is one `act` call with one
//! `DeclareAttacker` or `DeclareBlocker` row, and the combatant table in the
//! store is the only combat state.
//!
//! Keywords come from the signature's keyword bits (02 "Keyword bits",
//! [`kw`]): haste lifts summoning sickness and defender forbids attacking
//! (702.10, 702.3), vigilance skips the tap (702.20), flying and reach,
//! shadow, horsemanship, fear, intimidate and skulk restrict blocks (702.9,
//! 702.17, 702.28, 702.31, 702.36, 702.13, 702.118), menace needs two
//! blockers (702.111), first and double strike add the first-strike damage
//! step (702.7, 702.4, 510.4), trample assigns the excess to the attacked
//! player or permanent with deathtouch making 1 lethal (702.19, 702.2c).
//! Landwalk (702.14c) refuses blockers of a printed landwalker
//! (`block::can_block`, 10 "Landwalk"). A blocked attacker's controller
//! divides its damage among its blockers, and a trampler's past them, one
//! `Choose` per open amount ([`assign`], 510.1c, 702.19b). Printed trample
//! over planeswalkers (702.19c, 702.19e) spills past a planeswalker's loyalty
//! (or all excess when it left combat) to its controller (`Face::trample_over_planeswalkers`).
//! Not built: flanking, "bands with other", a band's block and damage rules.

use gx_prog::filter::{Filter, FilterCx, atom, blocked_by};
use gx_state::event::EmitStore;
use gx_state::event::emit::{
    COMBAT_ENDS, NO_LKI, Regions, combat_at, combat_blocked_by, combat_header_flag, combat_role,
    left_rows, lki_row_blocked_by, lki_row_blocking, protector_of,
};
use gx_state::event::push_ability::LKI_MASK;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d10_combat::{BlockPair, Combatant};
use gx_state::zone::{self, status};
use gx_view::chars;
pub use gx_view::chars::kw;
use gx_view::derive::Buffer;
use gx_view::derive::ViewId;

use super::{Ctx, GameStore, StepError};

pub(crate) use checks::fill_goaded;
/// The seat the attacker in a slot attacks, as the filter atom reads it
/// (CR 508.1b; `gx_prog::filter::defender`).
pub use defended::defended_of;
pub(crate) use defended::{defender_code, departed_code};

mod afford;
pub(super) use afford::{counted, own, own_size, turns_off};
pub mod assign;
pub mod attack;
mod attack_count;
mod attack_ext;
mod attack_tap;
mod band;
pub mod block;
mod checks;
mod company;
pub(crate) use checks::EFFECT_SLOT;
pub use checks::assigns_none;
pub(crate) use checks::only_these;
pub(in crate::control) use checks::passes_in;
pub mod count;
pub mod damage;
pub mod declared;
pub(crate) mod defended;
mod enlist;
mod exclude;
mod exert;
pub(crate) mod history;
mod pay;
pub(in crate::control) use pay::owed;
pub mod require;
pub(crate) mod reselect;
pub use reselect::{Defender, defenders};
mod rule;
pub mod solver;
mod with_one;

pub use exclude::{can_skip, has_slot, options_excluding, set_slot};

/// Card-type bits of `chars::types` (02-signature order).
pub mod ty {
    /// Artifact (CR 301).
    pub const ARTIFACT: u16 = 1;
    /// Battle (CR 310).
    pub const BATTLE: u16 = 1 << 1;
    /// Creature.
    pub const CREATURE: u16 = 1 << 3;
    /// Planeswalker.
    pub const PLANESWALKER: u16 = 1 << 11;
}

/// Bits of an attack target operand that name a seat; a target operand of
/// [`TARGET_OBJ`] or more names the permanent in slot `t - TARGET_OBJ`.
pub const TARGET_OBJ: u32 = crate::legal::operand::OBJECT_BASE;

/// An action operand: a slot in bits 12 to 23 and a 12-bit second operand
/// (an attack target or an attacker's row).
pub const fn operand(slot: u16, x: u32) -> u32 {
    (slot as u32) << 12 | (x & 0xFFF)
}

/// The slot and second operand of [`operand`].
pub const fn split(arg: u32) -> (u16, u32) {
    ((arg >> 12) as u16, arg & 0xFFF)
}

/// What one battlefield slot is, for a declaration: its current ObjRef,
/// status, controller (layer 2), card types, power and toughness.
#[derive(Clone, Copy, Debug)]
pub struct Unit {
    /// The object.
    pub obj: ObjRef,
    /// Its slot status bits.
    pub status: u16,
    /// Its controller after layer 2 (D12).
    pub controller: u8,
    /// Its battle protector seat (CR 310.9), if any.
    pub protector: Option<u8>,
    /// Card types after layer 4.
    pub types: u16,
    /// Power after layer 7.
    pub power: i16,
    /// Toughness after layer 7.
    pub toughness: i16,
    /// Damage marked.
    pub damage: u16,
    /// Keywords after layer 6 (02 "Keyword bits").
    pub kw: u64,
    /// Colours after layer 5 (02-signature `colours`).
    pub colours: u8,
    /// Colours it has protection from (CR 702.16a; `chars::protection`).
    pub protection: u8,
    /// Block requirements effects set on it (CR 509.1c; `chars::block_reqs`).
    pub block_reqs: u8,
}

impl Unit {
    /// Whether it has any keyword in `mask`.
    pub const fn any(&self, mask: u64) -> bool {
        self.kw & mask != 0
    }

    /// The defending player for an attack on this permanent: its protector if
    /// it is a battle (CR 310.9b, 310.9d), else its controller (planeswalker).
    pub fn defending_seat(&self) -> Option<u8> {
        if self.types & ty::BATTLE != 0 {
            // Engine point (CR 310.9d): wrong, a battle's controller is the
            // defending player.
            if gx_state::mutant::on("battle-controller-defends") {
                return Some(self.controller);
            }
            self.protector
        } else {
            Some(self.controller)
        }
    }

    /// Whether `seat` may attack this planeswalker or battle while the seats
    /// in `live` are in the game (CR 310.5, 310.9b, 508.1b).
    pub fn attackable_by(&self, seat: u8, live: u8) -> bool {
        // Engine point (CR 310.5): wrong, a battle cannot be attacked.
        if gx_state::mutant::on("battle-not-attackable") && self.types & ty::BATTLE != 0 {
            return false;
        }
        // Engine point (CR 310.9b): wrong, a battle's protector may attack it.
        let own = gx_state::mutant::on("protector-may-attack") && self.types & ty::BATTLE != 0;
        self.defending_seat()
            .is_some_and(|d| (d != seat || own) && live & (1 << d) != 0)
    }
}

/// A set of slots as bit words over the eight-seat layout's slots (the most
/// slots any layout has).
pub type SlotSet = [u32; super::activate::SLOT_WORDS];

/// The battlefield's slots as a [`SlotSet`], built from its zone segment:
/// one pass over the permanents, never over every slot.
/// Walking the set with [`members`] keeps ascending slot order, so
/// every list built from it is in the order a slot scan gave.
#[inline(never)]
pub fn field<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> SlotSet {
    let mut set = [0u32; super::activate::SLOT_WORDS];
    let bf = zone::battlefield(cx.layout_seats());
    let r = cx.g.regions();
    for &slot in zone::segment(r.order, r.zones, r.index, bf) {
        if let Some(w) = set.get_mut(slot as usize / 32) {
            *w |= 1 << (slot % 32);
        }
    }
    set
}

/// The slots of `set` at or after `from`, ascending; empty words are skipped
/// whole.
pub fn members(set: &SlotSet, from: usize) -> Members<'_> {
    let w = from / 32;
    let cur = set.get(w).map_or(0, |&b| b & (u32::MAX << (from % 32)));
    Members { set, w, cur }
}

/// The iterator [`members`] returns.
pub struct Members<'a> {
    set: &'a SlotSet,
    w: usize,
    cur: u32,
}

impl Iterator for Members<'_> {
    type Item = usize;
    fn next(&mut self) -> Option<usize> {
        while self.cur == 0 {
            self.w += 1;
            self.cur = *self.set.get(self.w)?;
        }
        let b = self.cur.trailing_zeros() as usize;
        self.cur &= self.cur - 1;
        Some(self.w * 32 + b)
    }
}

/// Pulls `chars` once for a declaration or a damage step (10: inputs are
/// read at fixed points). A failed pull is a counted stall.
pub fn pull<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    cx.pull(ViewId::Chars).map(|_| ())
}

/// Slot `slot` when it is a live, phased-in battlefield permanent.
pub fn unit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: usize,
) -> Option<Unit> {
    let bf = zone::battlefield(cx.layout_seats());
    let (obj, st, dmg, prot) = {
        let r = cx.g.regions();
        let s = r.slots.get(slot)?;
        if s.zone != bf || s.incarnation == 0 || s.status & status::PHASED_OUT != 0 {
            return None;
        }
        (
            ObjRef {
                slot: slot as u16,
                incarnation: s.incarnation,
            },
            s.status,
            s.damage,
            protector_of(s.cmdr),
        )
    };
    let v = cx.d.view();
    let e = chars::get(&v, slot)?;
    Some(Unit {
        obj,
        status: st,
        controller: e.controller(),
        protector: prot,
        types: chars::types(&e),
        power: e.power,
        toughness: e.toughness,
        damage: dmg,
        kw: chars::keywords(&e),
        colours: chars::colours(&e),
        protection: chars::protection(&e),
        block_reqs: chars::block_reqs(&e),
    })
}

/// Slots in the store.
pub fn slots<G: EmitStore>(g: &mut G) -> usize {
    g.regions().slots.len()
}

/// Combatant row `i` while it is in use.
pub fn row<G: EmitStore + ?Sized>(g: &mut G, i: usize) -> Option<Combatant> {
    let r = g.regions();
    if i >= rows(&*r.combat) {
        return None;
    }
    r.combatants.get(i).copied()
}

/// Block pair `i` while it is in use.
pub fn pair<G: EmitStore + ?Sized>(g: &mut G, i: usize) -> Option<BlockPair> {
    let r = g.regions();
    let n = u16_at(&*r.combat, combat_at::N_PAIRS) as usize;
    if i >= n {
        return None;
    }
    r.block_pairs.get(i).copied()
}

/// `Act(BLOCKERS_DECLARED)` flags bit 1: the row reports an effect that added
/// or removed a blocker (CR 509.3e), the count before it in `b` and the count
/// after it in `c`. The declaration's own rows leave it clear.
pub const BLOCKERS_CHANGED: u8 = 2;

/// Rows in use (live and removed).
pub fn rows(header: &[u8]) -> usize {
    u16_at(header, combat_at::N_COMBATANTS) as usize
}

/// Rows in use in `g`'s table.
pub fn n_rows<G: EmitStore + ?Sized>(g: &mut G) -> usize {
    rows(&*g.regions().combat)
}

/// Pairs in use in `g`'s table.
pub fn n_pairs<G: EmitStore + ?Sized>(g: &mut G) -> usize {
    u16_at(&*g.regions().combat, combat_at::N_PAIRS) as usize
}

/// The header's defending-seat mask (CR 506.2).
pub fn defending<G: EmitStore>(g: &mut G) -> u8 {
    g.regions()
        .combat
        .get(combat_at::DEFENDING)
        .copied()
        .unwrap_or(0)
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    match (b.get(at), b.get(at + 1)) {
        (Some(&l), Some(&h)) => u16::from_le_bytes([l, h]),
        _ => 0,
    }
}

/// Whether row `c` is a live creature of `role`. An `ATTACKED` row of a
/// blocking creature is also a `BLOCKER` (CR 506.4d: one row per object, the
/// `BLOCKING` status says the second role).
pub fn is<G: EmitStore + ?Sized>(g: &mut G, c: &Combatant, role: u8) -> bool {
    let Some(s) = gx_state::store::resolve(g.regions().slots, ObjRef::from_u32(c.obj)) else {
        return false;
    };
    let mine = c.flags & combat_role::MASK;
    mine == role
        || (role == combat_role::BLOCKER
            && mine == combat_role::ATTACKED
            && !gx_state::mutant::on("blocker-role-rejects-attacked-row")
            && g.regions()
                .slots
                .get(s as usize)
                .is_some_and(|x| x.status & status::BLOCKING != 0))
}

/// Whether any creature was declared as an attacker this combat or put onto the battlefield
/// attacking (CR 508.8): the header's `ATTACKERS` flag, which stays when the attackers
/// later leave combat (510.4). O(1).
pub fn any_attacker<G: EmitStore>(g: &mut G) -> bool {
    g.regions()
        .combat
        .get(combat_at::FLAGS)
        .is_some_and(|f| f & combat_header_flag::ATTACKERS != 0)
}

/// The seat an attack target names: a seat, a battle's protector (CR 310.9d),
/// or a planeswalker's layer-2 controller (D12, CR 613.1b; F19), `None` once
/// it is gone (CR 506.4c) or a battle has no protector. Reads `chars` as last
/// pulled ([`pull`]); a slot with no entry falls back to the store's controller.
pub fn target_seat<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    n: usize,
    t: u32,
) -> Option<u8> {
    if (t as usize) < n {
        return Some(t as u8);
    }
    defended::permanent_seat(&cx.g.regions(), &cx.d.view(), t).map(|(seat, _)| seat)
}

/// The combat check (CR 506.4, 506.4d, 506.4e; 10 "Combat check"): every
/// live combatant row whose object stopped being a creature, or whose
/// controller changed (an attacker no longer the active seat's, a blocker
/// no longer a defending seat's), and every attacked permanent that is no
/// longer a planeswalker or battle, gets a `RemoveFromCombat`, all in one
/// batch through `act`. Run before each combat damage step's assignment.
/// Returns what the batch did.
pub fn check<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
) -> Result<super::step::Proposed, super::StepError> {
    let rows = n_rows(cx.g);
    if rows == 0 {
        return Ok(super::step::Proposed::Done(0));
    }
    pull(cx)?;
    let active = super::step::active(cx.g);
    let def = defending(cx.g);
    let mut k = 0;
    for i in 0..rows {
        let Some(c) = row(cx.g, i).filter(|c| c.obj != 0) else {
            continue;
        };
        let o = ObjRef::from_u32(c.obj);
        // A phased-out combatant is treated as though it does not exist
        // and leaves combat (CR 506.4, 702.26b):
        // `unit` reads it as absent, so it is tested first.
        let gone = if phased_out(cx.g, o) {
            true
        } else {
            let Some(u) = unit(cx, o.slot as usize).filter(|u| u.obj == o) else {
                continue;
            };
            leaves(&u, c.flags, active, def)
        };
        if gone {
            let ev = gx_state::event::Event::new(gx_state::event::EventKind::RemoveFromCombat, 0)
                .with_a(c.obj);
            super::step::stage(cx, k, ev)?;
            k += 1;
        }
    }
    super::step::propose(cx, at, k)
}

/// Whether live object `o` is phased out (CR 702.26b).
fn phased_out<G: EmitStore>(g: &mut G, o: ObjRef) -> bool {
    g.regions()
        .slots
        .get(o.slot as usize)
        .is_some_and(|s| s.incarnation == o.incarnation && s.status & status::PHASED_OUT != 0)
}

/// Whether combatant `u` with row flags `flags` leaves combat (CR 506.4,
/// 506.4d, 506.4e): not a creature, a controller change, or an attacked
/// permanent no longer a planeswalker or battle.
fn leaves(u: &Unit, flags: u8, active: u8, def: u8) -> bool {
    leaves_as(u.types, u.controller, flags, active, def, u.status)
}

/// Engine point (CR 506.3a): wrong, a noncreature put onto the attack attacks.
#[inline(always)]
pub(crate) fn noncreature_attacks() -> bool {
    gx_state::mutant::on("noncreature-enters-attacking")
}

/// Engine point (CR 506.3b): wrong, a creature under another seat's control put
/// onto the attack attacks.
#[inline(always)]
pub(crate) fn foreign_creature_attacks() -> bool {
    gx_state::mutant::on("foreign-creature-enters-attacking")
}

/// Engine point (CR 506.3e): wrong, a creature put onto the block for another
/// seat blocks.
#[inline(always)]
pub(crate) fn foreign_blocker_blocks() -> bool {
    gx_state::mutant::on("foreign-blocker-blocks")
}

/// [`leaves`] from a combatant's types, controller and slot `status`. An
/// attacked row of an object that is also a blocking creature (`BLOCKING`)
/// leaves only when it is neither (CR 506.4d).
fn leaves_as(types: u16, controller: u8, flags: u8, active: u8, def: u8, status: u16) -> bool {
    let creature = types & ty::CREATURE != 0;
    match flags & combat_role::MASK {
        // Engine points (CR 506.3a, 506.3b, 506.3e): the check keeps a noncreature
        // attacker, a foreign attacker and a blocker of another seat.
        combat_role::ATTACKER => {
            (!creature && !noncreature_attacks())
                || (controller != active && !foreign_creature_attacks())
        }
        combat_role::BLOCKER => {
            !creature || (def & (1u8 << (controller & 7)) == 0 && !foreign_blocker_blocks())
        }
        combat_role::ATTACKED => {
            let blocks =
                creature && status & status::BLOCKING != 0 && def & (1u8 << (controller & 7)) != 0;
            types & (ty::PLANESWALKER | ty::BATTLE) == 0
                && (!blocks || gx_state::mutant::on("attacked-blocker-leaves-combat"))
        }
        _ => false,
    }
}

/// CR 506.4d: whether an attacked row of an object that blocked is no creature
/// any more, so it stops being a blocking creature and stays attacked.
fn stops_blocking(types: u16, flags: u8, status: u16) -> bool {
    flags & combat_role::MASK == combat_role::ATTACKED
        && status & status::BLOCKING != 0
        && types & ty::CREATURE == 0
        // Engine point (CR 506.4d): wrong, it goes on blocking.
        && !gx_state::mutant::on("attacked-blocker-keeps-blocking")
}

/// The seat blocker row `b` defends: the seat its first blocked attacker
/// attacks, as that attacker's row keeps it (CR 508.5, 509.1a).
/// `None` when the row blocks nothing. The first
/// pairs come from `first`, built by one pass over the pairs the first time
/// a blocker asks (#394), or by a scan when more rows are in use than it
/// covers.
fn defended<G: EmitStore>(
    g: &mut G,
    b: usize,
    first: &mut Option<[u16; defended::ROWS]>,
) -> Option<u8> {
    let attacker = {
        let r = g.regions();
        let n = u16_at(&*r.combat, combat_at::N_PAIRS) as usize;
        let pairs = r.block_pairs.get(..n).unwrap_or(&*r.block_pairs);
        if rows(&*r.combat) > defended::ROWS {
            defended::first_scan(pairs, b)?
        } else {
            let t = first.get_or_insert_with(|| {
                let mut t = [defended::NONE; defended::ROWS];
                defended::first_pairs(pairs, &mut t);
                t
            });
            t.get(b).copied().filter(|&a| a != defended::NONE)?
        }
    };
    defended_of(g, attacker)
}

/// The combat check at the end of an `act` batch (10 "Combat check", CR
/// 506.4): `RemoveFromCombat` rows into `out` for every combatant that is
/// phased out, stopped being a creature (or a planeswalker or battle when
/// attacked), is an attacker no longer controlled by the active seat, or a
/// blocker no longer controlled by the seat it defends (a control change
/// between two defending seats included), and a `StopBlock` row for an
/// attacked permanent that only stops blocking. `chars` must be fresh. Returns
/// the rows written; costs one compare when the table is empty.
pub fn removals<G: EmitStore>(
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    out: &mut [gx_state::event::Event],
) -> usize {
    let n = rows(&*g.regions().combat);
    if n == 0 {
        return 0;
    }
    let active = super::step::active(g);
    let def = defending(g);
    let mut first = None;
    let mut k = 0;
    for i in 0..n {
        let Some(c) = g
            .regions()
            .combatants
            .get(i)
            .copied()
            .filter(|c| c.obj != 0)
        else {
            continue;
        };
        let o = ObjRef::from_u32(c.obj);
        let Some(s) = g.regions().slots.get(usize::from(o.slot)).copied() else {
            continue;
        };
        if s.incarnation != o.incarnation {
            continue;
        }
        let gone = s.status & status::PHASED_OUT != 0
            || chars::get(v, usize::from(o.slot)).is_some_and(|e| {
                let ctl = e.controller();
                leaves_as(chars::types(&e), ctl, c.flags, active, def, s.status)
                    || (c.flags & combat_role::MASK == combat_role::BLOCKER
                        && !foreign_blocker_blocks()
                        && defended(g, i, &mut first).is_some_and(|d| d != ctl))
            });
        let row = if gone {
            Some(gx_state::event::Event::new(
                gx_state::event::EventKind::RemoveFromCombat,
                0,
            ))
        } else {
            chars::get(v, usize::from(o.slot))
                .filter(|e| stops_blocking(chars::types(e), c.flags, s.status))
                .map(|_| gx_state::event::Event::new(gx_state::event::EventKind::StopBlock, 0))
        };
        if let (Some(row), Some(slot)) = (row, out.get_mut(k)) {
            *slot = row.with_a(c.obj);
            k += 1;
        }
    }
    k
}

/// One `RemoveFromCombat` row per live combatant, staged from row `from` of
/// `env.staged` (CR 511.3); returns the rows staged. With no combatant, one row takes the left rows
/// away, if there are any.
pub fn end_rows<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    from: usize,
) -> Result<usize, super::StepError> {
    let mut k = 0;
    for i in 0..n_rows(cx.g) {
        let Some(c) = row(cx.g, i) else { continue };
        let live = gx_state::store::resolve(cx.g.regions().slots, ObjRef::from_u32(c.obj));
        if c.obj == 0 || live.is_none() {
            continue;
        }
        // Engine point (CR 509.1g): a blocking creature stays one past the end
        // of the combat phase.
        if gx_state::mutant::on("blockers-outlast-the-combat-phase")
            && is(cx.g, &c, combat_role::BLOCKER)
        {
            continue;
        }
        let ev = gx_state::event::Event::new(gx_state::event::EventKind::RemoveFromCombat, 0)
            .with_a(c.obj)
            .with_flags(COMBAT_ENDS);
        super::step::stage(cx, from + k, ev)?;
        k += 1;
    }
    if k == 0 && left_rows(cx.g.regions().combatants) != 0 {
        let ev = gx_state::event::Event::new(gx_state::event::EventKind::RemoveFromCombat, 0)
            .with_flags(COMBAT_ENDS);
        super::step::stage(cx, from, ev)?;
        k = 1;
    }
    Ok(k)
}

/// [`blocked_by`] bitmask of `c` for `f` in `fx` (stack `q`); one bit test if unused.
#[inline]
pub(crate) fn blocked_by_bits<B: ?Sized>(
    r: &Regions<'_, B>,
    f: &Filter,
    c: u32,
    fx: &FilterCx,
    q: u32,
) -> u8 {
    if f.reads_blocked_by() {
        blocked_by_slow(r, f, c, fx, q)
    } else {
        0
    }
}

#[cold]
#[inline(never)]
fn blocked_by_slow<B: ?Sized>(r: &Regions<'_, B>, f: &Filter, c: u32, fx: &FilterCx, q: u32) -> u8 {
    let mut bits = 0u8;
    for a in f.atoms.iter().take(usize::from(f.atoms_n)) {
        let target = || {
            let i = u8::try_from(a.value).ok()?;
            fx.targets.get(usize::from(i)).map(|&t| (i, t))
        };
        let (bit, blk, src) = match a.kind {
            atom::BLOCKED_BY_SOURCE => (blocked_by::SOURCE, fx.source, true),
            atom::BLOCKED_BY_TARGET => match target() {
                Some((i, t)) => (blocked_by::target(i), t, false),
                None => continue,
            },
            atom::BLOCKING_SOURCE | atom::BLOCKING_EVENT_OBJECT => {
                bits |= blocking_one(r, a.kind, c, fx, q);
                continue;
            }
            atom::BLOCKING_TARGET => {
                bits |= target().map_or(0, |(i, t)| blocking_bit(r, blocked_by::target(i), t, c));
                continue;
            }
            // CR 508.1b: the player itself, not a planeswalker of theirs.
            atom::ATTACKING_EVENT_PLAYER => {
                bits |= attacking_bit(r, fx.event_player, c);
                continue;
            }
            atom::CONVOKED_SOURCE => {
                if super::cast::convoke::convoked_by(r, fx.source, c) {
                    bits |= blocked_by::CONVOKED_SOURCE;
                }
                continue;
            }
            _ => continue,
        };
        if bits & bit == 0
            && blk != 0
            && (if gx_state::store::resolve(r.slots, ObjRef::from_u32(blk)).is_some() {
                combat_blocked_by(r.combat, r.combatants, r.block_pairs, c, Some(blk))
            } else {
                src && combat_blocked_by(r.combat, r.combatants, r.block_pairs, c, None)
                    && has_lki_block(r, q, blk, c)
            })
        {
            bits |= bit;
        }
    }
    bits
}

/// [`blocked_by::SOURCE`] when `c` blocks the one attacker atom `kind` names, the source or the
/// event's object.
fn blocking_one<B: ?Sized>(r: &Regions<'_, B>, kind: u8, c: u32, fx: &FilterCx, q: u32) -> u8 {
    let event = kind == atom::BLOCKING_EVENT_OBJECT;
    let atk = if event { fx.event_object } else { fx.source };
    // CR 608.2h: the source has left, and its blockers are those it had as it left.
    if !event && departed(r, atk) && was_blocking(r, q, atk, c) {
        return blocked_by::SOURCE;
    }
    blocking_bit(r, blocked_by::SOURCE, atk, c)
}

/// [`blocked_by::SOURCE`] when `c` attacks the player `seat` (CR 508.1b).
fn attacking_bit<B: ?Sized>(r: &Regions<'_, B>, seat: u8, c: u32) -> u8 {
    // Engine point (wrong): a creature that attacks any player counts.
    let any = gx_state::mutant::on("attacking-any-player-is-that-player");
    let at = defended::attacked_seat(r, usize::from(ObjRef::from_u32(c).slot));
    u8::from(at.is_some_and(|s| any || s == seat)) * blocked_by::SOURCE
}

/// `bit` when `c` blocks the attacker `atk` (CR 509.1g): the pair [`blocked_by_slow`] reads, the
/// candidate its blocker. An attacker that has left is out of every pair (CR 506.4): of the source,
/// [`was_blocking`] knows them.
fn blocking_bit<B: ?Sized>(r: &Regions<'_, B>, bit: u8, atk: u32, c: u32) -> u8 {
    // Engine point (CR 509.1g): a creature that blocks any attacker counts.
    let any = gx_state::mutant::on("blocking-any-attacker")
        && (r.combatants.iter())
            .any(|x| x.obj == c && x.flags & combat_role::MASK == combat_role::BLOCKER);
    // Engine point (CR 509.1g): the pair is read as "blocked by".
    let (atk, blk) = if gx_state::mutant::on("blocking-read-as-blocked-by") {
        (c, atk)
    } else {
        (atk, c)
    };
    if any || combat_blocked_by(r.combat, r.combatants, r.block_pairs, atk, Some(blk)) {
        bit
    } else {
        0
    }
}

/// The last known row of the departed object `src` that the resolving object `q`, another object
/// on the stack or a waiting trigger holds (CR 113.7a, 608.2h).
fn held_row<B: ?Sized>(
    r: &Regions<'_, B>,
    q: u32,
    src: u32,
) -> Option<gx_state::store::d01_store_identity_zones::Lki> {
    let used = |f: &[u32], i: usize| f.get(i / 32).is_some_and(|w| w & (1 << (i % 32)) == 0);
    let at = |row: usize| {
        used(r.lki_free, row)
            .then(|| r.lki.get(row).copied().filter(|l| l.old == src))
            .flatten()
    };
    let slot_lki = |si: usize| {
        let s = r.slots.get(si).filter(|s| s.stack_source == src)?;
        at(usize::from((s.cast_flags & LKI_MASK).checked_sub(1)?))
    };
    let stk = zone::segment(r.order, r.zones, r.index, zone::stack(r.n));
    (q != 0 && q != src)
        .then(|| gx_state::store::resolve(r.slots, ObjRef::from_u32(q)))
        .flatten()
        .and_then(|si| slot_lki(usize::from(si)))
        .or_else(|| stk.iter().find_map(|&si| slot_lki(usize::from(si))))
        .or_else(|| {
            r.pending.iter().enumerate().find_map(|(i, p)| {
                (used(r.pending_free, i) && p.source == src && p.source_lki != NO_LKI)
                    .then(|| at(usize::from(p.source_lki)))
                    .flatten()
            })
        })
}

fn has_lki_block<B: ?Sized>(r: &Regions<'_, B>, q: u32, src: u32, c: u32) -> bool {
    held_row(r, q, src).is_some_and(|l| {
        let (xs, n, _) = lki_row_blocking(&l, r.lki_spill);
        xs.get(..n).is_some_and(|s| s.contains(&c))
    })
}

/// Whether `o` names an object that is gone.
fn departed<B: ?Sized>(r: &Regions<'_, B>, o: u32) -> bool {
    o != 0 && gx_state::store::resolve(r.slots, ObjRef::from_u32(o)).is_none()
}

/// Whether `c` blocked the departed attacker `atk` as it left (CR 509.1g, 603.10a, 608.2h).
fn was_blocking<B: ?Sized>(r: &Regions<'_, B>, q: u32, atk: u32, c: u32) -> bool {
    // Engine point (wrong): a creature that is no blocker any more was none then.
    let now = gx_state::mutant::on("departed-attackers-blockers-read-now");
    let blocks = |x: &Combatant| x.obj == c && x.flags & combat_role::MASK == combat_role::BLOCKER;
    held_row(r, q, atk).is_some_and(|l| lki_row_blocked_by(&l, r.lki_spill).any(|x| x == c))
        && (!now || r.combatants.iter().any(blocks))
}

/// Stops a filter that asks what its source was blocking, gone with more attackers than its record
/// holds (CR 509.1h, 608.2h): a counted stall of the pool, never an answer with some of them missing.
#[inline]
pub(crate) fn blocked_known<B: ?Sized>(
    r: &Regions<'_, B>,
    f: &Filter,
    q: u32,
    src: u32,
) -> Result<(), gx_state::event::EmitError> {
    if f.reads_blocked_by() && f.holds(atom::BLOCKED_BY_SOURCE) && departed(r, src) {
        return blocked_whole(r, q, src);
    }
    Ok(())
}

#[cold]
#[inline(never)]
fn blocked_whole<B: ?Sized>(
    r: &Regions<'_, B>,
    q: u32,
    src: u32,
) -> Result<(), gx_state::event::EmitError> {
    let cut = held_row(r, q, src).is_some_and(|l| lki_row_blocking(&l, r.lki_spill).2);
    if !cut {
        return Ok(());
    }
    Err(gx_state::event::EmitError::Capacity(
        gx_state::journal::CapacityExceeded {
            what: gx_state::journal::Capacity::Pool,
            need: 1,
            free: 0,
        },
    ))
}

/// The seat the declare attackers step starts priority with: the active seat
/// `a` of `n` (CR 508.2). Engine point (CR 508.2): wrong, the seat after it.
#[inline(always)]
pub(crate) fn priority_from<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    a: u8,
    n: usize,
) -> u8 {
    if gx_state::mutant::on("attackers-priority-to-next")
        && g.regions().turn_plan.cursor == super::step::id::ATTACKERS
    {
        return ((usize::from(a) + 1) % n.max(1)) as u8;
    }
    a
}
