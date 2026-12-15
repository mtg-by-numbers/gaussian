//! The `ATTACKED_CONTROLLER_THIS_COMBAT` atom (CR 508.7a, 506.4): it holds
//! when the candidate's declared defender (seat plus 1 in the high nibble of
//! `Candidate::defender`) equals the filter context's controller; it is read
//! from the defender word (`reads_defender`) and the designation facet, and it
//! leaves the live `ATTACKING_SEAT` atom reading the low nibble alone. Both
//! atoms, and `COMMANDER`, report the facets they read (`with_reads`).

gx_alloc::install!();

use gx_prog::filter::{self, Atom, Candidate, Filter, FilterCx, atom, cmp, defender, needs};
use gx_prog::op::spec::facet;

fn with(kind: u8, op: u8, value: i16) -> Filter {
    let mut f = Filter::ANY;
    f.atoms[0] = Atom {
        kind,
        cmp: op,
        value,
        clauses: 0xff,
    };
    f.atoms_n = 1;
    f.with_reads()
}

fn cand(declared: u8, live: u8) -> Candidate {
    Candidate {
        defender: u16::from(declared) << defender::DECLARED_SHIFT | u16::from(live),
        ..Candidate::default()
    }
}

fn cx(you: u8) -> FilterCx {
    FilterCx {
        controller: you,
        ..FilterCx::default()
    }
}

#[test]
fn it_holds_when_the_declared_seat_is_the_controller() {
    let f = with(atom::ATTACKED_CONTROLLER_THIS_COMBAT, cmp::EQ, 1);
    assert!(filter::test(&f, &cand(3, defender::NONE), &cx(2)));
    assert!(!filter::test(&f, &cand(3, defender::YOU), &cx(1)));
    assert!(
        !filter::test(&f, &cand(0, defender::YOU), &cx(0)),
        "0: none declared"
    );
    assert!(filter::test(&f, &cand(1, defender::OTHER), &cx(0)));
}

#[test]
fn ne_is_the_complement() {
    let f = with(atom::ATTACKED_CONTROLLER_THIS_COMBAT, cmp::NE, 1);
    assert!(!filter::test(&f, &cand(3, defender::NONE), &cx(2)));
    assert!(filter::test(&f, &cand(0, defender::NONE), &cx(2)));
}

#[test]
fn it_reads_the_defender_word_and_the_designation_facet() {
    let f = with(atom::ATTACKED_CONTROLLER_THIS_COMBAT, cmp::EQ, 1);
    assert!(f.reads_defender());
    assert_ne!(f.needs & needs::DEFENDER, 0);
    assert_ne!(f.ctx_reads & facet::DESIGNATION, 0);
}

/// The live atom ignores the declared nibble.
#[test]
fn the_live_attack_atom_reads_the_low_nibble_alone() {
    let f = with(atom::ATTACKING_SEAT, cmp::EQ, i16::from(defender::YOU));
    assert!(filter::test(&f, &cand(3, defender::YOU), &cx(0)));
    assert!(!filter::test(&f, &cand(3, defender::OTHER), &cx(0)));
}

/// Issue #2235: each atom reports the candidate facts its tester reads, so a
/// view keyed on a filter's read-set re-walks it when they move. The live
/// attack atom reads the combat table (CR 508.1b: `COMBAT`); the commander
/// atom reads the slot's `cmdr` marker (a `DESIGNATION` write) and the token
/// and copy status bits (`CHARS_BASE`; CR 903.3, 903.3a).
#[test]
fn the_seat_and_commander_atoms_report_their_reads() {
    let f = with(atom::ATTACKING_SEAT, cmp::EQ, i16::from(defender::YOU));
    assert_eq!(f.self_reads, facet::COMBAT);
    assert_eq!((f.chars_reads, f.ctx_reads), (0, 0));
    let f = with(atom::COMMANDER, cmp::EQ, 1);
    assert_eq!(f.self_reads, facet::DESIGNATION | facet::CHARS_BASE);
    assert_eq!((f.chars_reads, f.ctx_reads), (0, 0));
}

/// CR 509.1h, 702.49c: `atom::UNBLOCKED` reads `defender::UNBLOCKED`, reports
/// `COMBAT` and `reads_defender()`, and does not perturb `ATTACKING_SEAT`.
#[test]
fn unblocked_atom_reads_bit_and_leaves_attacking_seat_alone() {
    let u = with(atom::UNBLOCKED, cmp::EQ, 1);
    assert!(u.reads_defender());
    assert_eq!(u.self_reads, facet::COMBAT);
    let both = cand(0, defender::YOU | defender::UNBLOCKED);
    assert!(filter::test(&u, &both, &cx(0)));
    assert!(!filter::test(&u, &cand(0, defender::YOU), &cx(0)));
    let seat = with(atom::ATTACKING_SEAT, cmp::EQ, i16::from(defender::YOU));
    assert!(filter::test(&seat, &both, &cx(0)));
}

/// `reads_combat_defender` matches only the three combat-defender atoms and
/// excludes turn-history atoms sharing `needs::DEFENDER`.
#[test]
fn reads_combat_defender_matches_combat_atoms_only() {
    for (kind, val) in [
        (atom::UNBLOCKED, 1),
        (atom::ATTACKING_SEAT, i16::from(defender::YOU)),
        (atom::ATTACKED_CONTROLLER_THIS_COMBAT, 1),
    ] {
        let f = with(kind, cmp::EQ, val);
        assert!(f.reads_defender());
        assert!(f.reads_combat_defender());
        assert!(!f.reads_turn_history());
    }
    for kind in [
        atom::ENTERED_THIS_TURN,
        atom::WAS_DEALT_DAMAGE_THIS_TURN,
        atom::ATTACKED_THIS_TURN,
        atom::DEALT_DAMAGE_THIS_TURN,
    ] {
        let f = with(kind, cmp::EQ, 1);
        assert!(f.reads_defender());
        assert!(!f.reads_combat_defender());
        assert!(f.reads_turn_history());
    }
    assert!(!Filter::ANY.reads_combat_defender());
}

