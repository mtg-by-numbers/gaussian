//! Settling tests for `gx-scenario::vizier::drive`: what a non-`hold` action
//! leaves on the stack and in combat mid-case (docs/compliance.md#driving).
//! Needs the pinned release (`.cards/oracle-grammar`): without it each test
//! prints why and passes.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

/// A one-mana red instant that deals 2 damage to any target.
const JAB: &str = "a9d288b8-cdc1-4e55-a0c9-d6edfc95e65d";
/// A vanilla 2/2 green creature.
const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";
/// A card with basic landcycling `{1}{B}` as printed ability 2.
const LANDCYCLER: &str = "04ea7e88-7ea5-4b4c-9a7c-2a6ac0bc0682";
/// A creature whose printed ability 2 removes three counters to create a 1/1 token.
const MAKER: &str = "46abaabe-7015-4d82-a5aa-2706b1f51bed";

/// A creature with a cast trigger that targets a creature.
const VISITOR: &str = "0629747e-8dd8-4150-95ee-9d860264ccb0";
/// A one-mana green enchantment with no cast-time choices.
const RUNE: &str = "0c2841bb-038c-4fbf-8360-bc0a1522b58d";
/// A creature whose enters ability targets a creature and asks its controller to pay as it resolves.
const ASKER: &str = "b46351cf-73c7-493c-b8a7-5d7bedc8b205";
/// Its activated ability gets +1/+1 at resolution unless any player pays {2}.
const SHADE: &str = "ce969713-fdaa-4c31-b164-76a9b0b9ff81";

fn have_release() -> bool {
    if gx_front::ogram::default_dir().is_some() {
        return true;
    }
    eprintln!("vizier_settle: no .cards/oracle-grammar; skipped");
    false
}

fn run_once(state: &str, actions: &str) -> (Code, String) {
    let src = format!(
        "compliance = 5;\nid = \"gx.drive\";\ncase = \"drive\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n{state}\n}}\nactions {{\n{actions}\n}}\n"
    );
    let (code, out) = answer(src.as_bytes());
    (code, String::from_utf8(out).expect("UTF-8"))
}

fn facts(out: &str) -> Vec<&str> {
    out.lines().filter(|l| !l.starts_with("action[")).collect()
}

fn run(state: &str, actions: &str) -> (Code, String) {
    let (code, out) = run_once(state, actions);
    if code == Code::Legal {
        let (code2, again) = run_once(state, &format!("{actions}\ncheckpoint;\nassert_replay;"));
        assert_eq!(code2, code, "{again}");
        assert_eq!(facts(&again), facts(&out), "checkpoint changed observation");
    }
    (code, out)
}

fn bear(alias: &str, seat: &str) -> String {
    format!(
        "card oracle \"{BEAR}\" as ${alias} {{ owner = {seat}; controller = {seat}; \
         zone = battlefield; controlled_since = before_current_turn; }}"
    )
}

fn has(out: &str, expected: &[&str]) {
    for f in expected {
        assert!(out.contains(&format!("{f};\n")), "{f} missing from\n{out}");
    }
}

#[test]
fn non_hold_activation_settles_the_whole_stack() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ red: 1 }};\n\
         card oracle \"{MAKER}\" as $maker {{ owner = A; controller = A; zone = battlefield; counters = {{\"spore\": 6}}; }}\n\
         card oracle \"{JAB}\" as $spell {{ owner = A; zone = A.hand; }}"
    );
    // The last action: the held spell under the activation resolves too.
    let (code, out) = run(
        &state,
        "A cast $spell targeting B hold;\nA activate $maker ability printed 2 creating $tok;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &["$tok.zone = battlefield", "$spell.zone = A.graveyard", "B.life = 18", "stack.objects = []"],
    );

    // Mid-case: the next pass pair then ends the phase instead of resolving the spell.
    let (code, out) = run(
        &state,
        "A cast $spell targeting B hold;\nA activate $maker ability printed 2;\n\
         A pass priority;\nB pass priority;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["B.life = 18", "stack.objects = []", "turn.phase = combat"]);
}

