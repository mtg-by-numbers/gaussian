//! `payment cancel`, `cancel decision` and the mana a payment picks for
//! itself (docs/compliance.md#driving; CR 118.12, 601.2h, 602.2b, 707.10c).
//! Needs the pinned release (`.cards/oracle-grammar`): without it each test
//! prints why and passes.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

/// Runs a case; `None` without the release.
fn run(state: &str, acts: &str) -> Option<(Code, String)> {
    if gx_front::ogram::default_dir().is_none() {
        eprintln!("vizier_cancel: no .cards/oracle-grammar; skipped");
        return None;
    }
    let src = format!(
        "compliance = 5; id = \"gx.can\"; case = \"can\"; rules = \"r\"; oracle = \"o\"; \
         defaults = isolated_action_v3; state {{ {state} }} actions {{ {acts} checkpoint; assert_replay; }}"
    );
    let (code, out) = answer(src.as_bytes());
    Some((code, String::from_utf8(out).expect("UTF-8")))
}

fn legal(state: &str, acts: &str, facts: &[&str]) {
    let Some((code, out)) = run(state, acts) else {
        return;
    };
    assert_eq!(code, Code::Legal, "{acts}\n{out}");
    for f in facts {
        assert!(out.contains(&format!("{f};\n")), "{f} missing from\n{out}");
    }
}

fn card(id: &str, alias: &str, owner: &str, zone: &str) -> String {
    format!("card oracle \"{id}\" as ${alias} {{ owner = {owner}; controller = {owner}; zone = {zone}; }}\n")
}

const BODY: &str = "b193a6df-da22-4e3c-a086-5b02c604089e";
/// An artifact, never the answer here.
const PROP: &str = "17dbbca3-ac1c-4d4e-9618-3e66ac3ccd24";
/// A 5/4 that has its controller blight 2 unless they pay for it.
const BLIGHTER: &str = "77217a66-4ba8-443f-b915-178cfcc233e1";

/// CR 118.12: cancelling the payment nobody can make leaves the choice after
/// it to the case.
#[test]
fn a_declined_entry_payment_leaves_the_choice_after_it_open() {
    let state = card(BODY, "body", "A", "battlefield")
        + &card(BODY, "enemy", "B", "battlefield")
        + &card(PROP, "prop", "A", "battlefield")
        + "mana A = { red: 3 };";
    legal(
        &state,
        &format!("A cast oracle \"{BLIGHTER}\" as $s; A payment cancel; A choose for $s choice 0 = $body;"),
        &["$s.zone = battlefield", "$s.power = 5", "$body.counter[\"-1/-1\"] = 2"],
    );
}

const FIRST: &str = "df702285-3577-47cc-aa1e-868921cdf6f2";
/// A storm spell with one target.
const STORM: &str = "2145329d-49df-4f4a-b7d7-3cc2f64639d3";
const TARGET: &str = "a3fb7228-e76b-4e96-a40e-20b5fed75685";

/// CR 702.40a, 707.10c: cancelling the choice of new targets keeps the copy's.
#[test]
fn a_copy_keeps_its_target_when_the_choice_is_cancelled() {
    let state = String::from("mana A = { colorless: 5, red: 2, white: 1 };")
        + &card(STORM, "storm", "A", "hand")
        + &card(FIRST, "first", "A", "hand")
        + &card(TARGET, "original", "B", "battlefield")
        + &card(TARGET, "other", "B", "battlefield");
    let both = "A pass priority; B pass priority; ";
    legal(
        &state,
        &format!(
            "A cast $first hold; {both} A cast $storm targeting $original hold; {both} \
             A cancel decision; {both} {both}"
        ),
        &["$original.zone = B.graveyard", "$other.zone = battlefield", "stack.objects = []"],
    );
}

/// A two-mana creature: one red, one of anything.
const ONE_RED: &str = "50608184-90d3-43d2-a221-deb186c78323";

/// CR 107.4a, 601.2h: the case names the symbol each unit pays.
#[test]
fn a_unit_pays_the_symbol_the_case_names() {
    let state = card(ONE_RED, "s", "A", "hand") + "mana A = { white: 1, red: 1 };";
    let pay = |white: u8, red: u8| {
        format!("A cast $s; A payment spend white for {white}; A payment spend red for {red}; A payment commit;")
    };
    legal(&state, &pay(0, 1), &["$s.zone = battlefield"]);
    if let Some((code, out)) = run(&state, &pay(1, 0)) {
        assert_eq!(code, Code::Illegal, "{out}");
    }
}

