//! The attachment checks of `sba_cand` (CR 704.5m, 704.5n, 704.5p; 09
//! "Read-sets and write-sets": `ATTACH`, `CHARS_TYPES`, `CHARS_ABILITIES`).
//!
//! An attachment's legality reads its host, so a change of the host
//! re-tests the host's attach chain (the slot's `attach_head`, 01): the
//! cost is the host's attachments, zero for a host with none. What kind of
//! attachment an object is (Aura, Equipment, Fortification) comes from its
//! face (`Face::attach`), unless an effect took that subtype away (`lost_kind`).

use super::{Facts, Field, Layout, View, obj, obj_bits, on_battlefield, put_slot, ty};
use crate::ce::part::{Face, Program, attach, copy_val};
use crate::chars::{self, ch_flag};
use crate::derive::seat_bit;
use gx_prog::player_rule::{attached, kind};
use gx_state::event::emit::host_seat;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d11_copy_faces::Patch;

const _: () = assert!(ty::PERMANENT & attach::ENCHANT_PLAYER == 0);

/// Battle, in `chars::types` (02-signature order).
const BATTLE: u16 = 1 << 1;
/// Enchantment.
const ENCHANTMENT: u16 = 1 << 5;
/// Land.
const LAND: u16 = 1 << 8;

/// The bit an illegal attachment of kind `kind` sets: an Aura goes to the
/// graveyard (704.5m); Equipment and Fortifications become unattached
/// (704.5n); anything else attached becomes unattached (704.5p). Engine
/// point `illegal-equipment-to-graveyard` (CR 301.5): wrong, an Equipment
/// goes to the graveyard as an illegal Aura does.
#[inline(always)]
fn illegal(kind: u8) -> u32 {
    match kind {
        attach::AURA => 1 << obj::AURA,
        attach::EQUIPMENT
            if gx_state::mutant::LIVE && gx_state::mutant::on("illegal-equipment-to-graveyard") =>
        {
            1 << obj::AURA
        }
        attach::EQUIPMENT | attach::FORTIFICATION => 1 << obj::EQUIPMENT,
        _ => 1 << obj::UNATTACHABLE,
    }
}

/// The bit an attached object that must become unattached gets (CR 704.5p).
/// Engine point `attached-creature-to-graveyard` (wrong): an attached
/// creature goes to its owner's graveyard as an illegal Aura does.
#[inline(always)]
fn unattach_bit(types: u16) -> u32 {
    if gx_state::mutant::on("attached-creature-to-graveyard") && types & ty::CREATURE != 0 {
        1 << obj::AURA
    } else {
        1 << obj::UNATTACHABLE
    }
}

/// The attachment checks slot `si` (a permanent the checks see, with
/// `chars` entry `e`) meets now.
pub(super) fn bits(
    f: &Facts<'_>,
    v: &View<'_>,
    prog: &dyn Program,
    si: usize,
    e: &gx_state::store::d06_layers::ChEntry,
) -> u32 {
    let Some(s) = f.slots.get(si) else {
        return 0;
    };
    let types = chars::types(e);
    let unattached = s.attached == ObjRef::NONE.to_u32();
    // Only an enchantment can be an Aura: every other unattached object
    // needs no face read (the common case costs one compare).
    if unattached && types & ENCHANTMENT == 0 {
        return 0;
    }
    // The face its copiable values name (CR 707.2, 613.2a; a face-down
    // profile has no attachment kind, 708.2a): the entry in hand.
    let mut face = chars::face_of(prog, e.copy);
    (face.attach, face.enchant) = effective_attach(prog, e, &face);
    let kind = face.attach;
    if unattached {
        return lone_aura(prog, e, kind);
    }
    // CR 704.5p: a battle or creature attached to anything, or an object
    // that is no attachment, becomes unattached. Engine point
    // `battle-stays-attached` (CR 310.10): wrong, a battle is an Equipment.
    let battle_stays = types & BATTLE != 0 && gx_state::mutant::on("battle-stays-attached");
    if battle_stays {
        face.attach = attach::EQUIPMENT;
    }
    let kind = face.attach;
    let creature_aura = kind == attach::AURA && gx_state::mutant::on("aura-creature-enchants");
    if kind == attach::EQUIPMENT
        && types & ty::CREATURE != 0
        && gx_state::mutant::on("equipment-creature-stays")
    {
        return 0;
    }
    if (types & (ty::CREATURE | BATTLE) != 0 && !creature_aura && !battle_stays)
        || kind == attach::NONE
        || lost_kind(prog, e, kind)
    {
        return unattach_bit(types);
    }
    if let Some(seat) = host_seat(s.attached) {
        let n = f.n_seats.min(f.n).min(8);
        // Engine point (CR 704.5m, 800.4a): wrong, a player who left still hosts.
        let live = usize::from(seat) < n
            && (f.left & seat_bit(usize::from(seat)) == 0
                || gx_state::mutant::on("curse-stays-after-player-leaves"));
        return if live && player_host_fits_face(prog, &face, e, seat) {
            0
        } else {
            illegal(kind)
        };
    }
    let host = f
        .resolve(s.attached)
        .filter(|&h| f.slots.get(h).is_some_and(|x| on_battlefield(f, x)));
    let Some(he) = host.and_then(|h| chars::get(v, h)) else {
        return illegal(kind);
    };
    if host.is_some_and(|h| !kept_off(prog, (f.slots, v, f.patches), (si, h), kind))
        && host_fits_face(
            (prog, (v.chars_spill, f.patches)),
            &face,
            e,
            &he,
            host_marks(f, host, chars::protection(&he)),
            Some(si),
        )
    {
        0
    } else {
        illegal(kind)
    }
}

