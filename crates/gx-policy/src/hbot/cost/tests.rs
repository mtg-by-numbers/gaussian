//! C1 to C5 over hand-built sources; the whole decision is played in `tests/hbot_cost.rs`.

use super::*;
use gx_encode::facts::Spent;

fn seat(life: i32, lands: u16, first_main: bool) -> Seat {
    Seat {
        life,
        lands,
        first_main,
    }
}

/// The points of a free ability that costs `spent` and has `effects`.
fn points(effects: u16, spent: Spent, seat: &Seat) -> Option<i32> {
    let ab = AbilityFacts {
        effects,
        spent,
        ..AbilityFacts::NONE
    };
    besides_mana(&Source::NONE, &ab, seat)
}

/// C1 (CR 118.3): each thing paid lowers the rank, an object most.
#[test]
fn every_part_of_a_cost_has_its_points() {
    let s = seat(40, 9, true);
    let c = Spent::default();
    let draw = ability_effect::DRAW;
    assert_eq!(points(0, c, &s), Some(0), "nothing but mana");
    assert_eq!(points(0, Spent { energy: 4, ..c }, &s), Some(4));
    assert_eq!(points(0, Spent { life: 2, ..c }, &s), Some(2));
    assert_eq!(points(0, Spent { counters: 1, ..c }, &s), Some(1));
    assert_eq!(points(0, Spent { yard: 3, ..c }, &s), Some(3));
    assert_eq!(points(0, Spent { mana: 1, ..c }, &s), Some(1));
    assert_eq!(points(draw, Spent { objects: 1, ..c }, &s), Some(OBJECT));
    assert_eq!(points(draw, Spent { source: true, ..c }, &s), Some(OBJECT));
}

/// C2, C3, C4 (CR 701.21a, 400.7, 119.4).
#[test]
fn a_card_is_not_given_away_for_nothing() {
    let (s, c) = (seat(40, LANDS + 1, true), Spent::default());
    let draw = ability_effect::DRAW;
    let one = Spent { objects: 1, ..c };
    let own = Spent { source: true, ..c };
    assert_eq!(points(ability_effect::BUFF, one, &s), None);
    assert_eq!(points(0, own, &s), None, "its own source, for no mana");
    let mut ab = AbilityFacts {
        spent: own,
        cost: 2,
        ..AbilityFacts::NONE
    };
    assert_eq!(besides_mana(&Source::NONE, &ab, &s), Some(OBJECT), "paid");
    ab.leaves = true;
    assert_eq!(besides_mana(&Source::NONE, &ab, &s), None, "its effect");
    let all = Spent {
        objects: u8::MAX,
        ..c
    };
    assert_eq!(points(draw, all, &s), None);
    let land = Spent { lands: true, ..one };
    assert_eq!(points(draw, land, &s), Some(OBJECT), "one to spare");
    assert_eq!(points(draw, land, &seat(40, LANDS, true)), None);
    let life = Spent { life: 3, ..c };
    assert_eq!(points(draw, life, &seat(LIFE + 4, 9, true)), Some(3));
    assert_eq!(points(draw, life, &seat(LIFE + 3, 9, true)), None);
}

/// C5 (CR 302.6, 702.122a): before combat, and a source that can attack.
#[test]
fn a_vehicle_is_crewed_only_where_it_can_attack() {
    let crew = |rides, sick, first_main| {
        let ab = AbilityFacts {
            crew: Some((0, 3)),
            rides,
            ..AbilityFacts::NONE
        };
        let s = Source {
            sick,
            ..Source::NONE
        };
        besides_mana(&s, &ab, &seat(40, 9, first_main))
    };
    assert_eq!(crew(true, false, true), Some(0));
    assert_eq!(crew(true, false, false), None, "after combat");
    assert_eq!(crew(true, true, true), None, "it came this turn");
    assert_eq!(crew(false, true, false), Some(0), "another ability's cost");
}
