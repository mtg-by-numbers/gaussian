//! `gx-prog::filter::eval`: the residual-atom evaluation behind
//! [`super::test`] (02 "Algorithms: filter test"): each atom's left value
//! and its comparison with the right side.

use super::{Atom, Candidate, Filter, FilterCx, atom, cmp, defender, sig, turn_history, x};
use super::{NO_DEFENDING, NO_EVENT_PLAYER, NO_PROTECTOR, NO_TARGET_SEAT};
use crate::table::name::shares;

pub(super) fn holds(f: &Filter, a: &Atom, c: &Candidate, cx: &FilterCx) -> bool {
    let Some((v, k)) = lhs(f, a, c, cx) else {
        return false;
    };
    let Some((c, k)) = x::side(a.cmp, k, cx) else {
        return true;
    };
    compare(c, v, k)
}

/// The compare `v code k` for a plain comparison `code`.
pub fn compare(code: u8, v: i16, k: i16) -> bool {
    match code {
        cmp::EQ => v == k,
        cmp::NE => v != k,
        cmp::LT => v < k,
        cmp::LE => v <= k,
        cmp::GT => v > k,
        cmp::GE => v >= k,
        cmp::ODD => v & 1 == 1,
        cmp::EVEN => v & 1 == 0,
        _ => false,
    }
}

/// Whether the candidate bears the name an atom of names asks for (CR 201.2a): of the source's
/// meld partner (CR 701.42b), the source's own (201.5) or the one chosen for it (607.2d), or the card
/// name `value` names (201.4).
fn bears_name(a: &Atom, c: &Candidate, cx: &FilterCx) -> (i16, i16) {
    if a.kind == atom::NAME_IS && a.value == atom::NO_NAME {
        // CR 201.2a: nothing shares "no name", so [`shares`] can't say it.
        return (i16::from(c.name == 0), 1);
    }
    let want = match a.kind {
        atom::MELD_PARTNER => cx.meld_name,
        atom::SOURCE_NAME if a.value == atom::NAME_CHOSEN => cx.chosen_name,
        atom::SOURCE_NAME => cx.source_name,
        _ => u32::from(a.value as u16),
    };
    (i16::from(shares(c.name, want)), 1)
}

/// Whether the candidate has the quality the source chose (CR 607.2d): a card type, or an odd or
/// even mana value, 0 being even (CR 202.3); or whether it is the chosen object, and not a later one in its
/// slot (CR 400.7). With none chosen it has none.
fn has_chosen(a: &Atom, c: &Candidate, cx: &FilterCx) -> bool {
    if a.value == i16::from(atom::quality::PARITY) {
        cx.chosen_parity == c.mana_value & 1
    } else if a.value == i16::from(atom::quality::OBJECT) {
        c.obj != 0 && cx.chosen_object == Some(crate::chosen::tag(c.obj))
    } else {
        ((c.sig >> sig::TYPES) as u16)
            .checked_shr(u32::from(cx.chosen_card_type))
            .is_some_and(|t| t & 1 != 0)
    }
}

/// Whether the candidate has a colour or a card type in common with the earlier
/// target `a.value`, whose low signature word is in `cx.sigs` (CR 105.2, 205.2a).
fn shares_sig(a: &Atom, c: &Candidate, cx: &FilterCx) -> (i16, i16) {
    // CR 105.1, 105.2: a colour in common with the colours among a set of permanents.
    if a.kind == atom::COMMON_COLOUR {
        let mine = (c.sig >> sig::COLOURS) as u32 & atom::SHARED_COLOURS;
        return (i16::from(mine & u32::from(cx.common_colours) != 0), 1);
    }
    if a.kind == atom::SHARES_NAME {
        let named = cx
            .names
            .get(a.value as u16 as usize)
            .is_some_and(|&n| shares(c.name, n));
        return (i16::from(named), 1);
    }
    // CR 205.3m: a creature type in common with the word's first target.
    if a.kind == atom::ALIKE && a.value & atom::OF_CREATURE_TYPE != 0 {
        let of = super::host_ref::SHARES_CREATURE_TYPE;
        return (i16::from(cx.event_ref.holds(of, c)), 1);
    }
    let (shift, bits) = if a.kind == atom::SHARES_COLOUR {
        (sig::COLOURS, atom::SHARED_COLOURS)
    } else if a.value & atom::OF_PERMANENT_TYPE != 0 {
        (sig::TYPES, atom::PERMANENT_TYPES)
    } else {
        (sig::TYPES, atom::SHARED_TYPES)
    };
    let mine = (c.sig >> shift) as u32 & bits;
    let held = cx.sigs.get(usize::from(a.value as u8));
    (
        i16::from(held.is_some_and(|&t| (t >> shift) & bits & mine != 0)),
        1,
    )
}