/// CR 508.1b, 506.4c: `ATTACKING_SEAT_OR_WALKER` holds for an attacker of the
/// controller and of a planeswalker the controller controls (`YOUR_WALKER`),
/// not for another seat or a creature that attacks nothing; `NE` is the
/// complement; `ATTACKING_SEAT` (`EQ` you or another seat) is false for a
/// planeswalker's attacker (a creature attacks no player when it attacks a
/// planeswalker).
#[test]
fn the_wider_seat_atom_holds_for_you_and_your_walker() {
    let f = with(atom::ATTACKING_SEAT_OR_WALKER, cmp::EQ, 1);
    for (code, want) in [
        (defender::NONE, false),
        (defender::YOU, true),
        (defender::OTHER, false),
        (defender::YOUR_WALKER, true),
    ] {
        assert_eq!(filter::test(&f, &cand(0, code), &cx(0)), want, "{code}");
        let ne = with(atom::ATTACKING_SEAT_OR_WALKER, cmp::NE, 1);
        assert_eq!(filter::test(&ne, &cand(0, code), &cx(0)), !want, "ne {code}");
    }
    for seat in [defender::YOU, defender::OTHER] {
        let f = with(atom::ATTACKING_SEAT, cmp::EQ, i16::from(seat));
        assert!(!filter::test(&f, &cand(0, defender::YOUR_WALKER), &cx(0)));
    }
}

/// The wider atom reads the defender word, the combat table and the
/// controller of the planeswalker (layer 2), and only it asks for the walker.
#[test]
fn the_wider_seat_atom_reports_its_reads() {
    let f = with(atom::ATTACKING_SEAT_OR_WALKER, cmp::EQ, 1);
    assert!(f.reads_defender() && f.reads_combat_defender() && f.reads_walker());
    assert_eq!(f.self_reads, facet::COMBAT);
    assert_ne!(f.chars_reads, 0);
    let plain = with(atom::ATTACKING_SEAT, cmp::EQ, i16::from(defender::YOU));
    assert!(!plain.reads_walker());
}

/// CR 508.1b, 506.4c, 102.3: `ATTACKING_SEAT_OR_WALKER` with the value `OTHER`
/// holds for an attacker of another seat and of a planeswalker another seat
/// controls (`OTHER_WALKER`), not for the controller or its planeswalker; `NE`
/// is the complement, and the value `YOU` still reads the controller's side.
#[test]
fn the_wider_seat_atom_reads_an_opponent_beside_their_walker() {
    let opp = |c| with(atom::ATTACKING_SEAT_OR_WALKER, c, i16::from(defender::OTHER));
    for (code, want) in [
        (defender::NONE, false),
        (defender::YOU, false),
        (defender::OTHER, true),
        (defender::YOUR_WALKER, false),
        (defender::OTHER_WALKER, true),
    ] {
        assert_eq!(filter::test(&opp(cmp::EQ), &cand(0, code), &cx(0)), want, "{code}");
        assert_eq!(filter::test(&opp(cmp::NE), &cand(0, code), &cx(0)), !want, "ne {code}");
    }
    let you = with(atom::ATTACKING_SEAT_OR_WALKER, cmp::EQ, i16::from(defender::YOU));
    assert!(!filter::test(&you, &cand(0, defender::OTHER_WALKER), &cx(0)));
}

/// `EVENT_OBJECT` (CR 603.2, 608.2h): `EQ` is the object the event names, `NE`
/// is "other than" it; with no such object `EQ` matches nothing and `NE` all.
/// It shares the event-player fill (`reads_event_player`).
#[test]
fn the_event_object_atom_excludes_only_the_events_object() {
    let (eq, ne) = (with(atom::EVENT_OBJECT, cmp::EQ, 1), with(atom::EVENT_OBJECT, cmp::NE, 1));
    assert!(eq.reads_event_player() && ne.needs & needs::EVENT_PLAYER != 0);
    let cx = FilterCx { event_object: 0x0100_0007, ..FilterCx::default() };
    let at = |obj| Candidate { obj, ..Candidate::default() };
    assert!(filter::test(&eq, &at(0x0100_0007), &cx));
    assert!(!filter::test(&eq, &at(0x0100_0008), &cx));
    assert!(!filter::test(&ne, &at(0x0100_0007), &cx));
    assert!(filter::test(&ne, &at(0x0100_0008), &cx));
    let none = FilterCx::default();
    assert!(!filter::test(&eq, &at(0), &none) && filter::test(&ne, &at(0x0100_0007), &none));
}

/// CR 506.7: `atom::HAD_TO_ATTACK` reads `defender::HAD_TO` and nothing else, and
/// a filter with it reads the combat defender word.
#[test]
fn had_to_attack_reads_its_own_bit() {
    let f = with(atom::HAD_TO_ATTACK, cmp::EQ, 1);
    assert!(f.reads_defender() && f.reads_combat_defender() && f.reads_had_to());
    let had = Candidate {
        defender: defender::HAD_TO,
        ..Candidate::default()
    };
    assert!(filter::test(&f, &had, &cx(0)));
    for live in [defender::NONE, defender::YOU, defender::OTHER, defender::UNBLOCKED] {
        assert!(!filter::test(&f, &cand(3, live), &cx(0)));
    }
}
