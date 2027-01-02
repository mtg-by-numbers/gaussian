//! Payment driving tests for `gx-scenario::vizier` (docs/compliance.md#driving).

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

const JAB: &str = "a9d288b8-cdc1-4e55-a0c9-d6edfc95e65d";
const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";
const RED_LAND: &str = "a3fb7228-e76b-4e96-a40e-20b5fed75685";
const MAY_PAY_ETB: &str = "b46351cf-73c7-493c-b8a7-5d7bedc8b205";

fn run_once(state: &str, actions: &str) -> (Code, String) {
    let src = format!(
        "compliance = 5;\nid = \"gx.pay\";\ncase = \"pay\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n{state}\n}}\nactions {{\n{actions}\n}}\n"
    );
    let (code, out) = answer(src.as_bytes());
    (code, String::from_utf8(out).expect("UTF-8"))
}

fn check(state: &str, actions: &str, expected: &[&str]) {
    fn facts(s: &str) -> Vec<&str> {
        s.lines().filter(|l| !l.starts_with("action[")).collect()
    }
    let (code, out) = run_once(state, actions);
    assert_eq!(code, Code::Legal, "{out}");
    let (c2, again) = run_once(state, &format!("{actions}\ncheckpoint;\nassert_replay;"));
    assert_eq!(c2, Code::Legal, "{again}");
    assert_eq!(facts(&again), facts(&out), "checkpoint changed observation");
    for fact in expected {
        assert!(
            out.contains(&format!("{fact};\n")),
            "{fact} missing:\n{out}"
        );
    }
}

/// An enchantment whose triggered ability may pay X for that much life.
const OFFERED_X: &str = "87a4caa4-cb08-4a0c-b57a-d6d8474b1f5e";

/// CR 107.3b, 118.12: the amount named for an offered payment is answered before its
/// payment, and a later `payment auto` pays what the amount leaves.
#[test]
fn an_offered_x_is_named_before_its_payment() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let state = format!(
        "mana A = {{ red: 1, colorless: 3 }};\n\
         card oracle \"{OFFERED_X}\" as $vigil {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{BEAR}\" as $bears {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{JAB}\" as $shock {{ owner = A; zone = A.hand; }}"
    );
    check(
        &state,
        "A cast $shock targeting $bears;\nA variables x = 3;\nA payment auto;",
        &["$bears.zone = A.graveyard", "A.life = 23"],
    );
}

/// A creature whose enters ability may pay a cost any number of times.
const ENTERS_PAY: &str = "8bed92cc-b3f8-4201-bcbc-44535ff1bd96";
/// CR 601.2h, 603.12: a payment block after a cast whose cost the pool already pays
/// belongs to the payment that asks next, not to the cast's own mana window.
#[test]
fn payment_steps_after_a_pool_paid_cast_pay_what_asks_next() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let mut state = format!(
        "mana A = {{ black: 1, colorless: 1 }};\n\
         card oracle \"{ENTERS_PAY}\" as $c {{ owner = A; zone = A.hand; }}\n"
    );
    for n in 1..=6 {
        state += &format!(
            "card oracle \"{BLACK_LAND}\" as $s{n} {{ owner = A; controller = A; zone = battlefield; }}\n"
        );
    }
    let pay = (1..=6)
        .map(|n| format!("A payment activate $s{n};\n"))
        .collect::<String>();
    check(
        &state,
        &format!(
            "A cast $c;\ncheckpoint;\n{pay}A payment commit;\nA pass priority;\nB pass priority;"
        ),
        &[
            "$c.zone = battlefield",
            "$c.counter[\"+1/+1\"] = 2",
            "$created_token_1.zone = battlefield",
            "$created_token_4.zone = battlefield",
        ],
    );
}

/// CR 601.2g, 601.2h: a cast whose mana the pool could pay but whose payment
/// block taps sources and commits pays from those sources when no payment asks after it.
#[test]
fn a_pool_paid_cast_whose_own_block_taps_sources_still_pays_them() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let state = format!(
        "mana A = {{ red: 1 }};\n\
         card oracle \"{RED_LAND}\" as $land {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{JAB}\" as $j {{ owner = A; zone = A.hand; }}"
    );
    check(
        &state,
        "A cast $j targeting B;\nA payment activate $land;\nA payment commit;",
        &["$land.tapped = true", "B.life = 18", "$j.zone = A.graveyard"],
    );
}

