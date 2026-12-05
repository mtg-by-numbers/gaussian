//! A bot defined outside the tree is seated by name through the paired
//! harness. The card data must be present: a run without it fails, never skips.

gx_alloc::install!();

use gx_encode::{Pending, SeatView};
use gx_policy::{Ctx, Info, Policies, Policy, Tier};

const INFO: Info = Info {
    name: "test-first",
    tier: Tier::Experimental,
    needs_autopay: true,
    needs_chars: false,
    memory_bytes: 8,
};

/// Always the first listed action.
struct First;
impl Policy for First {
    fn info(&self) -> &'static Info {
        &INFO
    }
    fn reset(&mut self, _: u64, _: u8) {}
    fn choose(&mut self, _: &SeatView<'_>, _: &Pending<'_>, _: &Ctx) -> u16 {
        0
    }
}

fn argv(args: &[&str]) -> Vec<String> {
    args.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn a_registered_outside_bot_is_seated_by_name() {
    let mut policies = Policies::builtin();
    policies.register(|| Box::new(First)).expect("a free name");
    let out = "target/outside_bot/test-first-vs-hbot.json";
    let a = argv(&[
        "--candidate",
        "test-first",
        "--field",
        "hbot",
        "--seeds",
        "1..1",
        "--commit",
        "test",
        "--out",
        out,
    ]);
    gx_run::pair::run(&a, &policies).expect("the run succeeds");
    let report = std::fs::read_to_string(out).expect("the report file");
    assert!(report.contains("\"candidate\": \"test-first\""), "{report}");
    assert!(report.contains("\"games\": 4,"), "{report}");
    assert!(report.contains("\"stalled\": 0,"), "{report}");

    let a = argv(&[
        "--candidate",
        "nope",
        "--field",
        "hbot",
        "--seeds",
        "1..1",
        "--commit",
        "test",
        "--out",
        "target/outside_bot/nope.json",
    ]);
    let err = gx_run::pair::run(&a, &policies).expect_err("an unknown name is refused");
    assert!(err.contains("\"nope\""), "{err}");
    for name in policies.names() {
        assert!(err.contains(name), "{name} is listed in {err}");
    }
}
