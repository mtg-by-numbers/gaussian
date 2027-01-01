//! What each player form means in five positions of a filter, or its refusal: controls, owns,
//! in a zone, attacks, is targeted (outside an attack trigger).

gx_alloc::install!();

use gx_front::{json::parse, lower::filter::filter};
use gx_ir::filter::Filter;

fn run(s: &str) -> Result<String, String> {
    filter(&parse(s.as_bytes()).expect("json")).map(|f| match f {
        Filter::Controller(r) | Filter::Owner(r) | Filter::AttackingPlayer(r) => format!("{r:?}"),
        Filter::Any => "Any".into(),
        Filter::HasTargetPlayer(None) => "None".into(),
        Filter::HasTargetPlayer(Some(r)) => format!("{r:?}"),
        Filter::AllOf(xs) => match xs.as_slice() {
            [Filter::Zone(_), Filter::Owner(r)] => format!("{r:?}"),
            other => format!("{other:?}"),
        },
        other => format!("{other:?}"),
    })
}

#[test]
fn player_forms_match_main_across_all_positions() {
    let j = |k, a: &str| format!(r#"{{"kind":"{k}","args":{a}}}"#);
    let (sr, sz) = (Err("shape:relation"), Err("shape:zone owner"));
    let (sa, st) = (Err("shape:attacking defender"), Err("shape:spell targets players"));
    let (def, aff) = (Err("PlayerRef::DefendingPlayerOf"), Err("shape:affected player"));
    let (you, opp, tgt) = (Ok("You"), Ok("Opponent"), Ok("TargetPlayer(0)"));
    let (me, src, ev) = (r#"{"kind":"AbilityController"}"#, r#"{"kind":"Source"}"#, r#"{"kind":"EventSubject"}"#);
    let t0 = r#"{"kind":"Target","args":{"slot":0,"index":0}}"#;
    let table: [(String, [Result<&str, &str>; 5]); 15] = [
        (j("One", me), [you, you, you, you, you]),
        (j("OpponentsOf", me), [opp, opp, opp, opp, opp]),
        (j("OthersThan", me), [opp, opp, opp, opp, opp]),
        (r#"{"kind":"All"}"#.into(), [
            sr,
            Ok("Any"),
            sz,
            // CR 508.1b: whoever is attacked is you or an opponent.
            Ok("AnyOf([AttackingPlayer(You), AttackingPlayer(Opponent)])"),
            Ok("None"),
        ]),
        (j("One", t0), [tgt, tgt, tgt, sa, st]),
        (j("Targets", "0"), [sr, sr, tgt, sa, st]),
        (j("Union", &format!("[{}]", j("One", t0))), [sr, sr, tgt, sa, st]),
        // CR 603.2, 508.1b: "attacking that player" is the event's player, as "that player controls" is.
        (j("One", ev), [Ok("EventSubject"), sr, Ok("[Zone(Graveyard), Controller(EventSubject)]"), Ok("EventSubject"), st]),
        // CR 108.3, 508.5: a card is owned by the player its source attacks, as a permanent is controlled by them.
        (j("One", &j("DefendingPlayerOf", src)), [Ok("DefendingPlayerOfSource"), Ok("DefendingPlayerOfSource"), def, def, def]),
        // CR 108.3, 303.4: a card is owned by the enchanted player as a permanent is controlled by them.
        (j("One", &j("EnchantedBy", src)), [Ok("EnchantedPlayer"), Ok("EnchantedPlayer"), sz, sa, st]),
        // CR 608.2c, 508.1b: "attacking them" inside a loop over players reads the bound seat.
        (j("One", &j("Bound", "1")), [Ok("Bound(1)"), Ok("Bound(1)"), sz, Ok("Bound(1)"), st]),
        (j("One", &j("ControllerOf", src)), [Ok("ControllerOf(Source)"), sr, sz, sa, st]),
        (j("Intersection", &format!("[{},{}]", j("OthersThan", ev), j("OpponentsOf", me))), [sr, sr, sz, sa, st]),
        (j("One", r#"{"kind":"Affected"}"#), [aff, aff, aff, aff, aff]),
        (j("OpponentsOf", t0), [sr, sr, sz, sa, st]),
    ];
    for (p, want) in table {
        let z = format!(r#"{{"Players":{{"zone":"Graveyard","players":{p}}}}}"#);
        let got = [
            j("ControlledBy", &p),
            j("OwnedBy", &p),
            j("InZone", &z),
            j("AttackingDefender", &format!(r#"{{"Players":{p}}}"#)),
            j("TargetsAny", &j("Players", &p)),
        ]
        .map(|s| run(&s));
        assert_eq!(got, want.map(|r| r.map(str::to_owned).map_err(str::to_owned)), "{p}");
    }
}