#[test]
fn payment_auto_cancel_spend_and_commit() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let etb = format!(
        "mana A = {{ black: 3 }};\ncard oracle \"{MAY_PAY_ETB}\" as $c {{ owner = A; zone = A.hand; }}\n\
         card oracle \"{BEAR}\" as $b {{ owner = B; controller = B; zone = battlefield; controlled_since = before_current_turn; }}"
    );
    check(
        &etb,
        "A cast $c;\nA payment auto;\nA choose for $c choice 1 = $b;\nA pass priority;\nB pass priority;",
        &["A.life = 18", "$b.power = 1"],
    );
    check(
        &etb,
        "A cast $c;\nA payment cancel;",
        &["A.life = 20", "$b.power = 2"],
    );

    let pool = format!(
        "mana A = {{ red: 1, green: 1, colorless: 1 }};\n\
         card oracle \"{BEAR}\" as $b {{ owner = A; zone = A.hand; }}\n\
         card oracle \"{JAB}\" as $j {{ owner = A; zone = A.hand; }}"
    );
    let spend = "A payment spend green;\nA payment spend colorless;\nA payment commit;";
    check(
        &pool,
        &format!("A cast $b;\n{spend}\nA cast $j targeting B;"),
        &["$b.zone = battlefield", "B.life = 18"],
    );
    check(
        &pool,
        &format!(
            "A cast $b hold;\n{spend}\ncheckpoint;\nA pass priority;\nB pass priority;\nA cast $j targeting B;"
        ),
        &["$b.zone = battlefield", "B.life = 18"],
    );
    assert_eq!(
        run_once(
            &pool,
            "A cast $b;\nA payment spend green;\nA payment commit;"
        )
        .0,
        Code::Illegal
    );

    let tap = format!(
        "mana A = {{}};\n\
         card oracle \"{RED_LAND}\" as $land {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{JAB}\" as $j {{ owner = A; zone = A.hand; }}"
    );
    check(
        &tap,
        "A cast $j targeting B;\nA payment auto;",
        &["$land.tapped = true", "B.life = 18"],
    );
    for act in ["A payment auto;", "A payment cancel;", "A payment commit;"] {
        assert_eq!(run_once(&tap, act).0, Code::Illegal, "{act}");
    }
}

#[test]
fn defs_spend_from_activate_cancel_and_sticky_mana() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let src = format!(
        "compliance = 5;\nid = \"gx.defs\";\ncase = \"d\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\ndefinitions {{}}\nstate {{\n\
         card oracle \"{JAB}\" as $j {{ owner = A; zone = A.hand; }}\n}}\n\
         actions {{\nA cast $j targeting B;\n}}\n"
    );
    assert_eq!(answer(src.as_bytes()).0, Code::Legal);

    let land = format!(
        "mana A = {{}};\ncard oracle \"{RED_LAND}\" as $m {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{JAB}\" as $j {{ owner = A; zone = A.hand; }}"
    );
    check(
        &land,
        "A activate $m ability printed 1;\nA cast $j targeting B;\nA payment spend red from $m;\nA payment commit;",
        &["$m.tapped = true", "B.life = 18"],
    );
    check(
        &land,
        "A cast $j targeting B;\nA payment activate $m;\nA payment commit;",
        &["$m.tapped = true", "B.life = 18"],
    );
    assert_eq!(
        run_once(&land, "A cast $j targeting B;\nA payment activate $m;\nA payment activate $m;\nA payment commit;").0,
        Code::Illegal
    );

    let bc = format!(
        "mana A = {{ red: 1 }};\ncard oracle \"{JAB}\" as $j {{ owner = A; zone = A.hand; }}"
    );
    // The mana of the state stays for steps the adapter moves through, not past a step that the
    // case's own passes end (CR 500.5).
    check(
        &bc,
        "A attack [] at B;\nA cast $j targeting B;",
        &["B.life = 18"],
    );
    let passed = run_once(
        &bc,
        "A pass priority;\nB pass priority;\nA cast $j targeting B;",
    );
    assert_eq!(passed.0, Code::Illegal);
    assert_eq!(run_once(&bc, "A cancel decision;").0, Code::Illegal);

    let opt = format!(
        "mana A = {{ black: 3 }};\ncard oracle \"{MAY_PAY_ETB}\" as $c {{ owner = A; zone = A.hand; }}\n\
         card oracle \"{BEAR}\" as $b {{ owner = B; controller = B; zone = battlefield; controlled_since = before_current_turn; }}"
    );
    check(
        &opt,
        "A cast $c;\nA cancel decision;",
        &["A.life = 20", "$b.power = 2"],
    );
}

