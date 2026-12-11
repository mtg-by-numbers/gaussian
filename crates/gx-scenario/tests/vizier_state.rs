//! End-to-end setup-state tests for `gx-scenario` and `gx-scenario::vizier`.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::dsl::{self, Action, Arg, Seat, Verb, Zone};
use gx_scenario::run::{CoreEngine, Engine};
use gx_scenario::vizier::answer;
use gx_state::zone::status::TRANSFORMED;

const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";
const FOREST: &str = "5f0d3be8-e63e-4ade-ae58-6b0c14f2ce6d";

fn run_once(state: &str, actions: &str) -> (Code, String) {
    let src = format!(
        "compliance = 5;\nid = \"gx.s\";\ncase = \"s\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n{state}\n}}\nactions {{\n{actions}\n}}\n"
    );
    let (code, out) = answer(src.as_bytes());
    (code, String::from_utf8(out).unwrap())
}

fn check(state: &str, actions: &str, want: &str) {
    let (code, out) = run_once(state, actions);
    assert_eq!(code, Code::Legal, "{out}");
    let (c2, again) = run_once(state, &format!("{actions}\ncheckpoint;\nassert_replay;"));
    assert_eq!(c2, Code::Legal, "{again}");
    let a = again.lines().filter(|l| !l.starts_with("action["));
    assert!(a.eq(out.lines().filter(|l| !l.starts_with("action["))));
    for w in want.split('|') {
        assert!(out.contains(&format!("{w};\n")), "{w} missing from\n{out}");
    }
}

fn eng_of(src: &str) -> CoreEngine {
    let sc = dsl::parse(src).unwrap();
    let mut eng = CoreEngine::new();
    eng.setup(&sc).unwrap();
    eng
}

#[test]
fn dsl_setup_state_fields() {
    let mut e1 = eng_of(
        "scenario p\ncites 117.4\nsource cr-rule 117.4\nseats 2\n[setup]\nturn p2 main1 number 2\npriority p1 passed 1\n",
    );
    let pass = Action {
        seat: Seat(0),
        verb: Verb::Pass,
        args: vec![],
    };
    e1.apply(&pass).unwrap();
    assert_eq!(e1.read().unwrap().unwrap().step, "begin-combat");

    let mut eng = eng_of(
        "scenario f\ncites 122.1 305.2 702.26 712.9 712.11 903.3\nsource cr-rule 712.11\nseats 2\n\
         def \"Sunlit\" creature 2/2 back \"Moonlit\" layout transforming\ndef \"Moonlit\" creature 4/4\n\
         def \"Split\" instant cost {0} back \"Glade\" layout modal\ndef \"Glade\" land\n\
         def \"Envoy\" legendary creature 2/2\ndef \"Plot\" land\n[setup]\n\
         poison p1 3\nenergy p2 4\nrad p1 2\nspells-cast p1 2\nlands-played p1 1\n\
         card p1 battlefield \"Sunlit\" as @t back-face\ncard p1 battlefield \"Split\" as @m back-face\n\
         card p1 battlefield \"Envoy\" as @c controller p2 commander phased-out\n\
         card p1 hand \"Plot\" as @l\nturn p1 main1 number 2\npriority p1\n",
    );
    let r = eng.read().unwrap().unwrap();
    let (s0, s1) = (r.seats[0], r.seats[1]);
    assert_eq!(
        (s0.poison, s0.rad, s1.energy, s0.casts, s0.lands),
        (3, 2, 4, 2, 1)
    );
    let bf = &r.zones.iter().find(|z| z.0 == Zone::Battlefield).unwrap().2;
    let at = |h: &str| {
        bf.iter()
            .find(|o| o.handles.iter().any(|x| x == h))
            .unwrap()
    };
    let (t, m, c) = (at("t"), at("m"), at("c"));
    assert_eq!(
        (t.power, t.toughness, t.status & TRANSFORMED != 0),
        (4, 4, true)
    );
    assert_eq!((m.types & (1 << 8) != 0, m.status & TRANSFORMED), (true, 0));
    assert_eq!((c.controller, c.phased_out()), (1, true));
    let play = Action {
        seat: Seat(0),
        verb: Verb::Play,
        args: vec![Arg::Handle("l".into())],
    };
    assert!(eng.apply(&play).is_err());

    let bad = dsl::parse("scenario b\ncites 712.1\nsource cr-rule 712.1\nseats 2\ndef \"Cub\" creature 2/2\n[setup]\ncard p1 battlefield \"Cub\" as @c back-face\nturn p1 main1\n").unwrap();
    assert!(CoreEngine::new().setup(&bad).is_err());
}