/// Whether candidate `c` is the host of the earlier target `a.value` names.
fn is_target_host(a: &Atom, c: &Candidate, cx: &FilterCx) -> bool {
    let host = cx.target_hosts.get(a.value as u16 as usize);
    c.obj != 0 && host.is_some_and(|&h| h == c.obj)
}

/// CR 303.4, 701.3a: whether `c` is controlled by the player the source is
/// attached to, a player host (slot `0x8000 | seat`, incarnation 0); owned by them for [`atom::OF_OWNER`].
fn enchanted_player(c: &Candidate, cx: &FilterCx, whose: i16) -> bool {
    let by = if whose == atom::OF_OWNER {
        sig::OWNER
    } else {
        sig::CTL
    };
    let ctl = (c.sig >> by) as u8;
    cx.attached >> 16 == 0
        && cx.attached as u16 & !7 == 0x8000
        && ctl != 0
        && ctl.trailing_zeros() == u32::from(cx.attached as u16 & 7)
}

/// Whether the player the source chose controls `c` (CR 607.2d, 109.4).
fn chosen_players(c: &Candidate, cx: &FilterCx) -> bool {
    let ctl = (c.sig >> sig::CTL) as u8;
    ctl != 0 && ctl.trailing_zeros() == u32::from(cx.chosen_player)
}

/// The arms of [`lhs`] few programs ask, kept out of its body.
#[cold]
#[inline(never)]
fn rare_lhs(a: &Atom, c: &Candidate, cx: &FilterCx) -> Option<(i16, i16)> {
    Some(match a.kind {
        atom::BLOCKED => (i16::from(c.defender & defender::BLOCKED != 0), 1),
        // CR 701.15b.
        atom::GOADED => (i16::from(c.defender & defender::GOADED != 0), 1),
        // CR 208.1, 107.1b: both numbers may be negative.
        atom::POWER_OVER_TOUGHNESS => (c.power.saturating_sub(c.toughness), a.value),
        atom::POWER_PLUS_TOUGHNESS => (c.power.saturating_add(c.toughness), a.value),
        // CR 208.4b.
        atom::BASE_POWER => (c.base_size().0, a.value),
        atom::BASE_TOUGHNESS => (c.base_size().1, a.value),
        atom::POWER_OVER_BASE => (c.power.saturating_sub(c.base_size().0), a.value),
        // CR 506.7: the attacker's row says an effect required it to attack.
        atom::HAD_TO_ATTACK => (i16::from(defender::had_to(c.defender)), 1),
        // CR 508.7a: "attacked you this combat as declared": the declared
        // seat plus 1 is the controller's seat plus 1.
        atom::ATTACKED_CONTROLLER_THIS_COMBAT => (
            i16::from(
                defender::declared(c.defender) != 0
                    && defender::declared(c.defender) == cx.controller.wrapping_add(1),
            ),
            1,
        ),
        // CR 115.3: the candidate is (or is not) the earlier target `value`'s low byte
        // (past `atom::WORD_PLACE`); a target not chosen yet (0) matches nothing.
        atom::TARGET_REF => (
            i16::from(
                c.obj != 0
                    && cx
                        .targets
                        .get(a.value as u8 as usize)
                        .is_some_and(|&t| t == c.obj),
            ),
            1,
        ),
        _ => return None,
    })
}

/// Whether the one seat of the mask `seats` is the player chosen as earlier target `k`.
fn is_target_seat(k: u16, seats: u8, cx: &FilterCx) -> bool {
    (cx.target_seats.get(usize::from(k))).is_some_and(|&s| {
        s != NO_TARGET_SEAT && seats != 0 && seats.trailing_zeros() == u32::from(s)
    })
}

