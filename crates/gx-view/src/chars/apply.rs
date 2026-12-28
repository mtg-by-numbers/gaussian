//! What one layer part writes to one walked entry (CR 613.1 to 613.4).
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md) ("The walk over R").

use super::keyword::PROTECTION_ARG;
use super::*;

/// Engine point (CR 110.3, 112.3): wrong, a resolved effect's record is not
/// applied; only the printed characteristics and statics are read.
#[inline(always)]
pub(super) fn effect_dropped(e: &CeEntry) -> bool {
    (gx_state::mutant::LIVE && gx_state::mutant::on("effects-not-applied"))
        && e.record != ce::NO_RECORD
}

/// Applies part `p` to entry `x`: `ctl` is the effect's controller, `left` the
/// seats that left the game, `regs` a record's registers.
pub(super) fn apply(p: &Part, x: &mut ChEntry, (ctl, left): (u8, u8), regs: Option<[i16; 3]>) {
    let (pp, tt) = match (p.from_regs, regs) {
        (true, Some(r)) => (r[0], r[1]),
        _ => (p.p, p.t),
    };
    let mut s = sig_of(x);
    let types = field(s, sig::TYPES, 16);
    let col = field(s, sig::COLOURS, 8);
    let kw = field(s, sig::KEYWORDS, 48);
    match p.op {
        Op::Control => {
            let seat = match (p.arg, p.from_regs, regs) {
                (_, true, Some(r)) => r[0] as u8,
                (Part::EFFECT_CONTROLLER, _, _) => ctl,
                (a, _, _) => a as u8,
            };
            // CR 800.4a, 800.4b: a control effect for a departed seat changes
            // nothing; keep the prior layer-2 controller.
            if left & seat_bit(seat as usize) != 0 && !super::departed_control_applied() {
                return;
            }
            x.set_controller(seat);
            set_field(&mut s, sig::CTL, 8, seat_bit(seat as usize) as u64);
        }
        Op::AddTypes => {
            becomes_creature(x, p.arg, types);
            types_part(&mut s, p.arg, false);
        }
        Op::SetTypes => types_part(&mut s, p.arg, true),
        // The width takes the supertypes in, which `arg` names above the types.
        Op::RemoveTypes => {
            let t = field(s, sig::TYPES, 24);
            set_field(&mut s, sig::TYPES, 24, t & !p.arg);
        }
        Op::AddColors => set_field(&mut s, sig::COLOURS, 8, colour_byte(col | p.arg)),
        Op::SetColors => {
            // CR 202.2f, 105.3: an effect that sets a colour replaces the old ones.
            let keep = if gx_state::mutant::on("colour-set-keeps-old") {
                col
            } else {
                0
            };
            set_field(&mut s, sig::COLOURS, 8, colour_byte(keep | p.arg));
        }
        Op::AddKeywords if grant_lost(x) => {}
        // Protection's quality rides in `arg` bits 48 to 55 (702.16a).
        Op::AddKeywords => {
            set_field(&mut s, sig::KEYWORDS, 48, kw | p.arg);
            if p.arg & self::kw::PROTECTION != 0 {
                x.protection |= (p.arg >> PROTECTION_ARG) as u8;
            }
        }
        Op::RemoveKeywords => {
            // CR 702.11e: losing hexproof also loses every "hexproof from [quality]".
            let drop = if p.arg & self::kw::HEXPROOF != 0
                && !gx_state::mutant::on("hexproof-loss-keeps-hexproof-from")
            {
                p.arg | self::kw::HEXPROOF_FROM
            } else {
                p.arg
            };
            set_field(&mut s, sig::KEYWORDS, 48, kw & !drop);
            if p.arg & self::kw::PROTECTION != 0 {
                x.protection = 0;
            }
        }
        Op::RemoveAll => remove_all(x, &mut s, kw),
        Op::SetPt => set_size(x, pp, tt, types),
        Op::SetPower => x.power = pp,
        Op::SetToughness => x.toughness = tt,
        Op::ModPt => pump(x, pp, tt),
        // CR 613.4c, 613.8b: each side doubles the value the walk holds for
        // this object, including what the earlier 7c effects made it.
        Op::Double => {
            x.power = x.power.saturating_mul(2);
            x.toughness = x.toughness.saturating_mul(2);
        }
        Op::SetName => set_name(x, p.arg as u32),
        Op::Switch => (x.power, x.toughness) = (x.toughness, x.power),
        // Rules effects: the object's rule bits (CR 613.11).
        // Engine point (CR 701.60c): wrong, a suspect's rule part (`p` 2,
        // `gx_core::control::combat::require::SUSPECT`) sets no rule bit.
        Op::Rule if gx_state::mutant::on("suspect-can-block") && p.p == 2 => {}
        Op::Rule => rules::apply(p, x, &mut s),
        // Sublayer 1a and the subtype parts read the program; never here.
        _ => {}
    }
    x.signature = s.to_le_bytes();
}

/// Layer 7b: power and toughness are these (CR 613.4b), for an object of the card types `types`.
#[inline(always)]
fn set_size(x: &mut ChEntry, power: i16, toughness: i16, types: u64) {
    // Engine point (CR 301.7b): wrong, an artifact that is a creature keeps its printed size
    // against an effect that sets another.
    if gx_state::mutant::LIVE
        && gx_state::mutant::on("vehicle-size-stays-printed")
        && types & u64::from(gx_prog::subtype_kinds::ty::ARTIFACT) != 0
    {
        return;
    }
    (x.power, x.toughness) = (power, toughness);
}