const PHYREXIAN_SPELL: &str = "c17b9e5b-58b6-4ccf-8283-945ba77429e7";
const SPELL_TARGET: &str = "39780477-01ba-40c6-8fe6-2178efb10b92";
const BLUE_LAND: &str = "b2c6aa39-2d2a-459c-a555-fb48ba993373";
const SPIRIT: &str = "468658bc-19d8-464a-ab8e-d36281680273";
const NONCREATURE_TAX_DRAW: &str = "8a52f3c0-2552-4425-b2e3-5496eb2232a7";
const UPKEEP_PAY_SAC: &str = "92cdcafc-ffeb-436d-b2bd-d6ad895d0e08";
const UPKEEP_SOULSHIFT: &str = "e2770ebf-24e3-4787-956b-ca01aaa50a6f";
const ETB_SAC_FOUR: &str = "0ec153ee-2a91-4196-9105-212dd1864aea";
const UPKEEP_SAC_TWO_ISLANDS: &str = "58e0cc31-7f7c-4cea-9453-d377a039da36";
const UPKEEP_MAY_COUNTER: &str = "d98edd47-c9de-46e9-a184-ba3bc0be42c4";

#[test]
fn a_cast_answers_a_phyrexian_symbol_with_life_when_no_mana_pays() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let state = format!(
        "player A {{ life = 20; }}\nmana A = {{ green: 0 }};\n\
         card oracle \"{SPELL_TARGET}\" as $target {{ owner = A; zone = battlefield; }}\n\
         card oracle \"{PHYREXIAN_SPELL}\" as $subject {{ owner = A; zone = A.hand; }}"
    );
    check(
        &state,
        "A cast $subject targeting $target;",
        &["A.life = 18", "$subject.zone = A.graveyard"],
    );
}

const DISENCHANT: &str = "a7e97fa9-4b72-4548-b854-5be5f18a6f1a";
const ARTIFACT: &str = "39451b4d-cd7a-40da-b457-cb51b609173f";

#[test]
fn a_cast_spends_the_colour_no_later_cast_needs() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let pool = format!(
        "mana A = {{ green: 2, white: 2 }};\n\
         card oracle \"{DISENCHANT}\" as $first {{ owner = A; zone = A.hand; }}\n\
         card oracle \"{DISENCHANT}\" as $second {{ owner = A; zone = A.hand; }}\n\
         card oracle \"{ARTIFACT}\" as $a1 {{ owner = B; controller = B; zone = battlefield; }}\n\
         card oracle \"{ARTIFACT}\" as $a2 {{ owner = B; controller = B; zone = battlefield; }}"
    );
    check(
        &pool,
        "A cast $first targeting $a1;\nA cast $second targeting $a2;",
        &[
            "$first.zone = A.graveyard",
            "$second.zone = A.graveyard",
            "$a1.zone = B.graveyard",
            "$a2.zone = B.graveyard",
        ],
    );
}

const CONVOKE_GREEN_PUMP: &str = "072288da-5ba0-4176-b0e6-b3e43ecab2ec";
const CONVOKE_WHITE_PUMP: &str = "d7fa5c42-7cd5-42e7-a42e-724c1a3df96a";
const WHITE_CREATURE: &str = "014d00fc-434a-4b06-84b2-afd930677d61";
const UTILITY_LAND: &str = "cf438848-da86-4db6-b3b8-4dd8570be3b8";
const HYBRID_SAC_MANA: &str = "24472823-d33c-4d96-add1-233116f6f4f7";
const HYBRID_BR_COUNTER: &str = "4eafe158-abff-43e9-aeae-596430c5ce21";
const DESTROY_1BB: &str = "4c054431-3667-4e28-9d68-03b43447c35b";
const BLACK_LAND: &str = "56719f6a-1a6c-4c0a-8d21-18f7d7350b68";
const GREEN_LAND: &str = "b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6";