/// Evaluates a per-object this-turn history or inverse attachment atom; `None`
/// for any other atom kind.
#[inline]
fn attached_to_event_player(c: &Candidate, cx: &FilterCx) -> bool {
    cx.event_player != NO_EVENT_PLAYER && c.attached_to == (0x8000 | u32::from(cx.event_player))
}

#[inline]
/// The bit a worn, stack, pair or attached-permanent atom reads (CR 700.9, 301.5, 303.4):
/// the attachment descriptor's atom is one bit, the others name the mask in `value`.
fn worn_bit(a: &Atom, c: &Candidate) -> bool {
    let mask = if a.kind == atom::HAS_ATTACHED {
        super::atom::worn::HAS_ATTACHED
    } else {
        a.value as u8
    };
    c.worn & mask != 0
}

fn extra_lhs(a: &Atom, c: &Candidate, cx: &FilterCx) -> Option<(i16, i16)> {
    match a.kind {
        // CR 301.5, 303.4, 608.2c: candidate is attached to the ability's source.
        atom::ATTACHED_TO_SOURCE => {
            Some((i16::from(cx.source != 0 && c.attached_to == cx.source), 1))
        }
        // CR 603.2, 608.2h: the object the event names, "other than" it under `NE`.
        atom::EVENT_OBJECT => Some((
            i16::from(cx.event_object != 0 && c.obj == cx.event_object),
            1,
        )),
        // CR 301.5, 603.2, 509.3a: candidate is attached to the object the event names.
        atom::ATTACHED_TO_EVENT_OBJECT => Some((
            i16::from(cx.event_object != 0 && c.attached_to == cx.event_object),
            1,
        )),
        // CR 303.4, 603.2: candidate is attached to the player the event names.
        atom::ATTACHED_TO_PLAYER => Some((i16::from(attached_to_event_player(c, cx)), 1)),
        // Checked out-of-line by `gx-core::target` / `gx-view::chars::scope`.
        atom::SEAT_QUALITY | atom::CONTROLLER_HAS => Some((1, 1)),
        // CR 301.5, 303.4, 608.2h: the candidate is the host of target `value`.
        atom::TARGET_HOST => Some((i16::from(is_target_host(a, c, cx)), 1)),
        atom::MELD_PARTNER | atom::NAME_IS | atom::SOURCE_NAME => Some(bears_name(a, c, cx)),
        // CR 301.5, 303.4, 702.151a: candidate is attached to some object.
        atom::ATTACHED_ANY => Some((i16::from(c.attached_to != 0), 1)),
        // CR 301.5, 303.4, 115.3, 608.2c: candidate is attached to target `value`.
        atom::ATTACHED_TO_TARGET => Some((
            i16::from(
                c.attached_to != 0
                    && cx
                        .targets
                        .get(a.value as u16 as usize)
                        .is_some_and(|&t| t == c.attached_to),
            ),
            1,
        )),
        // CR 108.3, 115.1: the candidate's owner is the player chosen as
        // earlier target `value`.
        atom::OWNER_TARGET_PLAYER => {
            let own = (c.sig >> sig::OWNER) as u8;
            Some((i16::from(is_target_seat(a.value as u16, own, cx)), 1))
        }
        // CR 109.4, 115.1: the candidate's controller is the player chosen as
        // earlier target `value`.
        atom::CONTROLLER_TARGET_PLAYER => {
            let ctl = (c.sig >> sig::CTL) as u8;
            Some((i16::from(is_target_seat(a.value as u16 & 0xFF, ctl, cx)), 1))
        }
        // CR 301.5, 608.2h, 205.3m: the host, or a creature type shared with it.
        atom::HOST_REF => Some(super::host_ref::eval(a.value, c, cx)),
        // CR 201.2a, 105.2, 205.2a: a name, a colour or a card type in common with earlier target `value`.
        atom::SHARES_NAME
        | atom::SHARES_COLOUR
        | atom::SHARES_TYPE
        | atom::COMMON_COLOUR
        | atom::ALIKE => Some(shares_sig(a, c, cx)),
        // CR 702.51a: a keyword family of the candidate's face.
        atom::FAMILY => Some((i16::from(super::family::holds(c.family, a.value)), 1)),
        // CR 700.9, 301.5, 303.4: a state of the candidate's attachment chain.
        // CR 113.7, 702.95b: a fact of an object on the stack or of a pair, in the same byte.
        atom::WORN | atom::STACK_FACT | atom::PAIRED | atom::HAS_ATTACHED => {
            Some((i16::from(worn_bit(a, c)), 1))
        }
        // CR 607.2a: the source exiled it.
        // CR 607.2a, 508.1, 120.2a: one bit, since no permanent is a card in exile and no filter asks
        // for two of them.
        atom::EXILED_WITH
        | atom::ATTACKED_LAST_TURN
        | atom::HAS_DEALT
        | atom::DONE_THIS_TURN
        | atom::COMBAT_HISTORY
        | atom::STICKERED => Some((i16::from(c.worn & atom::worn::EXILED_WITH != 0), 1)),
        atom::CHOSEN_QUALITY => Some((i16::from(has_chosen(a, c, cx)), 1)),
        // CR 601.2a, 707.10: the cast-from fact of the facts word.
        atom::WAS_CAST => Some((i16::from(c.was_cast), a.value)),
        // CR 508.1b, 506.4c: the player, or a planeswalker that player controls.
        atom::ATTACKING_SEAT_OR_WALKER if a.value == i16::from(defender::OTHER) => {
            Some((defender::other_or_walker(c.defender), 1))
        }
        atom::ATTACKING_SEAT_OR_WALKER => Some((defender::seat_or_walker(c.defender), 1)),
        // CR 509.1g, 509.1h, 509.2, 603.2, 608.2h: candidate is blocked by, or blocks, the
        // ability's source, or blocks the object, or attacks the player, the event names, or
        // attacks the player the source chose (607.2d).
        atom::BLOCKED_BY_SOURCE
        | atom::BLOCKING_SOURCE
        | atom::BLOCKING_EVENT_OBJECT
        | atom::ATTACKING_EVENT_PLAYER
        | atom::ATTACKING_CHOSEN_PLAYER => {
            Some((i16::from(c.blocked_by & super::blocked_by::SOURCE != 0), 1))
        }
        // CR 509.1g, 509.1h, 509.2, 115.3: candidate is blocked by, or blocks, earlier
        // target `value`.
        atom::BLOCKED_BY_TARGET | atom::BLOCKING_TARGET => Some((
            i16::from(
                u8::try_from(a.value)
                    .is_ok_and(|i| c.blocked_by & super::blocked_by::target(i) != 0),
            ),
            1,
        )),
        // CR 702.51c: candidate convoked the ability's source spell.
        atom::CONVOKED_SOURCE => Some((
            i16::from(c.blocked_by & super::blocked_by::CONVOKED_SOURCE != 0),
            1,
        )),
        atom::DEALT_DAMAGE_TO_PLAYER | atom::COUNTERS_PUT => {
            Some((i16::from(seat_history(a, c)), 1))
        }
        _ => bit_lhs(a, c),
    }
}

