//! #1461 item 47: a terminal client's convoke/improvise options (CR 702.51a,
//! 702.126a) name the permanent they tap and the pip they pay. The wire sends
//! `"src"` and `"pip"` and no `"n"` for them (`gx-server::view::operand`), so
//! each option's line must read the pip, not an absent operand.

gx_alloc::install!();

use gx_client::term::{Client, Def};
use gx_server::wire::{self, Value};

/// The tapped permanent's card and name.
const CARD: i64 = 142;
const NAME: &str = "Stub Convoke Bear";

/// One wire `choose` option for the tapped permanent, paying `pip`, with no
/// `"n"`.
fn option(pip: i64) -> Value {
    wire::read(&format!(
        r#"{{"id": 1, "act": "choose", "own": 0, "pip": {pip},
             "src": {{"o": 37, "card": 142, "own": 0, "ctl": 0}}}}"#
    ))
    .unwrap_or_else(|e| panic!("{e}"))
}

/// The two payments render differently and show their pip: `{W}` for the
/// white pip, `{1}` for a generic one. On main both render `choose <card> #0`.
#[test]
fn convoke_pay_options_label_the_pip_they_pay() {
    let mut c = Client::new(0);
    c.defs.insert(
        CARD,
        Def {
            name: NAME.to_owned(),
            pt: (2, 2),
            cost: vec![0, 0, 0, 0, 1, 0, 0, 0],
            ..Def::default()
        },
    );
    let white = c.option_text(&option(0));
    let generic = c.option_text(&option(7));
    assert!(
        white.contains(NAME),
        "the white option names the permanent it taps: {white:?}"
    );
    assert!(
        generic.contains(NAME),
        "the generic option names the permanent it taps: {generic:?}"
    );
    assert!(
        white.contains("{W}"),
        "the white option names its pip: {white:?}"
    );
    assert!(
        generic.contains("{1}"),
        "the generic option names its pip: {generic:?}"
    );
    assert_ne!(white, generic, "the two payments render the same");
}