/// The bit of an enchantment attached to nothing, with `chars` entry `e` and a face of kind `kind`: an
/// Aura goes to the graveyard (CR 704.5m). One that an effect made something else is no Aura, also
/// when a later effect makes it an enchantment again (CR 205.1a).
#[inline(always)]
fn lone_aura(prog: &dyn Program, e: &gx_state::store::d06_layers::ChEntry, kind: u8) -> u32 {
    if kind != attach::AURA {
        return 0;
    }
    // Engine point (wrong): the printed kind counts.
    if lost_kind(prog, e, kind) && !gx_state::mutant::on("former-aura-is-an-aura") {
        return 0;
    }
    1 << obj::AURA
}

/// Whether an effect took from the attachment with `chars` entry `e`, whose face
/// is of kind `kind`, the subtype that makes it one (CR 205.1a, 301.5c, 704.5p).
/// An entry whose subtypes no effect changed costs one flag test.
#[inline(always)]
fn lost_kind(prog: &dyn Program, e: &gx_state::store::d06_layers::ChEntry, kind: u8) -> bool {
    e.flags & ch_flag::SUBTYPES != 0 && lost_printed_kind(prog, e, kind)
}

/// [`lost_kind`] for an entry with subtypes of its own. A face that does not
/// print the subtype (an Aura by bestow, CR 702.103b) lost none.
#[cold]
#[inline(never)]
fn lost_printed_kind(
    prog: &dyn Program,
    e: &gx_state::store::d06_layers::ChEntry,
    kind: u8,
) -> bool {
    let name = match kind {
        attach::AURA => "Aura",
        attach::EQUIPMENT => "Equipment",
        attach::FORTIFICATION => "Fortification",
        _ => return false,
    };
    let (card, face) = (copy_val::card(e.copy), copy_val::face(e.copy));
    // Engine point (wrong): the printed kind keeps it attached.
    face & copy_val::PROFILE == 0
        && !gx_state::mutant::on("former-equipment-stays-attached")
        && prog
            .subtypes(card, face)
            .iter()
            .any(|&id| prog.subtype_name(id) == Some(name) && !chars::has_subtype(prog, e, id))
}

/// The entry choice of the host in `slot`, when its protection byte `p` says a
/// quality reads it (CR 607.2, 702.16a): no link row is read for a host
/// without the bit.
fn host_marks(f: &Facts<'_>, slot: Option<usize>, p: u8) -> chars::chosen::Marks {
    if p & chars::PROTECTION_CHOSEN == 0 {
        return chars::chosen::Marks::EMPTY;
    }
    let Some(o) = slot.and_then(|h| {
        let s = f.slots.get(h)?;
        Some(
            ObjRef {
                slot: h as u16,
                incarnation: s.incarnation,
            }
            .to_u32(),
        )
    }) else {
        return chars::chosen::Marks::EMPTY;
    };
    chars::chosen::marks(f, o)
}