/// Evaluates `atom::HOST` (CR 301.5, 303.4, 613), `atom::ARRIVED_THIS_TURN` or a
/// per-object this-turn history atom against `c`; `None` for any other atom kind.
#[inline]
const fn bit_lhs(a: &Atom, c: &Candidate) -> Option<(i16, i16)> {
    // CR 400.7, 404.1: put into its graveyard this turn, from `value`'s zone or any.
    if a.kind == atom::ARRIVED_THIS_TURN {
        let is = super::blocked_by::arrived_is(c.blocked_by, a.value);
        return Some((is as i16, 1));
    }
    if a.kind == atom::HOST {
        let mask = a.value as u8;
        // Both control bits name any controller ("attached to a permanent"): a
        // permanent host has exactly one of them.
        let (ctl, rest) = (mask & atom::host::CONTROL, mask & !atom::host::CONTROL);
        let ok = mask != 0 && c.host & rest == rest && (ctl == 0 || c.host & ctl != 0);
        return Some((ok as i16, 1));
    }
    turn_history_lhs(a.kind, c.turn_history)
}

/// CR 120.3a, 510.2, 122.6, 102.2: whether the candidate's history with players holds what `a`
/// asks of "you", an opponent or anyone.
const fn seat_history(a: &Atom, c: &Candidate) -> bool {
    use atom::{counters_put, player_damage, seat_history as h};
    let (of, who) = if a.kind == atom::COUNTERS_PUT {
        let plus = a.value & counters_put::PLUS_ONE != 0;
        let of = if plus { h::PLUS_ONE } else { h::COUNTERS };
        (of, a.value & counters_put::WHO)
    } else {
        let combat = a.value & player_damage::COMBAT != 0;
        let of = if combat {
            h::COMBAT_DAMAGED
        } else {
            h::DAMAGED
        };
        (of, a.value & player_damage::RELATION)
    };
    let who = match who {
        counters_put::YOU => 0b01,
        counters_put::OPPONENT => 0b10,
        _ => 0b11,
    };
    c.seat_history >> of & who != 0
}