/// Layer 7c: power and toughness change by these (CR 613.4c).
#[inline(always)]
fn pump(x: &mut ChEntry, power: i16, toughness: i16) {
    x.power = x.power.saturating_add(power);
    // Engine point (CR 613.1g): a layer-7 change loses its toughness half.
    if !gx_state::mutant::on("pump-toughness-dropped") {
        x.toughness = x.toughness.saturating_add(toughness);
    }
}

/// Layer 3: the object has this name and no other (CR 612.8, 201.2). Engine point: wrong, a second
/// name stays.
fn set_name(x: &mut ChEntry, name: u32) {
    let kept = if gx_state::mutant::on("set-name-keeps-a-second-name") {
        x.name & 0xFFFF_0000
    } else {
        0
    };
    x.name = kept | name;
}

/// Layer 6 `RemoveAll` (CR 613.1f): the keywords, protection and rule bits go,
/// and the object is marked as having lost all abilities.
fn remove_all(x: &mut ChEntry, s: &mut u128, kw: u64) {
    x.protection = 0;
    set_field(s, sig::KEYWORDS, 48, remove_all_left(kw));
    // CR 113.12: a set colour is not an ability; a mutant strips it too.
    if gx_state::mutant::on("remove-all-strips-set-colours") {
        set_field(s, sig::COLOURS, 8, 0);
    }
    x.flags |= ch_flag::LOST_ALL | ch_flag::LOST_LAYER6;
    // CR 613.1f, 613.7: a rule granted earlier is an ability of layer 6
    // and goes with the rest; no other rule bit is set yet (the rules
    // sweep runs last), and one granted later is set after this part.
    if !gx_state::mutant::on("granted-rule-survives-loss") {
        x.flags &= !ch_flag::RULE_BITS;
    }
}

/// Layer 4's set (`set`) or add of the card types `arg` (bits 16 to 24: the
/// supertypes an add grants) in signature `s` (CR 205.1a, 205.1b). Engine
/// points: wrong, an added card type replaces the old ones, and a set one is
/// added to them.
/// Engine point (CR 301.7b): wrong, a permanent that becomes a creature by
/// a type-adding part (`arg`, its old types `types`) has a 0/0 printed size,
/// not the one it prints.
#[inline(always)]
fn becomes_creature(x: &mut ChEntry, arg: u64, types: u64) {
    if (gx_state::mutant::LIVE && gx_state::mutant::on("vehicle-size-zero"))
        && arg & !types & u64::from(CREATURE) != 0
    {
        (x.power, x.toughness) = (0, 0);
    }
}

fn types_part(s: &mut u128, arg: u64, set: bool) {
    if set && !super::subtype::set_adds() {
        return set_field(s, sig::TYPES, set_types_width(), arg);
    }
    let mut t = field(*s, sig::TYPES, 24);
    if !set && gx_state::mutant::on("type-add-replaces") && arg as u16 != 0 {
        t &= !0xFFFF;
    }
    set_field(s, sig::TYPES, 24, t | arg);
}

/// Engine point (CR 113.10c): a grant that comes after an effect removed all
/// abilities is lost, as if the earlier effect prevailed.
/// The width of the type field a set of card types writes: the card types alone
/// (CR 205.4b); an engine point widens it over the supertypes (wrong).
fn set_types_width() -> u32 {
    if gx_state::mutant::on("set-types-erases-supertypes") {
        24
    } else {
        16
    }
}

fn grant_lost(x: &ChEntry) -> bool {
    x.flags & ch_flag::LOST_ALL != 0 && gx_state::mutant::on("later-grant-lost")
}

/// The keywords left after an effect removes all abilities. Engine point (CR
/// 113.10b): it removes one instance (the lowest keyword) and leaves the rest.
fn remove_all_left(kw: u64) -> u64 {
    if gx_state::mutant::on("remove-all-removes-one-instance") {
        kw & kw.wrapping_sub(1)
    } else {
        0
    }
}

impl Walk<'_, '_> {
    /// The part entry `e` applies, or `None` when it has nothing to write: then
    /// neither its condition nor its count is asked. An effect of several parts
    /// goes on, since a later part reads what its first one fixed (CR 613.6),
    /// and so does a traced walk, which reports every entry.
    pub(super) fn part_reaching(&self, e: &CeEntry) -> Option<Part> {
        let p = ce::entry_part(self.prog, e)?;
        let goes_on = e.flags & flag::MULTI != 0 || self.visit.is_some();
        (goes_on || !self.reaches_none(e, &p)).then_some(p)
    }

    /// Whether `e`, an effect of one part `p`, can have no member in R, told
    /// without its condition, its filter or its count: the one object it names
    /// is not in R, or its scope is filtered and R holds no battlefield slot.
    /// No for a locked set (611.2c), whose members are one intersection anyway.
    fn reaches_none(&self, e: &CeEntry, p: &Part) -> bool {
        if gx_state::event::emit::ce_scope::set(e.scope).is_some() {
            return false;
        }
        let r = self.sets.get(..self.words).unwrap_or(&[]);
        match self.one_object(e, p) {
            Some(one) => !one.is_some_and(|o| derive::has(r, o)),
            None => self.off_field,
        }
    }
}