#[test]
fn non_hold_cast_settles_held_spells_beneath_it() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ red: 2 }};\n\
         card oracle \"{JAB}\" as $first {{ owner = A; zone = A.hand; }}\n\
         card oracle \"{JAB}\" as $second {{ owner = A; zone = A.hand; }}"
    );
    let (code, out) = run(
        &state,
        "A cast $first targeting B hold;\nA cast $second targeting B;\n\
         A pass priority;\nB pass priority;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["B.life = 16", "stack.objects = []", "turn.phase = combat"]);
}

#[test]
fn non_hold_combat_actions_settle_combat_mid_case() {
    if !have_release() {
        return;
    }
    // A trick cast in declare-attackers runs combat to main2 before the next action.
    let cast_state = format!(
        "mana A = {{ red: 1 }};\n\
         card oracle \"{JAB}\" as $jab {{ owner = A; zone = A.hand; }}\n{}",
        bear("mine", "A")
    );
    let (code, out) = run(
        &cast_state,
        "A attack [$mine] at B hold;\nA cast $jab targeting B;\n\
         A pass priority;\nB pass priority;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["B.life = 16", "turn.phase = ending"]);

    // A non-mana activation in declare-blockers does the same.
    let state = format!(
        "mana A = {{ black: 1, colorless: 1 }};\n\
         card oracle \"{LANDCYCLER}\" as $c {{ owner = A; zone = A.hand; }}\n{}\n{}",
        bear("mine", "A"),
        bear("theirs", "B")
    );
    let (code, out) = run(
        &state,
        "A attack [$mine] at B hold;\nB block [$theirs -> $mine];\n\
         A activate $c ability printed 2;\nA choose for $c choice 0 = [];\n\
         A pass priority;\nB pass priority;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$mine.zone = A.graveyard", "combat.present = false", "turn.phase = ending"]);
}

#[test]
fn an_attack_after_combat_has_passed_waits_for_the_actors_next_turn() {
    if !have_release() {
        return;
    }
    let state = format!(
        "{}\ncard oracle \"{BEAR}\" as $da {{ owner = A; zone = A.library; }}\n\
         card oracle \"{BEAR}\" as $db {{ owner = B; zone = B.library; }}",
        bear("mine", "A")
    );
    let (code, out) = run(
        &state,
        "A attack [$mine] at B;\nA attack [$mine] at B;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["turn.number = 3", "B.life = 16", "turn.phase = postcombat_main"]);
}

#[test]
fn a_cast_trigger_choice_resumes_settling_the_non_hold_cast() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ green: 2 }};\n\
         card oracle \"{VISITOR}\" as $v {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{RUNE}\" as $first {{ owner = A; zone = A.hand; }}\n\
         card oracle \"{RUNE}\" as $second {{ owner = A; zone = A.hand; }}"
    );
    // A sorcery-speed cast after the trigger's target is chosen needs an empty stack.
    let (code, out) = run(
        &state,
        "A cast $first;\nA choose for $v choice 0 = $v;\nA cast $second;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$first.zone = battlefield", "$second.zone = stack"]);
}

/// A `{B}` sorcery: target player discards a card.
const DISCARD_ONE: &str = "a21c85f3-482b-47e5-9321-0ca21e110bd8";
/// A creature with madness `{2}{B}`.
const MADNESS_VAMP: &str = "378110e9-62d6-4dcf-a2e3-813081c82ec4";
/// A sorcery with madness `{1}{R}` that deals 4 damage to target creature.
const MADNESS_BURN: &str = "9aaf0df7-5e2d-4f49-a8cb-66523be15ad6";
/// A sorcery with madness `{1}{B}` that destroys target tapped creature.
const MADNESS_KILL: &str = "8fd8b4ef-69c8-43aa-9cbe-c46dba845ba8";
/// A creature with convoke and madness `{2}{B}`.
const MADNESS_CONVOKE: &str = "bafc2e11-5f1c-46f1-a852-2330e099b8e2";
/// A creature with survival: at postcombat main if tapped, may put a permanent card from hand onto battlefield.
const SURVIVAL_PERM: &str = "76372327-41ec-4516-abff-3b612e073629";

