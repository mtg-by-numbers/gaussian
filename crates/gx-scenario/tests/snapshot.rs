//! `CoreEngine::read` (`run::engine::snapshot`): one read of the whole game,
//! every zone and seat, for a harness that prints every fact
//! (docs/compliance.md). Invented cards only.

gx_alloc::install!();

use gx_scenario::dsl::{self, Zone};
use gx_scenario::run::{CoreEngine, Engine};

const SETUP: &str = "scenario t\ncites 613.1\nsource cr-rule 613.1\nseats 2\nformat duel\n\
def \"Stone Ox\" creature 2/4\n[setup]\nlife p2 7\n\
card p1 battlefield \"Stone Ox\" as @ox tapped counter +1/+1 1\n\
card p2 hand \"Stone Ox\" as @held\n\
card p1 library \"Stone Ox\" as @deep\ncard p1 library \"Stone Ox\" as @top\n\
turn p1 main1 number 3\npriority p1\n";

#[test]
fn a_read_holds_every_zone_and_seat() {
    let sc = dsl::parse(SETUP).expect("parses");
    let mut eng = CoreEngine::new();
    assert!(eng.read().is_none(), "no game before a setup");
    eng.setup(&sc).expect("sets up");
    let r = eng.read().expect("a game").expect("reads");
    assert_eq!((r.seats[0].life, r.seats[1].life), (20, 7));
    assert!(!r.seats[1].left);
    assert_eq!((r.turn, r.active, r.step), (3, 0, "main1"));
    assert_eq!(r.decision, Some((0, "priority")));
    assert_eq!(r.pending_triggers, 0);
    assert_eq!(
        (r.seats[0].library_shuffles, r.seats[1].library_shuffles),
        (0, 0)
    );
    let zone = |z: Zone, s: Option<u8>| {
        r.zones
            .iter()
            .find(|e| e.0 == z && e.1 == s)
            .map(|e| e.2.iter().map(|o| o.handles.join(",")).collect::<Vec<_>>())
            .expect("zone read")
    };
    assert_eq!(
        zone(Zone::Library, Some(0)),
        ["deep", "top"],
        "setup lists the library top first"
    );
    assert_eq!(zone(Zone::Hand, Some(1)), ["held"]);
    assert_eq!(zone(Zone::Battlefield, None), ["ox"]);
    assert!(zone(Zone::Stack, None).is_empty());
    let ox = &r
        .zones
        .iter()
        .find(|e| e.0 == Zone::Battlefield)
        .expect("battlefield")
        .2[0];
    assert!(ox.tapped() && !ox.sick() && !ox.token() && !ox.face_down());
    assert_eq!((ox.owner, ox.controller, ox.damage), (0, 0, 0));
    assert_eq!(ox.counters, [("+1/+1".to_string(), 1)]);
    assert_eq!(ox.types, 1 << 3, "a creature");
    assert_eq!(
        (ox.power, ox.toughness),
        (3, 5),
        "the counter counts (CR 613.4c)"
    );
}
