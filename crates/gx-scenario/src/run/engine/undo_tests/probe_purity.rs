//! Purity of `would_auto_take_given`: whole state bytes, journal length, open
//! marks, random numbers and log must be identical before and after the probe
//! across five board shapes (plain, replacement on the spell, permission used
//! up, cast that cannot be begun, and face-down cast).

use super::*;
use gx_state::event::emit::cast_as;

const GIVER: &str = "53716e0b-4d4e-40b0-8370-38e11f73d195";
const ENCH: &str = "e3886fe8-9b76-4613-8891-4ec74657c087";
const FOREST: &str = "b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6";
const ATTRACTION: &str = "2155f3d8-c876-42bc-b546-a476425a4133";
const EXILE_PLOT: &str = "49d6a9be-1d10-4ce4-afa3-aa637f39b898";
const GRAVE_PERMIT: &str = "304c194f-fa0b-42e5-93ca-8c587181d33c";
const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";
const MORPH: &str = "11a163cc-ade3-4b55-b50e-3b3bf7e1962c";

/// Asserts that probing `would_auto_take_given` leaves state bytes, journal
/// length, open marks, random numbers and the scenario log unchanged.
fn assert_probe_pure(
    e: &mut CoreEngine,
    seat: u8,
    handle: &str,
    fm: (u8, u8),
    want: bool,
    label: &str,
) {
    let bytes_before = save(e);
    let (journal_before, marks_before, rng_before, log_before) = {
        let g = four(e);
        (
            g.g.mark_buffer.head(),
            g.g.mark_buffer.open_marks(),
            format!("{:?}", g.tape),
            format!("{:?}", g.log),
        )
    };

    let got = e
        .would_auto_take_given(seat, handle, fm)
        .expect("a running game")
        .expect("a pure probe");

    let bytes_after = save(e);
    let (journal_after, marks_after, rng_after, log_after) = {
        let g = four(e);
        (
            g.g.mark_buffer.head(),
            g.g.mark_buffer.open_marks(),
            format!("{:?}", g.tape),
            format!("{:?}", g.log),
        )
    };

    assert_eq!(got, want, "{label}: probe answer");
    assert_eq!(
        bytes_before,
        bytes_after,
        "{label}: state bytes changed:\n{}",
        differences(&bytes_before, &bytes_after),
    );
    assert_eq!(
        journal_before, journal_after,
        "{label}: journal length changed"
    );
    assert_eq!(marks_before, marks_after, "{label}: open marks changed");
    assert_eq!(rng_before, rng_after, "{label}: random numbers changed");
    assert_eq!(log_before, log_after, "{label}: log changed");
}

fn setup_board(src: &str) -> Option<CoreEngine> {
    let sc = dsl::parse(src).expect("scenario parses");
    let (mut e, acts, _) = game(&sc)?;
    for a in acts {
        e.apply(a).expect("setup action");
    }
    Some(e)
}

#[test]
fn probe_is_pure_on_plain_cast() {
    let src = format!(
        "scenario probe-plain
cites 118.9
source cr-rule 118.9
seats 4
format commander
def \"Giver\" oracle {GIVER}
def \"Spell\" oracle {ENCH}

[setup]
card p1 battlefield \"Giver\" as @giver
card p1 hand \"Spell\" as @spell
card p1 library \"Filler Card\" x 8
card p2 library \"Filler Card\" x 8
card p3 library \"Filler Card\" x 8
card p4 library \"Filler Card\" x 8
turn p1 main1
priority p1
"
    );
    let Some(mut e) = setup_board(&src) else {
        return;
    };
    assert_probe_pure(&mut e, 0, "spell", (0, 0), true, "plain");
}

#[test]
fn probe_is_pure_when_replacement_redirects_spell() {
    let src = format!(
        "scenario probe-replacement-on-spell
cites 718.6
source cr-rule 718.6
seats 4
format commander
def \"Giver\" oracle {GIVER}
def \"Ride\" oracle {ATTRACTION}
def \"Release\" oracle {EXILE_PLOT}

[setup]
card p1 battlefield \"Giver\" as @giver
card p1 battlefield \"Ride\" as @a
card p1 hand \"Release\" as @s
mana p1 {{U}}{{C}}{{C}}
card p1 library \"Filler Card\" x 8
card p2 library \"Filler Card\" x 8
card p3 library \"Filler Card\" x 8
card p4 library \"Filler Card\" x 8
turn p1 main1
priority p1

[actions]
p1 cast @s target @a
p1 pass
p2 pass
p3 pass
p4 pass
"
    );
    let Some(mut e) = setup_board(&src) else {
        return;
    };
    // Plotted cast of an Attraction from exile: PushSpell becomes a ZoneMove
    // replaced by CR 718.6 (junkyard), closing the inner Cast frame.
    assert_probe_pure(&mut e, 0, "a", (2, 12), false, "replacement on spell");
}

#[test]
fn probe_is_pure_when_permission_is_used_up() {
    let src = format!(
        "scenario probe-permission-used-up
cites 601.3
source cr-rule 601.3
seats 4
format commander
def \"Giver\" oracle {GIVER}
def \"Permit\" oracle {GRAVE_PERMIT}
def \"Creature\" oracle {BEAR}

[setup]
card p1 battlefield \"Giver\" as @giver
card p1 battlefield \"Permit\" as @permit
card p1 graveyard \"Creature\" as @card
mana p1 {{1}}{{G}}
card p1 library \"Filler Card\" x 8
card p2 library \"Filler Card\" x 8
card p3 library \"Filler Card\" x 8
card p4 library \"Filler Card\" x 8
turn p1 main1
priority p1
"
    );
    let Some(mut e) = setup_board(&src) else {
        return;
    };
    // Cast from graveyard via once-per-turn permission (face 8, mode 15):
    // begin::open calls top_permit::burn under the mark.
    assert_probe_pure(&mut e, 0, "card", (8, 15), false, "permission used up");
}

#[test]
fn probe_is_pure_when_cast_cannot_be_begun() {
    let src = format!(
        "scenario probe-cannot-begin
cites 601.2
source cr-rule 601.2
seats 4
format commander
def \"Giver\" oracle {GIVER}
def \"Land\" oracle {FOREST}

[setup]
card p1 battlefield \"Giver\" as @giver
card p1 hand \"Land\" as @land
card p1 library \"Filler Card\" x 8
card p2 library \"Filler Card\" x 8
card p3 library \"Filler Card\" x 8
card p4 library \"Filler Card\" x 8
turn p1 main1
priority p1
"
    );
    let Some(mut e) = setup_board(&src) else {
        return;
    };
    assert_probe_pure(&mut e, 0, "land", (0, 0), false, "cannot begin");
}

#[test]
fn probe_is_pure_on_face_down_cast() {
    let src = format!(
        "scenario probe-face-down
cites 702.37c
source cr-rule 702.37c
seats 4
format commander
def \"Giver\" oracle {GIVER}
def \"Morph\" oracle {MORPH}

[setup]
card p1 battlefield \"Giver\" as @giver
card p1 hand \"Morph\" as @morph
mana p1 {{3}}
card p1 library \"Filler Card\" x 8
card p2 library \"Filler Card\" x 8
card p3 library \"Filler Card\" x 8
card p4 library \"Filler Card\" x 8
turn p1 main1
priority p1
"
    );
    let Some(mut e) = setup_board(&src) else {
        return;
    };
    assert_probe_pure(
        &mut e,
        0,
        "morph",
        (0, cast_as::FACE_DOWN),
        false,
        "face-down cast",
    );
}