#[test]
fn empty_optional_declines_after_auto_skipped_madness_and_survival() {
    if !have_release() {
        return;
    }
    // Unpayable madness (no mana): discard, pass pair resolves trigger, empty decline at priority.
    let no_mana = format!(
        "mana A = {{ black: 1 }};\nmana B = {{}};\n\
         card oracle \"{DISCARD_ONE}\" as $disc {{ owner = A; zone = hand; }}\n\
         card oracle \"{MADNESS_VAMP}\" as $mad {{ owner = B; zone = hand; }}\n\
         card oracle \"{BEAR}\" as $extra {{ owner = B; zone = hand; }}"
    );
    let (code, out) = run(
        &no_mana,
        "A cast $disc targeting B;\nB choose for $disc choice 0 = $mad;\n\
         A pass priority;\nB pass priority;\nB choose for $mad choice 0 = [];",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$mad.zone = B.graveyard", "turn.phase = precombat_main"]);

    // Unpayable madness (mana available, no legal creature target).
    let no_tgt = format!(
        "mana A = {{ black: 1 }};\nmana B = {{ colorless: 1, red: 1 }};\n\
         card oracle \"{DISCARD_ONE}\" as $disc {{ owner = A; zone = hand; }}\n\
         card oracle \"{MADNESS_BURN}\" as $mad {{ owner = B; zone = hand; }}\n\
         card oracle \"{BEAR}\" as $extra {{ owner = B; zone = hand; }}"
    );
    let (code, out) = run(
        &no_tgt,
        "A cast $disc targeting B;\nB choose for $disc choice 0 = $mad;\n\
         A pass priority;\nB pass priority;\nB choose for $mad choice 0 = [];",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$mad.zone = B.graveyard", "turn.phase = precombat_main"]);

    // Survival trigger at postcombat main with only a non-permanent card in hand.
    let surv = format!(
        "turn {{ number = 1; active = A; phase = combat; step = end_of_combat; }}\n\
         priority {{ holder = A; }}\n\
         card oracle \"{SURVIVAL_PERM}\" as $s {{ owner = A; controller = A; zone = battlefield; tapped = true; }}\n\
         card oracle \"{JAB}\" as $inst {{ owner = A; zone = hand; }}"
    );
    let (code, out) = run(
        &surv,
        "A pass priority;\nB pass priority;\nA pass priority;\nB pass priority;\n\
         A choose for $s choice 0 = [];",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$inst.zone = A.hand", "turn.phase = postcombat_main"]);
}

#[test]
fn forced_discard_stops_before_auto_resolving_madness_trigger() {
    if !have_release() {
        return;
    }
    // 1-card hand forces discard of madness card; adapter stops at priority with madness
    // trigger on stack so explicit discard choose + pass pair + madness cast succeed.
    let state = format!(
        "mana A = {{ black: 1 }};\nmana B = {{ colorless: 1, black: 1 }};\n\
         card oracle \"{DISCARD_ONE}\" as $disc {{ owner = A; zone = hand; }}\n\
         card oracle \"{MADNESS_KILL}\" as $mad {{ owner = B; zone = hand; }}\n\
         card oracle \"{BEAR}\" as $tapped {{ owner = A; controller = A; zone = battlefield; tapped = true; }}"
    );
    for pick in ["$mad", "[$mad]"] {
        let (code, out) = run(
            &state,
            &format!(
                "A cast $disc targeting B;\nB choose for $disc choice 0 = {pick};\n\
                 A pass priority;\nB pass priority;\n\
                 B choose for $mad choice 0 = $mad;\nB choose for $mad choice 1 = $tapped;\n\
                 A pass priority;\nB pass priority;"
            ),
        );
        assert_eq!(code, Code::Legal, "{pick}\n{out}");
        has(
            &out,
            &[
                "$tapped.zone = A.graveyard",
                "$mad.zone = B.graveyard",
                "stack.objects = []",
                "turn.phase = precombat_main",
            ],
        );
    }

    // Active player self-discard of sole madness card, followed by explicit discard choose + pass pair.
    let self_disc = format!(
        "mana A = {{ colorless: 1, black: 2 }};\n\
         card oracle \"{DISCARD_ONE}\" as $disc {{ owner = A; zone = hand; }}\n\
         card oracle \"{MADNESS_KILL}\" as $mad {{ owner = A; zone = hand; }}\n\
         card oracle \"{BEAR}\" as $tapped {{ owner = B; controller = B; zone = battlefield; tapped = true; }}"
    );
    let (code, out) = run(
        &self_disc,
        "A cast $disc targeting A;\nA choose for $disc choice 0 = $mad;\n\
         A pass priority;\nB pass priority;\n\
         A choose for $mad choice 0 = $mad;\nA choose for $mad choice 1 = $tapped;\n\
         A pass priority;\nB pass priority;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "$tapped.zone = B.graveyard",
            "$mad.zone = A.graveyard",
            "stack.objects = []",
        ],
    );

    // Same forced 1-card discard when madness is unpayable: pass pair resolves the trigger
    // (staying in precombat_main), then empty decline is accepted at priority.
    let unpayable = format!(
        "mana A = {{ black: 1 }};\nmana B = {{}};\n\
         card oracle \"{DISCARD_ONE}\" as $disc {{ owner = A; zone = hand; }}\n\
         card oracle \"{MADNESS_VAMP}\" as $mad {{ owner = B; zone = hand; }}"
    );
    let (code, out) = run(
        &unpayable,
        "A cast $disc targeting B;\nB choose for $disc choice 0 = $mad;\n\
         A pass priority;\nB pass priority;\nB choose for $mad choice 0 = [];",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "$mad.zone = B.graveyard",
            "stack.objects = []",
            "turn.phase = precombat_main",
        ],
    );

    // If a sorcery-speed cast follows the forced discard choose directly, settling resumes.
    let resume = format!(
        "mana A = {{ black: 1, green: 1 }};\nmana B = {{}};\n\
         card oracle \"{DISCARD_ONE}\" as $disc {{ owner = A; zone = hand; }}\n\
         card oracle \"{RUNE}\" as $rune {{ owner = A; zone = hand; }}\n\
         card oracle \"{MADNESS_VAMP}\" as $mad {{ owner = B; zone = hand; }}"
    );
    let (code, out) = run(
        &resume,
        "A cast $disc targeting B;\nB choose for $disc choice 0 = $mad;\nA cast $rune;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "$mad.zone = B.graveyard",
            "$rune.zone = battlefield",
            "stack.objects = []",
        ],
    );
}

