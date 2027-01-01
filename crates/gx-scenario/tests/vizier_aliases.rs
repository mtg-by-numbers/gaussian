//! End-to-end tests for `cast ... as $spell`, `activate ... creating $alias`,
//! `$created_token_N` binding, and granted abilities on keyword-only creatures.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";
const JAB: &str = "a9d288b8-cdc1-4e55-a0c9-d6edfc95e65d";
const COUNTER: &str = "bb27bfdf-fe8d-45bd-ad62-8118dce06eda";
const MAKER: &str = "46abaabe-7015-4d82-a5aa-2706b1f51bed";
const KEYWORDED: &str = "007161cb-a44b-4443-a53a-dfaacc6cfb86";
const GRANT_AURA: &str = "f3f2db4b-4a07-453c-ae18-aeec0adc8d3d";

fn run_once(state: &str, actions: &str) -> (Code, String) {
    let src = format!(
        "compliance = 5;\nid = \"gx.al\";\ncase = \"al\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n{state}\n}}\nactions {{\n{actions}\n}}\n"
    );
    let (code, out) = answer(src.as_bytes());
    (code, String::from_utf8(out).unwrap())
}

fn check(state: &str, actions: &str, want: &str) -> String {
    let (code, out) = run_once(state, actions);
    assert_eq!(code, Code::Legal, "{out}");
    let (c2, again) = run_once(state, &format!("{actions}\ncheckpoint;\nassert_replay;"));
    assert_eq!(c2, Code::Legal, "{again}");
    let a = again.lines().filter(|l| !l.starts_with("action["));
    assert!(a.eq(out.lines().filter(|l| !l.starts_with("action["))));
    for f in want.split('|') {
        assert!(out.contains(&format!("{f};\n")), "{f} missing from\n{out}");
    }
    out
}

#[test]
fn cast_as_keeps_canonical_alias_and_allows_targeting_spell_alias() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let s1 = format!(
        "mana A = {{ red: 1 }};\ncard oracle \"{JAB}\" as $jab {{ owner = A; zone = hand; }}"
    );
    check(
        &s1,
        "A cast $jab as $zspell targeting B;",
        "B.life = 18|$jab.zone = A.graveyard|A.graveyard.objects = [$jab]",
    );

    let s2 = format!(
        "mana A = {{ green: 1, colorless: 1 }};\nmana B = {{ blue: 2, colorless: 2 }};\n\
         card oracle \"{BEAR}\" as $cub {{ owner = A; zone = hand; }}\n\
         card oracle \"{COUNTER}\" as $nope {{ owner = B; zone = hand; }}"
    );
    check(
        &s2,
        "A cast $cub as $spell hold;\nA pass priority;\nB cast $nope as $counter targeting $spell;",
        "$cub.zone = A.graveyard|$nope.zone = B.graveyard|battlefield.objects = []|stack.objects = []",
    );
}

#[test]
fn activate_creating_binds_tokens_stack_abilities_and_unnamed_tokens() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let s = format!(
        "mana A = {{ red: 1 }};\n\
         card oracle \"{MAKER}\" as $maker {{ owner = A; controller = A; zone = battlefield; counters = {{\"spore\": 9}}; }}\n\
         card oracle \"{JAB}\" as $jab {{ owner = A; zone = hand; }}"
    );
    let out = check(
        &s,
        "A activate $maker ability printed 2 creating $first;\n\
         A activate $maker ability printed 2 creating $second;\n\
         A activate $maker ability printed 2;\n\
         A cast $jab targeting $second;",
        "$first.zone = battlefield|$created_token_1.zone = battlefield|battlefield.objects = [$created_token_1, $first, $maker]",
    );
    assert!(!out.contains("$second."), "dead token leaked into\n{out}");
    check(
        &s,
        "A activate $maker ability printed 2;\nA cast $jab targeting $created_token_1;",
        "battlefield.objects = [$maker]|stack.objects = []",
    );
    check(
        &s,
        "A activate $maker ability printed 2 hold creating $a1;\nA activate $maker ability printed 2 creating $a2 hold;",
        "$a1.zone = stack|$a2.zone = stack|stack.objects = [$a1, $a2]",
    );
}

#[test]
fn granted_activated_ability_on_keyword_only_creature_runs_at_printed_one() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let bare = format!(
        "mana A = {{ black: 4, colorless: 2 }};\ncard oracle \"{KEYWORDED}\" as $host {{ owner = A; controller = A; zone = battlefield; }}"
    );
    let (code, err) = run_once(&bare, "A activate $host ability printed 1;");
    // It has nothing to activate, however its lines are counted (CR 602.1).
    assert_eq!(code, Code::Illegal, "{err}");
    let st = format!("{bare}\ncard oracle \"{GRANT_AURA}\" as $aura {{ owner = A; zone = hand; }}");
    check(
        &st,
        "A cast $aura targeting $host;\nA activate $host ability printed 1;",
        "$host.power = 7|$host.toughness = 7",
    );
}
