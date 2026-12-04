//! A seat kind whose policy does not pay for its own spells needs the
//! table's automatic payment. One rule, `table::check_autopay`, answers for
//! every door: a lobby's table (`Host::start`, at table build) and the
//! command line `gx-server --seats ...` alike.

gx_alloc::install!();

use gx_server::table;

fn seats(kinds: [&str; 4]) -> Vec<String> {
    kinds.map(String::from).to_vec()
}

#[test]
fn a_bot_that_cannot_pay_is_named_with_its_seat() {
    let e = table::check_autopay(&seats(["human", "native-random", "fixed", "random"]), false)
        .expect_err("seat 1 cannot pay");
    assert!(e.contains("seat 1"), "{e}");
    assert!(e.contains("native-random"), "{e}");
    assert!(e.contains("automatic payment"), "{e}");
}

#[test]
fn the_same_seats_pay_with_automatic_payment() {
    table::check_autopay(&seats(["human", "native-random", "fixed", "random"]), true)
        .expect("automatic payment is on");
}

#[test]
fn the_plain_command_line_is_untouched() {
    table::check_autopay(&seats(["human", "fixed", "random", "fixed"]), false)
        .expect("no seat here pays for another");
}

#[test]
fn the_command_line_asks_the_one_rule() {
    assert!(
        include_str!("../src/bin/gx-server.rs").contains("check_autopay("),
        "gx-server's seat check must be table::check_autopay"
    );
}