#[test]
fn resolving_madness_cast_with_convoke_autopays_mana_window() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ black: 1 }};\nmana B = {{ black: 1 }};\n\
         card oracle \"{DISCARD_ONE}\" as $disc {{ owner = A; zone = hand; }}\n\
         card oracle \"{MADNESS_CONVOKE}\" as $mad {{ owner = B; zone = hand; }}\n\
         card oracle \"{BEAR}\" as $extra {{ owner = B; zone = hand; }}\n\
         {}\n{}",
        bear("h1", "B"),
        bear("h2", "B")
    );
    for accept in ["$mad", "[$mad]", "true"] {
        let (code, out) = run(
            &state,
            &format!(
                "A cast $disc targeting B;\nB choose for $disc choice 0 = $mad;\n\
                 A pass priority;\nB pass priority;\n\
                 B choose for $mad choice 0 = {accept};\n\
                 A pass priority;\nB pass priority;"
            ),
        );
        assert_eq!(code, Code::Legal, "{accept}\n{out}");
        has(
            &out,
            &[
                "$mad.zone = battlefield",
                "$h1.tapped = true",
                "$h2.tapped = true",
                "stack.objects = []",
            ],
        );
    }

    // Explicit payment after accepting a resolving madness convoke cast is not overridden.
    let (code, out) = run(
        &state,
        "A cast $disc targeting B;\nB choose for $disc choice 0 = $mad;\n\
         A pass priority;\nB pass priority;\n\
         B choose for $mad choice 0 = $mad;\n\
         B payment spend black;\nB payment activate $h1;\nB payment activate $h2;\n\
         B payment commit;\n\
         A pass priority;\nB pass priority;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "$mad.zone = battlefield",
            "$h1.tapped = true",
            "$h2.tapped = true",
            "stack.objects = []",
        ],
    );

    // Combined forced 1-card self-discard + resolving madness convoke.
    let self_convoke = format!(
        "mana A = {{ black: 2 }};\n\
         card oracle \"{DISCARD_ONE}\" as $disc {{ owner = A; zone = hand; }}\n\
         card oracle \"{MADNESS_CONVOKE}\" as $mad {{ owner = A; zone = hand; }}\n\
         {}\n{}",
        bear("h1", "A"),
        bear("h2", "A")
    );
    let (code, out) = run(
        &self_convoke,
        "A cast $disc targeting A;\nA choose for $disc choice 0 = $mad;\n\
         A pass priority;\nB pass priority;\n\
         A choose for $mad choice 0 = $mad;\n\
         A pass priority;\nB pass priority;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "$mad.zone = battlefield",
            "$h1.tapped = true",
            "$h2.tapped = true",
            "stack.objects = []",
        ],
    );
}