fn bf(id: &str, alias: &str, extra: &str) -> String {
    format!("card oracle \"{id}\" as ${alias} {{ owner = A; controller = A; zone = battlefield;{extra} }}\n")
}

fn hand(id: &str, alias: &str) -> String {
    format!("card oracle \"{id}\" as ${alias} {{ owner = A; zone = A.hand; }}\n")
}

#[test]
fn convoke_autopay_avoids_tapping_later_attackers() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let old = " controlled_since = before_current_turn;";
    let green = format!(
        "mana A = {{}};\n{}{}{}{}{}",
        bf(BEAR, "attacker", old),
        bf(BEAR, "h1", old),
        bf(BEAR, "h2", old),
        bf(BEAR, "h3", old),
        hand(CONVOKE_GREEN_PUMP, "pump"),
    );
    check(
        &green,
        "A cast $pump targeting $attacker;\nA attack [$attacker] at B;",
        &["$pump.zone = A.graveyard", "$h1.tapped = true", "$h2.tapped = true", "$h3.tapped = true", "$attacker.tapped = true", "B.life = 15"],
    );
    let white = format!(
        "mana A = {{}};\n{}{}{}{}",
        bf(WHITE_CREATURE, "attacker", old),
        bf(WHITE_CREATURE, "h1", old),
        bf(WHITE_CREATURE, "h2", old),
        hand(CONVOKE_WHITE_PUMP, "pump"),
    );
    check(
        &white,
        "A cast $pump targeting $attacker;\nA attack [$attacker] at B;",
        &["$pump.zone = A.graveyard", "$h1.tapped = true", "$h2.tapped = true", "$attacker.tapped = true"],
    );
}

#[test]
fn autopay_avoids_tapping_later_activated_land() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let state = format!(
        "mana A = {{ green: 1 }};\n{}{}{}",
        bf(UTILITY_LAND, "util", ""),
        bf(RED_LAND, "spare", ""),
        hand(BEAR, "bear"),
    );
    check(
        &state,
        "A cast $bear;\nA activate $util ability printed 2 producing blue;",
        &["$bear.zone = battlefield", "$spare.tapped = true", "$util.zone = A.graveyard"],
    );
    let empty_pool = format!(
        "mana A = {{}};\n{}{}{}{}",
        bf(UTILITY_LAND, "util", ""),
        bf(GREEN_LAND, "forest", ""),
        bf(RED_LAND, "spare", ""),
        hand(BEAR, "bear"),
    );
    check(
        &empty_pool,
        "A cast $bear;\nA payment auto;\nA activate $util ability printed 2 producing blue;",
        &["$bear.zone = battlefield", "$forest.tapped = true", "$spare.tapped = true", "$util.zone = A.graveyard"],
    );
    let multi = format!(
        "mana A = {{ green: 1 }};\n{}{}{}{}{}",
        bf(UTILITY_LAND, "util", ""),
        bf(RED_LAND, "s1", ""),
        bf(RED_LAND, "s2", ""),
        bf(BEAR, "target", ""),
        hand(CONVOKE_GREEN_PUMP, "pump"),
    );
    check(
        &multi,
        "A cast $pump targeting $target;\nA activate $util ability printed 2 producing blue;",
        &["$pump.zone = A.graveyard", "$s1.tapped = true", "$s2.tapped = true", "$util.zone = A.graveyard"],
    );
}

#[test]
fn pick_flex_prefers_floating_surplus_over_sacrifice() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let sac = format!(
        "mana A = {{ green: 1 }};\n{}{}",
        bf(HYBRID_SAC_MANA, "bf", " controlled_since = before_current_turn;"),
        hand(HYBRID_SAC_MANA, "hand"),
    );
    check(
        &sac,
        "A cast $hand;\nA activate $bf ability printed 1 producing blue;",
        &["$hand.zone = battlefield", "$bf.zone = A.graveyard"],
    );
}