/// Evaluates a per-object this-turn history atom against `c.turn_history`
/// (CR 120.2a, 120.3, 403.4, 508.6); `None` for any other atom kind.
#[inline]
const fn turn_history_lhs(kind: u8, bits: u8) -> Option<(i16, i16)> {
    let mask = match kind {
        atom::WAS_DEALT_DAMAGE_THIS_TURN => turn_history::WAS_DEALT_DAMAGE,
        atom::ATTACKED_THIS_TURN => turn_history::ATTACKED,
        atom::DEALT_DAMAGE_THIS_TURN => turn_history::DEALT_DAMAGE,
        atom::ACTIVATED_THIS_TURN => turn_history::ACTIVATED,
        atom::WAS_DEALT_DAMAGE_BY_SOURCE => turn_history::DAMAGED_BY_SOURCE,
        atom::DEALT_DAMAGE_TO_EVENT_OBJECT => turn_history::DEALT_TO_EVENT,
        atom::CREWED => turn_history::CREWED,
        _ => return None,
    };
    Some(((bits & mask != 0) as i16, 1))
}

/// An atom's left value and its constant right side, `None` for a kind that
/// matches nothing.
#[inline]
pub(super) fn lhs(f: &Filter, a: &Atom, c: &Candidate, cx: &FilterCx) -> Option<(i16, i16)> {
    // A membership atom compares "is a member" (1) with 1.
    Some(match a.kind {
        atom::POWER => (c.power, a.value),
        atom::TOUGHNESS => (c.toughness, a.value),
        // Fits: `mana_value` is a u8 (0..=255).
        atom::MANA_VALUE => (c.mana_value as i16, a.value),
        atom::SUBTYPE | atom::SUBTYPE_IN => (i16::from(f.has_subtype(a, &c.subtypes)), 1),
        atom::SOURCE => (i16::from(cx.source != 0 && c.obj == cx.source), 1),
        // CR 400.7, 400.7e, 704.5d: the new object the source became in its
        // public destination zone, compared by full ObjRef (incarnation
        // included), never by slot alone.
        atom::SOURCE_CARD => (i16::from(cx.source_card != 0 && c.obj == cx.source_card), 1),
        atom::ATTACHED => (i16::from(cx.attached != 0 && c.obj == cx.attached), 1),
        atom::TYPE_ANY => (
            i16::from(((c.sig >> sig::TYPES) as u16 & (a.value as u16)) != 0),
            1,
        ),
        atom::COMMANDER => (i16::from(c.commander), 1),
        // CR 122.1: the count of the kind the atom names, against its
        // threshold (the value's high byte).
        atom::COUNTERS => (c.counters, a.value >> 8),
        // CR 702.29b, 702.77b: a printed ability of a kind in the mask.
        atom::PRINTED => (i16::from(c.printed & a.value as u8 != 0), 1),
        // CR 607.2, 205.3m, 702.73a: the source's choice, read through `cx`;
        // no choice matches nothing (`EQ` false, `NE` true). An object with
        // every creature type (`ALL_CREATURE_SUBTYPE`) matches any chosen
        // creature type.
        atom::CHOSEN_TYPE => (
            i16::from(
                cx.chosen_type != 0
                    && (c.subtypes.contains(&cx.chosen_type)
                        // CR 205.3i, 702.73a: every creature type is no land type.
                        || a.value != atom::LAND_TYPE
                            && c.subtypes.contains(&super::ALL_CREATURE_SUBTYPE)),
            ),
            1,
        ),
        // A colour index is 0 to 4, W U B R G (CR 105.1), the signature's own
        // order; `NO_CHOSEN_COLOUR` is past all five.
        atom::CHOSEN_COLOUR => (
            i16::from(
                cx.chosen_colour < 5
                    && (c.sig >> sig::COLOURS) as u8 & (1u8 << cx.chosen_colour) != 0,
            ),
            1,
        ),
        // CR 607.2d, 109.4: `NO_CHOSEN_PLAYER` is past every seat.
        atom::CHOSEN_PLAYER => (i16::from(chosen_players(c, cx)), 1),
        // Event-group membership is checked by iterating the group run itself;
        // once a member is yielded, this atom trivially passes.
        atom::EVENT_GROUP => (1, 1),
        // CR 310.9e: "the player who protects it" is the battle's protector,
        // never its controller; a candidate with no controller matches no
        // protector.
        atom::PROTECTOR => (
            i16::from(
                cx.protector != NO_PROTECTOR
                    && ((c.sig >> sig::CTL) as u8).trailing_zeros() == u32::from(cx.protector)
                    && (c.sig >> sig::CTL) as u8 != 0,
            ),
            1,
        ),
        // CR 506.2: "controlled by the defending player of the source".
        atom::DEFENDING_PLAYER => (
            i16::from(
                cx.defending != NO_DEFENDING
                    && (c.sig >> sig::CTL) as u8 != 0
                    && ((c.sig >> sig::CTL) as u8).trailing_zeros() == u32::from(cx.defending),
            ),
            1,
        ),
        atom::ENCHANTED_PLAYER => (i16::from(enchanted_player(c, cx, a.value)), 1),
        // CR 603.2: "that player controls", the event's player. With no such player it is 2:
        // not equal to 1, and at least 1 for "the opponent named" before one is (601.2c).
        atom::EVENT_PLAYER if cx.event_player == NO_EVENT_PLAYER => (2, 1),
        atom::EVENT_PLAYER => (
            i16::from(
                (c.sig >> sig::CTL) as u8 != 0
                    && ((c.sig >> sig::CTL) as u8).trailing_zeros() == u32::from(cx.event_player),
            ),
            1,
        ),
        // CR 115.1c: controlled by seat `(controller + offset) % seats` when
        // `offset < seats`; matches nothing when `offset >= seats`.
        atom::SEAT_OFFSET => (
            i16::from(
                cx.seats != 0
                    && u8::try_from(a.value).is_ok_and(|off| {
                        off < cx.seats && {
                            let want = (cx.controller + off) % cx.seats;
                            let ctl = (c.sig >> sig::CTL) as u8;
                            ctl != 0 && ctl.trailing_zeros() == u32::from(want)
                        }
                    }),
            ),
            1,
        ),
        // CR 510.2: one shift and one mask test of the controller's one-hot seat.
        atom::DEALT_TO_CONTROLLER => (
            i16::from((c.sig >> sig::CTL) as u8 as u16 & cx.mark != 0),
            1,
        ),
        // CR 508.1b: the seat the candidate's attacker attacks, 0 when it is
        // not attacking.
        atom::ATTACKING_SEAT => (i16::from(c.defender as u8 & defender::SEAT_MASK), a.value),
        // CR 509.1h, 702.49c: unblocked attacking creature after blockers are
        // declared.
        atom::UNBLOCKED => (i16::from(defender::is_unblocked(c.defender)), 1),
        atom::FACT => (i16::from(c.fact(a.value)), 1),
        atom::BLOCKED
        | atom::GOADED
        | atom::POWER_OVER_TOUGHNESS
        | atom::POWER_PLUS_TOUGHNESS
        | atom::BASE_POWER
        | atom::BASE_TOUGHNESS
        | atom::POWER_OVER_BASE
        | atom::HAD_TO_ATTACK
        | atom::ATTACKED_CONTROLLER_THIS_COMBAT
        | atom::TARGET_REF => return rare_lhs(a, c, cx),
        _ => return extra_lhs(a, c, cx),
    })
}