const BOUNCE: &str = "837182db-1bf3-4a2c-bd01-1af9d9873561";
const COUNTER: &str = "bb27bfdf-fe8d-45bd-ad62-8118dce06eda";
const ENCH_ETB_CHOOSE: &str = "0ec153ee-2a91-4196-9105-212dd1864aea";
const FILTER_MANA: &str = "47f20da0-cd31-4877-8eca-0c8389a66e89";
const PINGER: &str = "29b3cb3e-aeb1-43eb-8095-9f7881aa34bd";
const COUNTER_UNLESS: &str = "c61fe162-2202-4e56-9ba0-393547f9875f";

#[test]
fn response_after_trigger_target_choice_keeps_stack_unsettled() {
    if !have_release() {
        return;
    }
    let mk = |mana: &str, first: &str, resp: &str, extra: &str| {
        format!(
            "{mana}card oracle \"{VISITOR}\" as $v {{ owner = A; controller = A; zone = battlefield; }}\n\
             card oracle \"{first}\" as $first {{ owner = A; zone = A.hand; }}\n\
             card oracle \"{resp}\" as $resp {{ owner = A; zone = A.hand; }}\n{extra}"
        )
    };
    let resp_hold = "A cast $first;\nA choose for $v choice 0 = $v;\nA cast $resp targeting B hold;";
    for mana in ["mana A = { green: 1, red: 1 };\n", ""] {
        let (code, out) = run(&mk(mana, RUNE, JAB, ""), resp_hold);
        assert_eq!(code, Code::Legal, "{out}");
        has(&out, &["$first.zone = stack", "$resp.zone = stack", "B.life = 20"]);
    }
    let bears: String = (1..=4).map(|i| format!("{}\n", bear(&format!("b{i}"), "A"))).collect();
    let (code, out) = run(
        &mk("mana A = { black: 2, red: 1, colorless: 1 };\n", ENCH_ETB_CHOOSE, JAB, &bears),
        resp_hold,
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$first.zone = stack", "$resp.zone = stack"]);

    let (code, out) = run(
        &mk("mana A = { green: 1, blue: 2, colorless: 2 };\n", RUNE, COUNTER, ""),
        "A cast $first;\nA choose for $v choice 0 = $v;\nA cast $resp targeting $first;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$first.zone = A.graveyard", "$resp.zone = A.graveyard", "$v.counter[\"+1/+1\"] = 1"]);
}

