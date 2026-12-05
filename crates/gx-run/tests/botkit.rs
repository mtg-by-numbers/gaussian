//! The bot conformance kit on four wrong bots, each failing with its own
//! typed reason, and on the two registered bots that must pass. The card data
//! must be present: a run without it fails, never skips.

gx_alloc::install!();

use gx_encode::{Pending, SeatView};
use gx_policy::{Ctx, Info, Policies, Policy, Tier};
use gx_run::botkit::{Cfg, Failure, check};

const INFO: Info = Info {
    name: "wrong",
    tier: Tier::Experimental,
    needs_autopay: true,
    needs_chars: false,
    memory_bytes: 8,
};

/// Allocates inside `choose`.
struct Leaky;
impl Policy for Leaky {
    fn info(&self) -> &'static Info {
        &INFO
    }
    fn reset(&mut self, _: u64, _: u8) {}
    fn choose(&mut self, _: &SeatView<'_>, _: &Pending<'_>, _: &Ctx) -> u16 {
        let v = core::hint::black_box(Box::new(1u8));
        core::hint::black_box(&v);
        0
    }
}

/// Answers one past the end of the list.
struct Wild;
impl Policy for Wild {
    fn info(&self) -> &'static Info {
        &INFO
    }
    fn reset(&mut self, _: u64, _: u8) {}
    fn choose(&mut self, _: &SeatView<'_>, p: &Pending<'_>, _: &Ctx) -> u16 {
        u16::try_from(p.codes.len()).unwrap_or(u16::MAX)
    }
}

/// Keeps a counter that `reset` does not clear.
#[derive(Default)]
struct Sticky(usize);
impl Policy for Sticky {
    fn info(&self) -> &'static Info {
        &INFO
    }
    fn reset(&mut self, _: u64, _: u8) {}
    fn choose(&mut self, _: &SeatView<'_>, p: &Pending<'_>, _: &Ctx) -> u16 {
        self.0 += 1;
        u16::try_from(self.0 % p.codes.len().max(1)).unwrap_or(0)
    }
}

/// Answers from the wall clock.
struct Clocked;
impl Policy for Clocked {
    fn info(&self) -> &'static Info {
        &INFO
    }
    fn reset(&mut self, _: u64, _: u8) {}
    #[allow(clippy::disallowed_methods)]
    fn choose(&mut self, _: &SeatView<'_>, p: &Pending<'_>, _: &Ctx) -> u16 {
        let ns = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos());
        u16::from(ns & 1 == 1 && p.codes.len() > 1)
    }
}

const CHARS: Info = Info {
    needs_chars: true,
    ..INFO
};

/// Whether the view carries derived characteristics: a listed object shows
/// card types only through the `chars` view.
fn has_chars(v: &SeatView<'_>) -> bool {
    v.objects().any(|o| o.types != 0)
}

/// Needs the characteristics view and the card facts, and answers out of
/// range when either is missing from a decision that lists objects.
struct Reader;
impl Policy for Reader {
    fn info(&self) -> &'static Info {
        &CHARS
    }
    fn reset(&mut self, _: u64, _: u8) {}
    fn choose(&mut self, v: &SeatView<'_>, p: &Pending<'_>, _: &Ctx) -> u16 {
        let facts = v
            .objects()
            .filter(|o| o.known && o.card != 0)
            .all(|o| v.facts_of(&o, p).is_some());
        if v.object_count() > 0 && !(has_chars(v) && facts) {
            return u16::try_from(p.codes.len()).unwrap_or(u16::MAX);
        }
        0
    }
}

/// Answers out of range only when the characteristics view is there.
struct Hostile(&'static Info);
impl Policy for Hostile {
    fn info(&self) -> &'static Info {
        self.0
    }
    fn reset(&mut self, _: u64, _: u8) {}
    fn choose(&mut self, v: &SeatView<'_>, p: &Pending<'_>, _: &Ctx) -> u16 {
        if has_chars(v) {
            u16::try_from(p.codes.len()).unwrap_or(u16::MAX)
        } else {
            0
        }
    }
}

/// Small enough for a debug build: two seeds, games cut at the cap.
fn cfg() -> Cfg {
    Cfg {
        seeds: vec![11, 12],
        cap: 1_500,
    }
}

fn fails(make: &dyn Fn() -> Box<dyn Policy + Send>) -> Failure {
    match check(make, &cfg()) {
        Err(f) => f,
        Ok(r) => panic!("the kit passed a wrong bot: {r:?}"),
    }
}

#[test]
fn leaky_allocates() {
    let f = fails(&|| Box::new(Leaky));
    assert!(
        matches!(
            f,
            Failure::Allocated {
                decision: 0,
                count: 1..,
                ..
            }
        ),
        "{f:?}"
    );
}

#[test]
fn wild_is_out_of_range() {
    let f = fails(&|| Box::new(Wild));
    assert!(matches!(f, Failure::OutOfRange { .. }), "{f:?}");
}

#[test]
fn sticky_differs_alone_from_the_series() {
    let f = fails(&|| Box::<Sticky>::default());
    assert!(
        matches!(f, Failure::SeriesDiffers { seed: 12, .. }),
        "{f:?}"
    );
}

#[test]
fn clocked_differs_on_replay() {
    let f = fails(&|| Box::new(Clocked));
    assert!(
        matches!(f, Failure::ReplayDiffers { seed: 11, .. }),
        "{f:?}"
    );
}

#[test]
fn registered_bots_pass() {
    let policies = Policies::builtin();
    for name in ["hbot", "heuristic"] {
        let make = || -> Box<dyn Policy + Send> { policies.make(name).expect("registered") };
        let r = check(&make, &cfg()).unwrap_or_else(|f| panic!("{name}: {f:?}"));
        // Two seeds: a series, each alone, and the replay of the first.
        assert_eq!(r.games, 5, "{name}: {r:?}");
        assert!(r.decisions > 100, "{name}: a real game: {r:?}");
        assert_eq!(r.kinds.values().sum::<u64>(), r.decisions, "{name}");
        assert!(r.kinds.contains_key("Priority"), "{name}: {r:?}");
    }
}

#[test]
fn a_bot_that_reads_chars_and_facts_passes() {
    let r = check(&|| Box::new(Reader), &cfg()).unwrap_or_else(|f| panic!("{f:?}"));
    assert!(r.decisions > 100, "{r:?}");
}

#[test]
fn the_chars_view_is_attached_only_when_info_asks() {
    let f = fails(&|| Box::new(Hostile(&CHARS)));
    assert!(matches!(f, Failure::OutOfRange { .. }), "{f:?}");
    // The same bot without `needs_chars` is given no view, so it never errs.
    check(&|| Box::new(Hostile(&INFO)), &cfg()).unwrap_or_else(|f| panic!("{f:?}"));
}