#[test]
fn pick_flex_prefers_floating_surplus_over_later_needed_colours() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let targets = format!(
        "card oracle \"{BEAR}\" as $t1 {{ owner = B; controller = B; zone = battlefield; }}\n\
         card oracle \"{BEAR}\" as $t2 {{ owner = B; controller = B; zone = battlefield; }}\n"
    );
    let want = ["$hyb.zone = A.graveyard", "$kill.zone = A.graveyard", "$t1.power = 1", "$t2.zone = B.graveyard"];
    let hybrid_pool = format!(
        "mana A = {{ black: 2, red: 2 }};\n{targets}{}{}",
        hand(HYBRID_BR_COUNTER, "hyb"),
        hand(DESTROY_1BB, "kill"),
    );
    check(&hybrid_pool, "A cast $hyb targeting $t1;\nA cast $kill targeting $t2;", &want);
    let black_only = format!(
        "mana A = {{ black: 2, colorless: 1 }};\n{targets}{}{}{}",
        hand(BLACK_LAND, "swamp"),
        hand(HYBRID_BR_COUNTER, "hyb"),
        hand(DESTROY_1BB, "kill"),
    );
    check(&black_only, "A cast $hyb targeting $t1;\nA play $swamp;\nA cast $kill targeting $t2;", &want);
}

#[test]
fn unpayable_trigger_cancel_when_follow_up_choose_is_posed() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let tax_state = format!(
        "turn {{ number = 2; active = B; phase = precombat_main; step = none; }}\n\
         priority {{ holder = B; }}\n\
         mana B = {{ red: 1 }};\n\
         card oracle \"{NONCREATURE_TAX_DRAW}\" as $tax {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{JAB}\" as $j {{ owner = B; zone = B.hand; }}\n\
         zone A.library bottom_to_top {{ card oracle \"{BEAR}\" as $draw; }}"
    );
    // Pass-driven trigger resolution: unpayable {4} auto-declines and poses A's may-draw Choose.
    check(
        &tax_state,
        "B cast $j targeting A hold;\nB pass priority;\nA pass priority;\n\
         B payment cancel;\nA choose for $tax choice 0 = true;",
        &["$draw.zone = A.hand"],
    );
    // Only one player passed priority (trigger not resolving yet): payment cancel is illegal.
    assert_eq!(
        run_once(
            &tax_state,
            "B cast $j targeting A hold;\nB pass priority;\nB payment cancel;",
        )
        .0,
        Code::Illegal,
    );
    // Resolve-driven trigger resolution (non-hold cast stops at A's may-draw Choose).
    check(
        &tax_state,
        "B cast $j targeting A;\nB payment cancel;\nA choose for $tax choice 0 = true;",
        &["$draw.zone = A.hand"],
    );
    // When B can pay {4}, Ask(B) is posed: cancel declines and lets A draw; auto pays and skips draw.
    let payable_tax_state = format!(
        "turn {{ number = 2; active = B; phase = precombat_main; step = none; }}\n\
         priority {{ holder = B; }}\n\
         mana B = {{ red: 1, colorless: 4 }};\n\
         card oracle \"{NONCREATURE_TAX_DRAW}\" as $tax {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{JAB}\" as $j {{ owner = B; zone = B.hand; }}\n\
         zone A.library bottom_to_top {{ card oracle \"{BEAR}\" as $draw; }}"
    );
    check(
        &payable_tax_state,
        "B cast $j targeting A;\nB payment auto;",
        &["$draw.zone = A.library"],
    );
    check(
        &payable_tax_state,
        "B cast $j targeting A;\nB payment cancel;\nA choose for $tax choice 0 = true;",
        &["$draw.zone = A.hand"],
    );

    // Upkeep unpayable sacrifice-unless-pay auto-declines on pass resolution.
    let upkeep_sac_pay_state = format!(
        "turn {{ number = 1; active = A; phase = ending; step = end; }}\n\
         priority {{ holder = A; }}\n\
         mana B = {{ black: 1 }};\n\
         card oracle \"{UPKEEP_PAY_SAC}\" as $c {{ owner = B; controller = B; zone = battlefield; }}"
    );
    check(
        &upkeep_sac_pay_state,
        "A pass priority;\nB pass priority;\nB pass priority;\nA pass priority;\n\
         B payment cancel;",
        &["$c.zone = B.graveyard"],
    );

    // Upkeep unpayable sacrifice triggers a dies trigger that poses a Choose target.
    let soulshift_state = format!(
        "turn {{ number = 1; active = A; phase = ending; step = end; }}\n\
         priority {{ holder = A; }}\n\
         mana B = {{}};\n\
         card oracle \"{UPKEEP_SOULSHIFT}\" as $k {{ owner = B; controller = B; zone = battlefield; }}\n\
         card oracle \"{SPIRIT}\" as $sp {{ owner = B; zone = B.graveyard; }}"
    );
    check(
        &soulshift_state,
        "A pass priority;\nB pass priority;\nB pass priority;\nA pass priority;\n\
         B payment cancel;\nB choose for $k choice 0 = $sp;",
        &["$k.zone = B.graveyard"],
    );
}

