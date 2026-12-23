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