#[test]
fn mana_filter_and_targeted_activation_preserve_held_cast_and_priority() {
    if !have_release() {
        return;
    }
    let own = format!(
        "mana A = {{ red: 1, colorless: 1 }};\n\
         card oracle \"{FILTER_MANA}\" as $flt {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{JAB}\" as $first {{ owner = A; zone = A.hand; }}\n\
         card oracle \"{JAB}\" as $second {{ owner = A; zone = A.hand; }}"
    );
    let (code, out) = run(
        &own,
        "A cast $first targeting B hold;\nA activate $flt ability printed 1 producing red;\n\
         A cast $second targeting B hold;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["stack.objects = [$first, $second]", "B.life = 20"]);

    let opp = |mana_b: &str, src: &str, extra: &str| {
        format!(
            "mana A = {{ red: 1 }};\nmana B = {{ {mana_b} }};\n\
             card oracle \"{src}\" as $src {{ owner = B; controller = B; zone = battlefield;{extra} }}\n\
             card oracle \"{JAB}\" as $first {{ owner = A; zone = A.hand; }}\n\
             card oracle \"{BOUNCE}\" as $reply {{ owner = B; zone = B.hand; }}\n{}",
            bear("tgt", "B")
        )
    };
    let (code, out) = run(
        &opp("colorless: 1", FILTER_MANA, ""),
        "A cast $first targeting B hold;\nA pass priority;\n\
         B activate $src ability printed 1 producing blue;\nB cast $reply targeting $tgt hold;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["stack.objects = [$first, $reply]", "B.life = 20"]);

    let (code, out) = run(
        &opp("blue: 1", PINGER, " controlled_since = before_current_turn;"),
        "A cast $first targeting B hold;\nA pass priority;\n\
         B activate $src ability printed 1;\nB choose for $src choice 0 = A;\n\
         B cast $reply targeting $tgt hold;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$first.zone = stack", "$reply.zone = stack", "A.life = 20", "B.life = 20"]);
}

#[test]
fn held_spell_stays_on_stack_while_another_is_countered_unless_paid() {
    if !have_release() {
        return;
    }
    let mk = |mana_a: &str| {
        format!(
            "mana A = {{ {mana_a} }};\nmana B = {{ blue: 2 }};\n\
             card oracle \"{JAB}\" as $s1 {{ owner = A; zone = A.hand; }}\n\
             card oracle \"{JAB}\" as $s2 {{ owner = A; zone = A.hand; }}\n\
             card oracle \"{COUNTER_UNLESS}\" as $ctr {{ owner = B; zone = B.hand; }}"
        )
    };
    let head = "A cast $s1 targeting B hold;\nA cast $s2 targeting B hold;\nA pass priority;\n\
                B cast $ctr targeting $s2;";
    let (code, out) = run(&mk("red: 2"), &format!("{head}\nA payment cancel;"));
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$s1.zone = stack", "$s2.zone = A.graveyard", "B.life = 20"]);

    let (code, out) = run(
        &mk("red: 2, colorless: 3"),
        &format!(
            "{head}\nA payment spend colorless;\nA payment spend colorless;\n\
             A payment spend colorless;\nA payment commit;"
        ),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["stack.objects = [$s1, $s2]", "B.life = 20"]);
}

/// A creature whose printed ability 1 gives it the creature type of choice.
const SHIFTER: &str = "0f9c4b56-7ad7-4262-8079-3eee5f0cdd3b";
/// A flying creature with the same ability as printed ability 2.
const FLIER: &str = "5c679c43-5990-4dcf-a36e-865c17bdea32";

/// A 2/2 creature with riot.
const RIOTER: &str = "1003304f-af01-4235-af82-6ef901bd00bf";

/// The same with a number as the next answer, asked by the held creature
/// spell as it enters (CR 117.4, 405.5, 702.136a).
#[test]
fn a_number_after_a_non_hold_cast_resolves_the_held_spell_that_asks_it() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ red: 2, green: 1 }};\n\
         card oracle \"{RIOTER}\" as $rioter {{ owner = A; zone = A.hand; }}\n\
         card oracle \"{JAB}\" as $spell {{ owner = A; zone = A.hand; }}"
    );
    let (code, out) = run(
        &state,
        "A cast $rioter hold;\nA cast $spell targeting B;\nA choose for $rioter choice 0 = 1;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &["$rioter.zone = battlefield", "$rioter.power = 3", "B.life = 18", "stack.objects = []"],
    );
}