#[test]
fn yes_no_accepts_multi_object_sacrifice_lists_and_empty_ordered() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let etb_state = format!(
        "mana A = {{ colorless: 1, black: 2 }};\n\
         card oracle \"{ETB_SAC_FOUR}\" as $ench {{ owner = A; zone = A.hand; }}\n\
         card oracle \"{BEAR}\" as $f1 {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{BEAR}\" as $f2 {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{BEAR}\" as $f3 {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{BEAR}\" as $f4 {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{BEAR}\" as $f5 {{ owner = A; controller = A; zone = battlefield; }}"
    );
    check(
        &etb_state,
        "A cast $ench;\nA choose for $ench choice 0 = [$f1, $f2, $f3, $f4];",
        &[
            "$ench.zone = battlefield",
            "$f1.zone = A.graveyard",
            "$f2.zone = A.graveyard",
            "$f3.zone = A.graveyard",
            "$f4.zone = A.graveyard",
            "$f5.zone = battlefield",
        ],
    );
    check(
        &etb_state,
        "A cast $ench;\nA choose for $ench choice 0 = [];",
        &["$ench.zone = A.graveyard", "$f1.zone = battlefield"],
    );
    // Incomplete, duplicate, and oversized sacrifice lists are illegal.
    for bad in [
        "[$f1, $f2]",
        "[$f1, $f1, $f2, $f3]",
        "[$f1, $f2, $f3, $f4, $f5]",
    ] {
        assert_eq!(
            run_once(
                &etb_state,
                &format!("A cast $ench;\nA choose for $ench choice 0 = {bad};"),
            )
            .0,
            Code::Illegal,
            "{bad}",
        );
    }

    let upkeep_sac_state = format!(
        "turn {{ number = 1; active = B; phase = ending; step = end; }}\n\
         priority {{ holder = B; }}\n\
         card oracle \"{UPKEEP_SAC_TWO_ISLANDS}\" as $ench {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{BLUE_LAND}\" as $one {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{BLUE_LAND}\" as $two {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{BEAR}\" as $other {{ owner = A; controller = A; zone = battlefield; }}"
    );
    check(
        &upkeep_sac_state,
        "B pass priority;\nA pass priority;\nA pass priority;\nB pass priority;\n\
         A choose for $ench choice 0 = [$one, $two];",
        &[
            "$ench.zone = battlefield",
            "$one.zone = A.graveyard",
            "$two.zone = A.graveyard",
        ],
    );
    assert_eq!(
        run_once(
            &upkeep_sac_state,
            "B pass priority;\nA pass priority;\nA pass priority;\nB pass priority;\n\
             A choose for $ench choice 0 = [$one, $other];",
        )
        .0,
        Code::Illegal,
    );

    let ordered_empty_state = format!(
        "turn {{ number = 1; active = B; phase = ending; step = end; }}\n\
         priority {{ holder = B; }}\n\
         card oracle \"{UPKEEP_MAY_COUNTER}\" as $declined {{ owner = A; controller = A; zone = battlefield; }}"
    );
    check(
        &ordered_empty_state,
        "B pass priority;\nA pass priority;\nA pass priority;\nB pass priority;\n\
         A choose for $declined choice 0 = ordered [];",
        &["$declined.zone = battlefield", "$declined.power = 4"],
    );
    check(
        &ordered_empty_state,
        "B pass priority;\nA pass priority;\nA pass priority;\nB pass priority;\n\
         A choose for $declined choice 0 = ordered [$declined];",
        &[
            "$declined.zone = battlefield",
            "$declined.counter[\"+1/+1\"] = 1",
            "$declined.power = 5",
        ],
    );
}