/// Whether the attachment with face `f` and `chars` entry `e` may be attached
/// to the permanent with entry `he`: an Aura to what its enchant restriction
/// allows (CR 303.4a), Equipment to a creature (301.5), a Fortification to a
/// land (301.6), and never to a permanent with protection from one of its
/// colours (702.16c, 702.16d). `chosen` is the host's entry choice, read only
/// by a quality that asks for it (607.2). A non-attachment fits nothing. `on` is the slot of an
/// attachment that is on that permanent already: a protection may keep it there (702.16n).
fn host_fits_face(
    (prog, spill): (&dyn Program, chars::ProtectionsGiven<'_>),
    f: &Face,
    e: &gx_state::store::d06_layers::ChEntry,
    he: &gx_state::store::d06_layers::ChEntry,
    chosen: chars::chosen::Marks,
    on: Option<usize>,
) -> bool {
    let ht = chars::types(he);
    let mut cx = gx_prog::filter::FilterCx {
        controller: he.controller(),
        ..Default::default()
    };
    if chars::protection(he) & chars::PROTECTION_CHOSEN != 0 {
        chars::chosen::set_cx(&mut cx, chosen);
    }
    // Engine points (CR 702.16c, 702.16d): wrong, an Aura or an Equipment
    // ignores the host's protection.
    let aura = on.filter(|_| f.attach == attach::AURA).map(|s| s as u16);
    let protected = chars::removes(prog, spill, he, (e, 0), &cx, aura)
        && !(f.attach == attach::AURA && gx_state::mutant::on("protection-lets-auras-stay"))
        && !(f.attach == attach::EQUIPMENT
            && gx_state::mutant::on("protection-lets-equipment-stay"));
    let fits = match f.attach {
        attach::AURA => {
            f.enchant & attach::ENCHANT_PLAYER == 0
                && ht
                    & if f.enchant == 0 {
                        ty::PERMANENT
                    } else {
                        f.enchant
                    }
                    != 0
                && host_controller_fits(prog, e, he)
                && host_filter_fits(prog, e, he)
        }
        // CR 301.5c: an Equipment that is also a creature can't equip a
        // creature unless it has reconfigure (CR 702.151: its face's `enchant`
        // byte holds `CREATURE`; the attach is then legal while it still is one).
        // Engine point `equipment-stays-on-land` (CR 704.5n): wrong, an
        // Equipment stays on a land as a Fortification does.
        attach::EQUIPMENT if gx_state::mutant::on("equipment-stays-on-land") && ht & LAND != 0 => {
            true
        }
        attach::EQUIPMENT => {
            ht & ty::CREATURE != 0
                && (chars::types(e) & ty::CREATURE == 0
                    || f.enchant & ty::CREATURE != 0
                    || gx_state::mutant::on("equipment-creature-equips"))
                // Engine point (CR 301.5): wrong, what it can be attached to is not asked.
                && (host_filter_fits(prog, e, he)
                    || gx_state::mutant::on("equipment-takes-any-creature"))
        }
        // Engine point `fortification-stays-on-nonland` (CR 301.6): wrong, it
        // stays on any permanent.
        attach::FORTIFICATION => {
            ht & LAND != 0 || gx_state::mutant::on("fortification-stays-on-nonland")
        }
        _ => false,
    };
    fits && !protected
}

/// Whether seat `seat` satisfies the Aura's controller/player relation
/// (`Program::enchant_controller`: any, the Aura's controller, or an opponent
/// of the Aura's controller; CR 702.5a, 702.5d, 303.4a).
fn seat_relation_fits(
    prog: &dyn Program,
    e: &gx_state::store::d06_layers::ChEntry,
    seat: u8,
) -> bool {
    use gx_prog::spell::enchant;
    let face = crate::ce::part::copy_val::face(e.copy);
    if face & crate::ce::part::copy_val::PROFILE != 0 {
        return true;
    }
    let card = crate::ce::part::copy_val::card(e.copy);
    match prog.enchant_controller(card, face) {
        enchant::YOU => seat == e.controller(),
        enchant::OPPONENT => seat != e.controller(),
        _ => true,
    }
}

/// Whether the Aura with entry `e` may enchant a permanent with entry `he`
/// by who controls it (CR 702.5a, 303.4a: "enchant creature you control"),
/// relative to the Aura's controller now: a change of either controller can
/// make the attachment illegal (704.5m). One call, only for an Aura.
fn host_controller_fits(
    prog: &dyn Program,
    e: &gx_state::store::d06_layers::ChEntry,
    he: &gx_state::store::d06_layers::ChEntry,
) -> bool {
    seat_relation_fits(prog, e, he.controller())
}

/// Whether the attachment with face `f` and `chars` entry `e` may be attached
/// to live seat `seat` (CR 702.5d, 303.4a): it must be an Aura carrying
/// [`attach::ENCHANT_PLAYER`], and `seat` must satisfy its enchant relation.
/// Caller checks that `seat` is in the game (CR 800.4a).
fn player_host_fits_face(
    prog: &dyn Program,
    f: &Face,
    e: &gx_state::store::d06_layers::ChEntry,
    seat: u8,
) -> bool {
    f.attach == attach::AURA
        && f.enchant & attach::ENCHANT_PLAYER != 0
        && seat_relation_fits(prog, e, seat)
}

/// Whether the Aura with entry `e` may enchant the permanent with entry `he`, or an Equipment that says
/// what it can be attached to may equip it (CR 301.5),
/// by the compiled filter its enchant ability names (CR 702.5a, 303.4a: "enchant
/// tapped creature"), the one the Aura spell's target reads: tested again now,
/// since the host may stop matching (704.5m). True for an Aura with none.
fn host_filter_fits(
    prog: &dyn Program,
    e: &gx_state::store::d06_layers::ChEntry,
    he: &gx_state::store::d06_layers::ChEntry,
) -> bool {
    use crate::ce::part::copy_val;
    if copy_val::face(e.copy) & copy_val::PROFILE != 0 {
        return true;
    }
    let Some(f) = prog.enchant_filter(copy_val::card(e.copy), copy_val::face(e.copy)) else {
        return true;
    };
    if gx_state::mutant::on("enchant-filter-ignored") {
        return true;
    }
    let cx = gx_prog::filter::FilterCx {
        controller: e.controller(),
        ..Default::default()
    };
    gx_prog::filter::test(f, &chars::candidate(prog, he, 0, f, None), &cx)
}

/// Effective attachment kind of `e` with face `face`: the printed one; else,
/// when layer 4 added the subtype, `attach::EQUIPMENT` (CR 301.5, 205.3g,
/// 704.5n, 704.5p) or `attach::AURA` (CR 303.4, 702.5a); and what it enchants. An
/// effect that makes an Aura of an object gives it "enchant creature", also where the
/// ability that does so is not of its own face (CR 113.10).
fn effective_attach(
    prog: &dyn Program,
    e: &gx_state::store::d06_layers::ChEntry,
    face: &Face,
) -> (u8, u16) {
    if face.attach == attach::NONE && e.flags & ch_flag::SUBTYPES != 0 {
        let [equip, aura] = prog.attachment_subtypes();
        if equip != 0 && chars::has_subtype(prog, e, equip) {
            return (attach::EQUIPMENT, face.enchant);
        }
        // Engine point (CR 303.4): wrong, only a printed Aura is one.
        if aura != 0
            && chars::has_subtype(prog, e, aura)
            && !gx_state::mutant::on("made-aura-is-no-aura")
        {
            let hosts = if face.enchant == 0 {
                ty::CREATURE
            } else {
                face.enchant
            };
            return (attach::AURA, hosts);
        }
    }
    (face.attach, face.enchant)
}

/// Whether the attachment with `chars` entry `e` (its face is the one its
/// copiable values name, `e.copy`: CR 707.2, 613.2a, 708.2a) may be attached
/// to the permanent with entry `he` (CR 303.4a, 301.5, 301.6, 702.16c,
/// 702.16d). Shared by the state-based checks and the attach op
/// (`gx-core::exec`, CR 701.3b); `chosen` is the host's entry choice, which a
/// caller with the store reads and a caller without passes as
/// [`Marks::EMPTY`](chars::chosen::Marks::EMPTY).
pub fn host_fits(
    prog: &dyn Program,
    (slots, v, patches): (&[Slot], &View<'_>, &[Patch]),
    (si, h): (usize, usize),
    e: &gx_state::store::d06_layers::ChEntry,
    he: &gx_state::store::d06_layers::ChEntry,
    chosen: chars::chosen::Marks,
) -> bool {
    let mut face = chars::face_of(prog, e.copy);
    (face.attach, face.enchant) = effective_attach(prog, e, &face);
    host_fits_face((prog, (v.chars_spill, patches)), &face, e, he, chosen, None)
        && !kept_off(prog, (slots, v, patches), (si, h), face.attach)
}

/// Whether a [`kind::CANT_BE_ATTACHED`] rule of the permanent in slot `h`, or of something attached to
/// it, keeps the attachment of kind `what` in slot `si` off it (CR 101.2, 303.4c, 301.5c): one flag test
/// in a program where no card prints a ban, for no effect gives such a rule. A source that lost its abilities says nothing (CR 613.1f), nor
/// does one that is phased out (CR 702.26b).
#[inline]
fn kept_off(
    prog: &dyn Program,
    at: (&[Slot], &View<'_>, &[Patch]),
    (si, h): (usize, usize),
    what: u8,
) -> bool {
    prog.rare() & gx_prog::rare::PRINTED_BAN != 0 && kept_off_by(prog, at, (si, h), what)
}

/// [`kept_off`] for a program with a ban.
#[cold]
#[inline(never)]
fn kept_off_by(
    prog: &dyn Program,
    (slots, v, patches): (&[Slot], &View<'_>, &[Patch]),
    (si, h): (usize, usize),
    what: u8,
) -> bool {
    let bit = match what {
        attach::AURA => attached::AURA,
        attach::EQUIPMENT => attached::EQUIPMENT,
        _ => return false,
    };
    let copies = chars::copies(v.ce_orders);
    let says = |x: usize, of: u8| {
        slots.get(x).is_some_and(|s| {
            chars::flags_at(v.chars, x) & ch_flag::LOST_ALL == 0
                && chars::ability_faces(prog, (copies, patches), s, v.chars, x).any(
                    |(card, face)| {
                        prog.player_rules(card, face).iter().any(|r| {
                            r.what() == kind::CANT_BE_ATTACHED
                                && r.n & bit != 0
                                && r.n & attached::OF_HOST == of
                        })
                    },
                )
        })
    };
    // Engine point (CR 303.4c, 704.5m, 704.5n): wrong, no permanent keeps an attachment off.
    !gx_state::mutant::on("attach-ban-unread")
        && (says(h, 0)
            || gx_state::event::emit::attachments(slots, h)
                .any(|x| x != si && says(x, attached::OF_HOST)))
}

/// Re-tests what is attached to the host of the changed attachment in slot `si`: the change may be of
/// one that keeps the others off ([`kept_off`]). Only for a program with a ban.
#[cold]
#[inline(never)]
pub(super) fn retest_siblings(
    f: &Facts<'_>,
    sc: &mut [u8],
    v: &View<'_>,
    (lay, prog): (Layout, &dyn Program),
    si: usize,
    live: &mut u32,
) -> u32 {
    let Some(host) = f.slots.get(si).and_then(|s| f.resolve(s.attached)) else {
        return 0;
    };
    let mut tested = 0u32;
    for x in gx_state::event::emit::attachments(f.slots, host).filter(|&x| x != si) {
        let b = obj_bits(f, v, prog, x);
        put_slot(sc, lay, x, b, *live);
        *live |= b;
        tested += 1;
    }
    tested
}

/// Whether the attachment with `chars` entry `e` may be attached to live seat
/// `seat` (CR 702.5d, 303.4a, 303.4f, 303.4j). Shared by the state-based
/// checks, the attach op and entering-Aura choices.
pub fn player_host_fits(
    prog: &dyn Program,
    e: &gx_state::store::d06_layers::ChEntry,
    seat: u8,
) -> bool {
    player_host_fits_face(prog, &chars::face_of(prog, e.copy), e, seat)
}

/// When a seat's `SEAT_STATUS` changed (`SeatLeaves` or its rollback),
/// re-tests any phased-in battlefield slot whose `attached` names a player
/// host (CR 704.5m, 800.4a). Keeps incremental refresh equal to a full
/// recompute on a bare `SeatLeaves` emit and across rollback.
pub(super) fn retest_player_hosts(
    f: &Facts<'_>,
    sc: &mut [u8],
    v: &View<'_>,
    lay: Layout,
    prog: &dyn Program,
    live: &mut u32,
) -> u32 {
    let mut tested = 0u32;
    for si in Field::of(f).slots() {
        let Some(s) = f.slots.get(si) else {
            continue;
        };
        if on_battlefield(f, s) && host_seat(s.attached).is_some() {
            let b = obj_bits(f, v, prog, si);
            put_slot(sc, lay, si, b, *live);
            *live |= b;
            tested += 1;
        }
    }
    tested
}