#[test]
fn tie_battlefield_timestamps_removes_both_initial_world_permanents() {
    let src = "scenario w\ncites 704.5k 205.4f\nsource cr-rule 704.5k\nseats 2\n\
         def \"Tide Standard\" world enchantment\n\
         def \"Ember Standard\" world enchantment\n\
         [setup]\n\
         card p1 battlefield \"Tide Standard\" as @first\n\
         card p2 battlefield \"Ember Standard\" as @second\n\
         turn p1 main1\npriority p1\n";
    let pass = Action {
        seat: Seat(0),
        verb: Verb::Pass,
        args: vec![],
    };
    let zone_of = |eng: &mut CoreEngine, h: &str| {
        let r = eng.read().unwrap().unwrap();
        r.zones
            .iter()
            .find(|(_, _, objs)| objs.iter().any(|o| o.handles.iter().any(|x| x == h)))
            .map(|(z, owner, _)| (*z, *owner))
            .unwrap()
    };

    // Without tying, scenario setup preserves declaration timestamp order.
    let mut ordered = eng_of(src);
    ordered.apply(&pass).unwrap();
    assert_eq!(zone_of(&mut ordered, "first"), (Zone::Graveyard, Some(0)));
    assert_eq!(zone_of(&mut ordered, "second"), (Zone::Battlefield, None));

    // With tied initial timestamps, CR 704.5k puts both into their owners' graveyards.
    let mut tied = eng_of(src);
    tied.tie_battlefield_timestamps();
    tied.apply(&pass).unwrap();
    assert_eq!(zone_of(&mut tied, "first"), (Zone::Graveyard, Some(0)));
    assert_eq!(zone_of(&mut tied, "second"), (Zone::Graveyard, Some(1)));
}

#[test]
fn vizier_setup_state_end_to_end() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    check(
        "turn { number = 2; active = B; phase = precombat_main; step = none; }\npriority { holder = A; started_with = B; passed = [B]; }",
        "A pass priority;",
        "turn.active_player = B|turn.step = beginning_of_combat|priority.holder = B",
    );
    let ps = format!(
        "player A {{ counters = {{\"poison\": 2, \"energy\": 3, \"rad\": 1}}; spells_cast = 2; lands_played = 1; }}\ncard oracle \"{FOREST}\" as $land {{ owner = A; zone = hand; }}"
    );
    check(
        &ps,
        "A pass priority;",
        "A.spells_cast = 2|A.lands_played = 1|A.counter[\"energy\"] = 3|A.counter[\"poison\"] = 2|A.counter[\"rad\"] = 1",
    );
    assert_eq!(run_once(&ps, "A play $land;").0, Code::Illegal);
    let cs = format!(
        "turn {{ number = 2; active = A; phase = precombat_main; step = none; }}\ncard oracle \"{BEAR}\" as $cmd {{ owner = A; controller = A; zone = battlefield; commander = A; phased_out = false; controlled_since = 0; }}\ncard oracle \"{BEAR}\" as $fresh {{ owner = A; controller = A; zone = battlefield; controlled_since = 2; }}"
    );
    check(
        &cs,
        "A pass priority;",
        "$cmd.controlled_since = 0|$fresh.controlled_since = 2",
    );
    assert_eq!(run_once(&cs, "A attack [$fresh] at B;").0, Code::Illegal);
    check(&cs, "A attack [$cmd] at B;", "B.life = 18");
    let cz = format!(
        "mana A = {{ green: 1, colorless: 1 }};\ncard oracle \"{BEAR}\" as $cz {{ owner = A; zone = command; commander = A; }}"
    );
    check(&cz, "A cast $cz;", "$cz.zone = battlefield");
}

const WALKER: &str = "882619f7-69b4-4ce0-be4e-1e34e608f925";