const UPKEEP_ARTIFACT_PAY_TWO: &str = "7a756cd1-29a8-4edf-bb74-fbb5b4020022";
const DAMAGING_TWO_MANA_LAND: &str = "23467047-6dba-4498-b783-1ebc4f74b8c2";
const COUNTER_BLACK_UNLESS_B_OR_3: &str = "3cae0e4b-1827-4ed2-832f-98f8e79941a5";

#[test]
fn mana_ability_during_pay_ask_keeps_mana_and_damage_on_cancel() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let state = format!(
        "turn {{ number = 1; active = B; phase = ending; step = end; }}\n\
         priority {{ holder = B; }}\nmana A = {{}};\n\
         card oracle \"{UPKEEP_ARTIFACT_PAY_TWO}\" as $tax {{ owner = B; controller = B; zone = battlefield; }}\n\
         card oracle \"{ARTIFACT}\" as $art {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{DAMAGING_TWO_MANA_LAND}\" as $land {{ owner = A; controller = A; zone = battlefield; }}"
    );
    let to_ask = "B pass priority;\nA pass priority;\nA pass priority;\nB pass priority;";
    let declined = [
        "$art.zone = A.graveyard",
        "$land.tapped = true",
        "A.life = 18",
        "A.mana[0].kind = colorless",
        "A.mana[0].amount = 2",
    ];
    for act in ["A activate $land ability printed 1;", "A payment activate $land;"] {
        check(&state, &format!("{to_ask}\n{act}\nA payment cancel;"), &declined);
    }
    check(
        &state,
        &format!(
            "{to_ask}\nA activate $land ability printed 1;\n\
             A payment spend colorless;\nA payment spend colorless;\nA payment commit;"
        ),
        &["$art.zone = battlefield", "$land.tapped = true", "A.life = 18"],
    );
}

#[test]
fn one_of_mana_payment_selects_matching_alternative() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let mk = |black: u32| {
        format!(
            "mana A = {{ black: {black} }};\nmana B = {{ black: 2 }};\n\
             card oracle \"{DESTROY_1BB}\" as $spell {{ owner = A; zone = A.hand; }}\n\
             card oracle \"{BEAR}\" as $tgt {{ owner = B; controller = B; zone = battlefield; }}\n\
             card oracle \"{COUNTER_BLACK_UNLESS_B_OR_3}\" as $ctr {{ owner = B; controller = B; zone = battlefield; controlled_since = before_current_turn; }}"
        )
    };
    let head = "A cast $spell targeting $tgt hold;\nA pass priority;\n\
                B activate $ctr ability printed 1 targeting $spell;";
    let spend = |n: usize| "A payment spend black;\n".repeat(n);
    check(
        &mk(6),
        &format!("{head}\n{}A payment commit;\nA pass priority;\nB pass priority;", spend(3)),
        &["$tgt.zone = B.graveyard", "$spell.zone = A.graveyard"],
    );
    check(
        &mk(6),
        &format!("{head}\n{}A payment commit;\nA pass priority;\nB pass priority;", spend(1)),
        &["$tgt.zone = B.graveyard", "$spell.zone = A.graveyard", "A.mana[0].kind = black", "A.mana[0].amount = 2"],
    );
    // Which mana paid is compared after the engine paid: it was never asked.
    assert_eq!(
        run_once(&mk(7), &format!("{head}\n{}A payment commit;", spend(4))).0,
        Code::Unsupported
    );
}

