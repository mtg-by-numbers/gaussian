//! A clairvoyant seat (a bot that reads every hidden zone) is refused at a
//! live table: a `create` that names one is an error, with the reason, and
//! the seat kinds a table accepts are unchanged.

gx_alloc::install!();

use gx_server::{table, wire};

fn create(kinds: [&str; 4]) -> Result<table::Create, String> {
    let seats: Vec<String> = kinds.iter().map(|k| format!("\"{k}\"")).collect();
    let line = format!(
        "{{\"t\":\"create\",\"v\":1,\"format\":0,\"seats\":[{}]}}",
        seats.join(",")
    );
    table::read_create(&wire::read(&line)?)
}

#[test]
fn a_clairvoyant_seat_is_refused_with_its_reason() {
    for kind in ["clairvoyant", "clairvoyant:first", "clairvoyant/random"] {
        let e = create(["human", "fixed", kind, "random"]).expect_err(kind);
        assert!(e.contains("clairvoyant seat is refused"), "{kind}: {e}");
        assert!(table::refusal(kind).is_some(), "{kind}");
        assert!(!table::kind_ok(kind), "{kind}");
    }
}

#[test]
fn the_masked_kinds_are_still_accepted() {
    let c = create(["human", "fixed", "random", "fixed"]).expect("accepted");
    assert_eq!(
        c.seats,
        ["human", "fixed", "random", "fixed"].map(String::from)
    );
    assert!(create(["human", "nope", "fixed", "fixed"]).is_err());
    assert!(
        ["human", "fixed", "random"]
            .iter()
            .all(|k| table::refusal(k).is_none())
    );
}