#[test]
fn battlefield_planeswalkers_start_with_printed_loyalty_unless_the_fixture_says_otherwise() {
    if gx_front::ogram::default_dir().is_none() {
        eprintln!("vizier_state: no .cards/oracle-grammar; skipped");
        return;
    }
    let walker = |extra: &str| {
        format!(
            "card oracle \"{WALKER}\" as $w {{ owner = A; controller = A; zone = battlefield; {extra} }}"
        )
    };
    let (code, seeded) = run_once(&walker(""), "A pass priority;");
    assert_eq!(code, Code::Legal, "{seeded}");
    assert!(seeded.contains("$w.zone = battlefield;"), "{seeded}");
    assert!(seeded.contains("$w.counter[\"loyalty\"] = "), "{seeded}");
    let (code, zero) = run_once(&walker("counters = {\"loyalty\": 0};"), "A pass priority;");
    assert_eq!(code, Code::Legal, "{zero}");
    assert!(zero.contains("$w.zone = A.graveyard;"), "{zero}");
    let (_, three) = run_once(&walker("counters = {\"loyalty\": 3};"), "A pass priority;");
    assert!(three.contains("$w.counter[\"loyalty\"] = 3;"), "{three}");
}

#[test]
fn upcoming_turns_out_of_seat_order_are_queued_extra_turns() {
    if gx_front::ogram::default_dir().is_none() {
        eprintln!("vizier_state: no .cards/oracle-grammar; skipped");
        return;
    }
    let turn = |upcoming: &str| {
        format!(
            "turn {{ number = 2; active = A; phase = ending; step = end; upcoming = {upcoming}; }}\n\
             priority {{ holder = A; started_with = A; passed = []; }}\n\
             card oracle \"{BEAR}\" as $a_lib {{ owner = A; zone = library; }}\n\
             card oracle \"{BEAR}\" as $b_lib {{ owner = B; zone = library; }}"
        )
    };
    let pass = "A pass priority;\nB pass priority;";
    // A's extra turn comes first, then B's (CR 500.7).
    let (code, extra) = run_once(&turn("[A, B]"), pass);
    assert_eq!(code, Code::Legal, "{extra}");
    assert!(extra.contains("turn.active_player = A;"), "{extra}");
    assert!(extra.contains("turn.number = 3;"), "{extra}");
    let (code, plain) = run_once(&turn("[B, A]"), pass);
    assert_eq!(code, Code::Legal, "{plain}");
    assert!(plain.contains("turn.active_player = B;"), "{plain}");
}

const TWO_FACED: &str = "0272ca81-e727-4f4b-b06e-072d70bb5558";

#[test]
fn a_back_face_subtype_is_observed() {
    if gx_front::ogram::default_dir().is_none() {
        eprintln!("vizier_state: no .cards/oracle-grammar; skipped");
        return;
    }
    let state = format!(
        "card oracle \"{TWO_FACED}\" as $d {{ owner = A; controller = A; zone = battlefield; face = back; }}"
    );
    let (code, out) = run_once(&state, "A pass priority;");
    assert_eq!(code, Code::Legal, "{out}");
    assert!(out.contains("$d.subtypes = [\"Eldrazi\", \"Werewolf\"];"), "{out}");
}

const WORLD_A: &str = "7a06483b-e71c-4d11-86ea-3b48e2a9cdaf";
const WORLD_B: &str = "8ddf93fe-980b-4dc4-b56f-6a2ee50100a6";

#[test]
fn initial_world_permanents_share_a_setup_timestamp_for_the_world_rule() {
    if gx_front::ogram::default_dir().is_none() {
        eprintln!("vizier_state: no .cards/oracle-grammar; skipped");
        return;
    }
    let tied = format!(
        "card oracle \"{WORLD_A}\" as $first {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{WORLD_B}\" as $second {{ owner = B; controller = B; zone = battlefield; }}"
    );
    check(
        &tied,
        "A pass priority;",
        "$first.zone = A.graveyard|$second.zone = B.graveyard",
    );
    check(
        &tied,
        "checkpoint;\nA pass priority;",
        "$first.zone = A.graveyard|$second.zone = B.graveyard",
    );
    let cast_newer = format!(
        "card oracle \"{WORLD_A}\" as $first {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{WORLD_B}\" as $second {{ owner = A; zone = hand; }}"
    );
    check(
        &cast_newer,
        "A cast $second;",
        "$first.zone = A.graveyard|$second.zone = battlefield",
    );
}