const REGEN: &str = "2e6d3120-d41d-4e48-b33f-0f73c876fe69";
const BB_SHRINK: &str = "494c819d-7d73-432b-8c96-4cb9dcd31094";

/// The `(kind, amount)` rows of `A`'s pool in an observation.
fn pool_rows(out: &str) -> Vec<(String, u32)> {
    let field = |n: usize, f: &str| {
        let key = format!("A.mana[{n}].{f} = ");
        out.lines().find_map(|l| l.strip_prefix(&key)).map(|v| v.trim_end_matches(';').to_string())
    };
    (0..8)
        .map_while(|n| Some((field(n, "kind")?, field(n, "amount")?.parse().ok()?)))
        .collect()
}

fn left(state: &str, actions: &str) -> Vec<(String, u32)> {
    check(state, actions, &[]);
    pool_rows(&run_once(state, actions).1)
}

fn row(kind: &str, n: u32) -> (String, u32) {
    (kind.to_string(), n)
}

#[test]
fn a_payment_spends_the_units_the_player_named() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let pool = format!(
        "mana A = {{ green: 2, colorless: 2 }};\n\
         card oracle \"{BEAR}\" as $b {{ owner = A; zone = A.hand; }}"
    );
    let two_green = "A cast $b;\nA payment spend green;\nA payment spend green;\nA payment commit;";
    assert_eq!(left(&pool, two_green), [row("colorless", 2)]);
    let mixed = "A cast $b;\nA payment spend green;\nA payment spend colorless;\nA payment commit;";
    assert_eq!(left(&pool, mixed), [row("green", 1), row("colorless", 1)]);
    // Units that cannot pay the cost are illegal, not a different payment.
    let short = "A cast $b;\nA payment spend green;\nA payment commit;";
    assert_eq!(run_once(&pool, short).0, Code::Illegal);
    let both_colourless = "A cast $b;\nA payment spend colorless;\nA payment spend colorless;\nA payment commit;";
    assert_eq!(run_once(&pool, both_colourless).0, Code::Illegal);
}

#[test]
fn two_casts_in_a_row_each_spend_their_own_named_units() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let pool = format!(
        "mana A = {{ green: 3, colorless: 2 }};\n\
         card oracle \"{BEAR}\" as $b1 {{ owner = A; zone = A.hand; }}\n\
         card oracle \"{BEAR}\" as $b2 {{ owner = A; zone = A.hand; }}"
    );
    let acts = "A cast $b1;\nA payment spend green;\nA payment spend green;\nA payment commit;\n\
                A cast $b2;\nA payment spend green;\nA payment spend colorless;\nA payment commit;";
    assert_eq!(left(&pool, acts), [row("colorless", 1)]);
}

#[test]
fn an_activation_spends_the_units_the_player_named() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let pool = format!(
        "mana A = {{ green: 2, colorless: 1 }};\n{}",
        bf(REGEN, "r", "")
    );
    let acts = "A activate $r ability printed 1;\nA payment spend green;\nA payment spend green;\nA payment commit;";
    assert_eq!(left(&pool, acts), [row("colorless", 1)]);
}

#[test]
fn an_unscripted_activation_leaves_the_colours_a_later_cast_needs() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let pool = format!(
        "mana A = {{ black: 2, red: 1, green: 1 }};\n{}\
         card oracle \"{BB_SHRINK}\" as $s {{ owner = A; zone = A.hand; }}\n\
         card oracle \"{BEAR}\" as $t {{ owner = B; controller = B; zone = battlefield; }}",
        bf(REGEN, "r", "")
    );
    check(
        &pool,
        "A activate $r ability printed 1;\nA cast $s targeting $t;",
        &["$s.zone = A.graveyard", "$t.zone = B.graveyard"],
    );
}

#[test]
fn named_units_that_cannot_pay_are_illegal() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let pool = format!(
        "mana A = {{ green: 2, colorless: 2 }};\n{}",
        bf(REGEN, "r", "")
    );
    let acts = "A activate $r ability printed 1;\nA payment spend green;\nA payment commit;";
    assert_eq!(run_once(&pool, acts).0, Code::Illegal);
}
