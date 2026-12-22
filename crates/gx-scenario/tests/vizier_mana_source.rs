//! The source of mana a trigger or a payment by hand made
//! (docs/compliance.md#observations).
//! Needs the pinned release (`.cards/oracle-grammar`): without it each test
//! prints why and passes.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

/// At the first main phase, adds one black mana per charge counter.
const MARKET: &str = "21338b71-37f5-4121-9b84-565025ebcd17";
/// A second card: an artifact (`{T}`: two colorless).
const RING: &str = "6ad8011d-3471-4369-9d68-b264cc027487";

fn have_release() -> bool {
    if gx_front::ogram::default_dir().is_some() {
        return true;
    }
    eprintln!("vizier_mana_source: no .cards/oracle-grammar; skipped");
    false
}

fn run(state: &str, actions: &str) -> (Code, String) {
    let src = format!(
        "compliance = 5;\nid = \"gx.source\";\ncase = \"source\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n{state}\n}}\nactions {{\n{actions}\n}}\n"
    );
    let (code, out) = answer(src.as_bytes());
    (code, String::from_utf8(out).expect("UTF-8"))
}

fn card(alias: &str, id: &str, zone: &str, more: &str) -> String {
    let controller = if zone == "battlefield" {
        "controller = A; "
    } else {
        ""
    };
    format!("card oracle \"{id}\" as ${alias} {{ owner = A; {controller}zone = {zone}; {more}}}\n")
}

/// CR 106.4, 603.2: mana a triggered ability added is its source's.
#[test]
fn a_triggers_mana_names_its_source() {
    if !have_release() {
        return;
    }
    for counters in [1, 3] {
        let state = format!(
            "turn {{ number = 2; active = A; phase = beginning; step = draw; upcoming = [B, A]; }}\n\
             priority {{ holder = A; started_with = A; passed = []; }}\n{}",
            card(
                "market",
                MARKET,
                "battlefield",
                &format!("counters = {{ \"charge\": {counters} }}; ")
            ),
        );
        let pass = "A pass priority;\nB pass priority;";
        let (code, out) = run(&state, &format!("{pass}\n{pass}"));
        assert_eq!(code, Code::Legal, "{out}");
        for fact in [
            format!("A.mana[0].amount = {counters};\n"),
            "A.mana[0].source = $market;\n".to_owned(),
        ] {
            assert!(out.contains(&fact), "{fact} missing from\n{out}");
        }
    }
}

/// CR 605.3a: mana activated while a cost is paid by hand is its source's.
#[test]
fn mana_activated_during_a_payment_names_its_source() {
    if !have_release() {
        return;
    }
    // The artifact makes two and the spell takes one: the other stays.
    let state = format!(
        "{}{}",
        card("ring", RING, "battlefield", ""),
        card("second", RING, "hand", ""),
    );
    let (code, out) = run(
        &state,
        "A cast $second;\nA payment activate $ring;\nA payment commit;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    assert!(out.contains("A.mana[0].source = $ring;\n"), "{out}");
}
