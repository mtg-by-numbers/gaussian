//! A creature with seven kinds of counters dies and its own ability would put them on another
//! (CR 122.8): its last-known row keeps six kinds, so the whole move stops with the `Pool`
//! capacity error. The creature is still there with its counters, nothing waits, and a later
//! death in the same game is as in any other game.

gx_alloc::install!();

use gx_scenario::dsl::{self, Step};
use gx_scenario::run::{CoreEngine, Engine, Observed};

const TEXT: &str = r#"scenario leaving-counters-stop
cites 122.8
source cr-rule 122.8
seats 4
format commander
tag counters trigger oracle multiplayer
def "Stand-in Robot" oracle aa704b26-729a-4d0f-b92d-56aadb1e20b9
def "Stand-in Vole" oracle 14c8f55d-d177-4c25-a931-ebeb9e6062a0

[setup]
card p1 battlefield "Stand-in Robot" as @seven counter +1/+1 1 counter charge 2 counter flying 1 counter lifelink 1 counter oil 3 counter stun 1 counter time 1
card p1 battlefield "Stand-in Robot" as @six counter +1/+1 1 counter charge 2 counter flying 1 counter lifelink 1 counter oil 3 counter stun 1
card p1 battlefield "Stand-in Vole" as @v
card p1 library "Filler Card" x 5
card p2 library "Filler Card" x 5
card p3 library "Filler Card" x 5
card p4 library "Filler Card" x 5
turn p1 main1
priority p1

[actions]
p1 op DESTROY @seven

[expect]
zone @seven battlefield
counter @seven +1/+1 1
counter @seven charge 2
counter @seven flying 1
counter @seven lifelink 1
counter @seven oil 3
counter @seven stun 1
counter @seven time 1
stack 0
events TriggerPend 0
events ZoneMove 0

[actions]
p1 op DESTROY @six
p1 choose target @v
p1 pass
p2 pass
p3 pass
p4 pass

[expect]
zone @six graveyard
counter @v +1/+1 1
counter @v charge 2
counter @v flying 1
counter @v lifelink 1
counter @v oil 3
counter @v stun 1
"#;

#[test]
fn a_seventh_kind_stops_the_move_and_leaves_the_game_as_it_was() {
    if gx_front::ogram::default_dir().is_none() {
        eprintln!("leaving_counters_stop: no .cards/oracle-grammar; skipped");
        return;
    }
    let sc = dsl::parse(TEXT).expect("parses");
    let mut eng = CoreEngine::new();
    eng.setup(&sc).expect("sets up");
    let mut acts = 0;
    for step in &sc.steps {
        match &step.item {
            Step::Act(a) => {
                let r = eng.apply(a);
                acts += 1;
                if acts == 1 {
                    let why = format!("{:?}", r.expect_err("a counted stop"));
                    assert!(why.contains("CapacityExceeded { what: Pool"), "{why}");
                } else {
                    r.expect("applies");
                }
            }
            Step::Expect(e) => {
                let got = eng.observe(e);
                assert!(matches!(got, Observed::Holds), "line {}: {got:?}", step.line);
            }
            Step::Tape(_) => {}
        }
    }
    assert_eq!(acts, 7);
}
