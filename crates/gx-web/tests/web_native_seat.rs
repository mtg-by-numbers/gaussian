//! A `native-*` bot seat at a web table answers its own decisions (#1215,
//! item 1): a native seat reads none of its wire lines, so the table answers
//! it from the seat's own view (`Session::native_choose`) and the game runs
//! to the person's first decision. A native policy that needs the table's
//! automatic payment is refused when the table is built, as a host refuses
//! it at table start. Skips, saying so, when the card release is absent.

gx_alloc::install!();

use gx_server::session::State;
use gx_web::table::{self, Config, Table};

/// Bot answers one drain may take: far more than one turn of them.
const SLICE: usize = 200_000;

fn cfg(policy: &str, autopay: bool) -> Config {
    Config {
        id: "g1".into(),
        human: 0,
        token: "premade".into(),
        policy: policy.into(),
        seed: 5,
        bot_seed: 6,
        autopay,
    }
}

#[test]
fn a_native_seat_answers_and_the_table_reaches_the_person() {
    let Some(r) = gx_server::real::commander().unwrap_or_else(|e| panic!("{e}")) else {
        println!("web_native_seat: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    for policy in ["native-fixed", "native-random"] {
        let s = table::commander_session(r, table::Seeds::named(5), true, None).unwrap_or_else(|e| panic!("{e}"));
        let mut t = Table::new(s, cfg(policy, true)).unwrap_or_else(|e| panic!("{e}"));
        assert!(
            t.halted().is_none(),
            "{policy}: the table halted at build: {:?}",
            t.halted()
        );
        assert!(t.drain_some(SLICE), "{policy}: the drain stopped short");
        assert!(
            t.halted().is_none(),
            "{policy}: the table halted: {:?}",
            t.halted()
        );
        assert!(
            matches!(t.state(), State::Posed(p) if p.decision.answerer == 0),
            "{policy}: the person's decision is not posed: {:?}",
            t.state()
        );
    }
}

/// `native-random` pays for no spell itself (`gx_policy`'s `needs_autopay`),
/// so a table built without automatic payment could never answer it.
#[test]
fn a_native_seat_without_autopay_is_refused_at_build() {
    let Some(r) = gx_server::real::commander().unwrap_or_else(|e| panic!("{e}")) else {
        println!("web_native_seat: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let s = table::commander_session(r, table::Seeds::named(5), false, None).unwrap_or_else(|e| panic!("{e}"));
    let e = match Table::new(s, cfg("native-random", false)) {
        Err(e) => e,
        Ok(_) => panic!("a native-random table was built with autopay off"),
    };
    assert!(e.contains("autopay"), "{e}");
}