/// CR 117.4, 405.5, 608.2d: the choice that follows a cast without `hold`
/// answers the ability held under it, so the passing goes on until that
/// ability asks; after a cast with `hold` nothing asks.
#[test]
fn a_word_after_a_non_hold_cast_resolves_the_held_ability_that_asks_it() {
    if !have_release() {
        return;
    }
    for (id, line) in [(SHIFTER, 1), (FLIER, 2)] {
        let state = format!(
            "mana A = {{ colorless: 1, red: 1 }};\n\
             card oracle \"{id}\" as $subject {{ owner = A; controller = A; zone = battlefield; }}\n\
             card oracle \"{JAB}\" as $spell {{ owner = A; zone = A.hand; }}"
        );
        let ask = "A choose for $subject choice 0 = Elf;";
        let cast = format!("A activate $subject ability printed {line} hold;\nA cast $spell targeting B");
        let (code, out) = run(&state, &format!("{cast};\n{ask}"));
        assert_eq!(code, Code::Legal, "{out}");
        has(&out, &["$subject.subtypes = [\"Elf\"]", "B.life = 18", "stack.objects = []"]);

        let (code, out) = run(&state, &format!("{cast} hold;\n{ask}"));
        assert_eq!(code, Code::Illegal, "{out}");
    }
}

/// CR 117.4, 608.2d: the case's own passes put the enters ability on the stack and no
/// more; a payment it then answers is asked as that ability resolves.
#[test]
fn an_answer_at_priority_resolves_the_ability_that_asks() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ black: 3 }};\ncard oracle \"{ASKER}\" as $c {{ owner = A; zone = A.hand; }}\n{}",
        bear("b", "B")
    );
    let (code, out) = run(
        &state,
        "A cast $c hold;\nA pass priority;\nB pass priority;\nA payment auto;\nA choose for $c choice 1 = $b;\nA pass priority;\nB pass priority;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["A.life = 18", "$b.power = 1"]);
}

/// CR 117.4, 118.12a, 608.2d: a payment right after an activation without `hold` answers what
/// the ability asks as it resolves.
#[test]
fn a_payment_after_an_activation_resolves_the_ability_that_asks() {
    if !have_release() {
        return;
    }
    let land = |a: &str| {
        format!(
            "card oracle \"a3fb7228-e76b-4e96-a40e-20b5fed75685\" as ${a} \
             {{ owner = A; controller = A; zone = battlefield; }}"
        )
    };
    let state = format!(
        "mana A = {{ black: 1 }};\ncard oracle \"{SHADE}\" as $c {{ owner = A; controller = A; \
         zone = battlefield; controlled_since = before_current_turn; }}\n{}\n{}",
        land("m1"),
        land("m2")
    );
    let (code, out) = run(
        &state,
        "A activate $c ability printed 1;\nA payment activate $m1;\nA payment activate $m2;\nA payment commit;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$c.power = 1", "$m2.tapped = true"]);
}