/// An artifact: {2}: a charge counter; a charge counter: one mana of any colour.
const ARRAY: &str = "91303465-4b98-4ecc-82f4-cfd2f9a0f8a7";
const BLUE_ONE: &str = "381fa2a9-69fc-4558-a0ac-fb99c6f8d77f";

/// CR 601.2g, 605.3a: a mana ability of any colour adds the one the cost lacks.
#[test]
fn a_mana_ability_the_payment_picks_adds_the_missing_colour() {
    let state = card(ARRAY, "array", "A", "battlefield")
        + &card(BLUE_ONE, "s", "A", "hand")
        + "mana A = { colorless: 2 };";
    legal(
        &state,
        "A activate $array ability printed 1; A cast $s;",
        &["$s.zone = battlefield", "stack.objects = []"],
    );
}

/// Disguise {2} and two black-or-red symbols.
const DISGUISED: &str = "5cf3727b-eb7b-414e-982c-3acf4c05ddf1";
/// An instant for {1}{B}.
const KILL: &str = "8f968470-ce00-43a3-95f5-2e3fe987be19";

/// CR 107.4e, 602.2b: a turning face up pays its hybrid symbols with the
/// colour the case does not need later.
#[test]
fn a_turn_up_leaves_the_colour_a_later_spell_needs() {
    let state = card(DISGUISED, "d", "A", "hand")
        + &card(BODY, "x", "B", "battlefield")
        + "mana A = { red: 2, black: 1, colorless: 6 };";
    legal(
        &state,
        &format!(
            "A activate $d ability printed 2; A activate $d ability printed 2; \
             A cast oracle \"{KILL}\" as $k targeting $x;"
        ),
        &["$d.face_down = false", "$x.zone = B.graveyard"],
    );
}

/// CR 118.12, 601.2g: a tax paid as a spell resolves is paid with a counter
/// removed for mana when nothing else pays it.
#[test]
fn a_tax_at_resolution_is_paid_with_a_counter_ability() {
    legal(
        "mana A = { blue: 3, black: 1, colorless: 5 }; card oracle \
         \"5ea3e672-ae14-49a4-badb-f713497dd126\" as $army { owner = A; controller = A; zone = \
         battlefield; counters = { \"+1/+1\": 2 }; } card oracle \
         \"bbb2ac2e-de5c-441a-9707-5ced64df43a6\" as $mask { owner = A; zone = hand; } card \
         oracle \"5208a5f2-eebe-4adc-8f29-543b60116817\" as $sicken { owner = A; zone = hand; } \
         card oracle \"c81ca8ff-92f3-481e-82f7-0673b6c74ea0\" as $draw { owner = A; zone = hand; \
         } card oracle \"3ece897d-5b52-4fca-9f97-d7e864134c0b\" as $subject { owner = A; zone = \
         hand; } card oracle \"b2c6aa39-2d2a-459c-a555-fb48ba993373\" as $drawn { owner = A; zone \
         = library; }",
        "A cast $sicken targeting $army; A cast $mask targeting $army; A activate $mask ability \
         printed 2; A choose for $mask choice 0 = Army; A cast $draw hold; A cast $subject \
         targeting $draw hold; A activate $army ability printed 2 producing green; A pass \
         priority; B pass priority; A payment auto; A choose for $subject choice 0 = $army; A \
         pass priority; B pass priority;",
        &[
            "$subject.zone = A.graveyard",
            "$draw.zone = A.graveyard",
            "$drawn.zone = A.hand",
            "$army.counter[\"+1/+1\"] = 2",
        ],
    );
}

/// A land: {T} for {C}, or {1} and {T} for one mana of any colour.
const PAID_LAND: &str = "f15fb0cc-8e96-4f03-94d0-b51410415afd";
const ISLAND: &str = "b2c6aa39-2d2a-459c-a555-fb48ba993373";

/// CR 605.3a, 602.2b, 734.1: a mana ability that costs mana opens a payment with
/// an empty pool; cancelling it leaves both lands untapped, and paying it taps both.
#[test]
fn a_paid_mana_abilitys_payment_is_cancelled_or_paid() {
    let state = card(PAID_LAND, "paid", "A", "battlefield") + &card(ISLAND, "land", "A", "battlefield");
    let open = "A activate $paid ability printed 3 producing red;";
    legal(
        &state,
        &format!("{open} checkpoint; A payment cancel;"),
        &["$paid.tapped = false", "$land.tapped = false"],
    );
    legal(
        &state,
        &format!("{open} A payment cancel; {open} A payment activate $land; A payment commit;"),
        &["$paid.tapped = true", "$land.tapped = true", "A.mana[0].kind = red", "A.mana[0].source = $paid"],
    );
}
