//! Setup-state parsing tests for `gx-oracle::vizier::case`.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_oracle::vizier::case::{Case, read};

const ID1: &str = "00000000-0000-4000-8000-000000000001";
const ID2: &str = "00000000-0000-4000-8000-000000000002";

fn rd(state: &str) -> Result<Case, (Code, &'static str)> {
    let src = format!(
        "compliance = 5;\nid = \"gx.s\";\ncase = \"s\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n{state}\n}}\nactions {{\nA pass priority;\n}}\n"
    );
    read(&src).map_err(|e| (e.code, e.kind))
}

#[test]
fn priority_and_player_setup_fields() {
    let c = rd(
        "turn { number = 2; active = B; phase = precombat_main; step = none; }\n\
         priority { holder = A; started_with = B; passed = [B]; }",
    )
    .unwrap();
    assert_eq!((c.active, c.priority, c.priority_passed), (1, 0, 1));
    let three = rd("player C { life = 20; }\n\
         turn { number = 2; active = B; phase = precombat_main; step = none; }\n\
         priority { holder = A; started_with = B; passed = [B, C]; }")
    .unwrap();
    assert_eq!((three.labels.len(), three.priority_passed), (3, 2));
    for bad in [
        "player C { life = 20; }\nplayer D { life = 20; }\n\
         turn { number = 2; active = C; phase = precombat_main; step = none; }\n\
         priority { holder = A; started_with = C; passed = [C]; }",
        "priority { holder = A; passed = [A]; }",
        "priority { available = never; }",
    ] {
        assert_eq!(rd(bad), Err((Code::Unsupported, "state:priority")));
    }

    // Nobody may act before the opening hands are kept (CR 103.5).
    assert!(rd("priority { available = false; }").unwrap().opening);

    let p = rd(
        "player A { life = 18; counters = {\"poison\": 2, \"energy\": 5, \"rad\": 1}; \
         spells_cast = 3; lands_played = 1; }\n\
         player B { counters = {}; spells_cast = 0; lands_played = 0; }",
    )
    .unwrap();
    assert_eq!((&p.life[..], p.player_counters.len()), (&[(0, 18)][..], 3));
    assert_eq!(
        (&p.spells_cast[..], &p.lands_played[..]),
        (&[(0, 3), (1, 0)][..], &[(0, 1), (1, 0)][..])
    );
    let bad_ctr = rd("player A { counters = {\"charge\": 1}; }");
    assert_eq!(bad_ctr, Err((Code::Unsupported, "state:player")));
    for inv in ["spells_cast = -1;", "lands_played = -1;"] {
        let e = rd(&format!("player A {{ {inv} }}")).unwrap_err();
        assert_eq!(e.0, Code::Invalid);
    }
}

#[test]
fn card_setup_fields_and_refusals() {
    let c = rd(&format!(
        "card oracle \"{ID1}\" as $cmd {{ owner = A; controller = B; zone = battlefield; \
         commander = A; phased_out = true; face = back; controlled_since = 2; counters = {{ charge: 1 }}; }}\n\
         card oracle \"{ID2}\" as $front {{ owner = A; zone = battlefield; \
         phased_out = false; face = front; controlled_since = 0; }}\n\
         card oracle \"{ID2}\" as $q {{ owner = A; zone = battlefield; face = \"back\"; controlled_since = 1; }}\n\
         turn {{ number = 2; active = A; phase = precombat_main; step = none; }}"
    ))
    .unwrap();
    let (a, b, q) = (&c.cards[0], &c.cards[1], &c.cards[2]);
    assert!((a.commander, a.phased_out, a.back_face, a.sick) == (true, true, true, true));
    assert_eq!(a.counters, [("charge".into(), 1)]);
    assert!((b.commander, b.phased_out, b.back_face, b.sick) == (false, false, false, false));
    assert_eq!((q.back_face, q.sick), (true, false));
    let t2 = "turn { number = 2; active = A; phase = precombat_main; step = none; }\n";
    for (pre, body) in [
        ("", "owner = A; zone = battlefield; commander = B;"),
        ("", "owner = A; zone = hand; phased_out = true;"),
        ("", "owner = A; zone = hand; face = back;"),
        (
            t2,
            "owner = B; controller = B; zone = battlefield; controlled_since = 1;",
        ),
        ("", "owner = A; zone = battlefield; controlled_since = 5;"),
    ] {
        let s = format!("{pre}card oracle \"{ID1}\" as $a {{ {body} }}");
        assert_eq!(rd(&s), Err((Code::Unsupported, "state:card")));
    }
}

#[test]
fn turn_upcoming_is_read_as_seats_in_order() {
    let c = rd(
        "player C { life = 20; }\n\
         turn { number = 2; active = B; phase = precombat_main; step = none; upcoming = [A, C, B]; }\n\
         priority { holder = B; started_with = B; passed = []; }",
    )
    .unwrap();
    assert_eq!(c.upcoming, [0, 2, 1]);
    let none = rd("turn { number = 2; active = A; phase = precombat_main; step = none; }").unwrap();
    assert!(none.upcoming.is_empty());
    let bad = rd("turn { number = 2; active = A; phase = precombat_main; step = none; upcoming = [7]; }");
    assert_eq!(bad.map_err(|e| e.0), Err(Code::Invalid));
}
