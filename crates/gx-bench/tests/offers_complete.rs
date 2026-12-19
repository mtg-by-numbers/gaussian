//! The check that no listed cast or activation is a dead end (`examples/offers/mod.rs`,
//! issue #4458; CR 601.2, 602.2b, 734.1): its search on a toy game with a known answer, the
//! hand-made first position, and a few seeded Commander games of the card-data release (skipped,
//! saying so, when it is absent). The games assert the counts add up, never that no fault is
//! found: the check is a report. The seeded boards (`examples/offers/boards.rs`) are a gate:
//! their findings must be exactly the known ones.

gx_alloc::install!();

#[allow(dead_code)]
#[path = "../examples/offers/mod.rs"]
mod offers;

use gx_core::control::{Decision, DecisionKind, Outcome, Topic};
use gx_core::legal::{class, code};
use offers::boards::{self, Boards};
use offers::{Arena, Report, Verdict};

/// A game of questions: a position is the answers so far. After `DEPTH` answers it is a priority
/// decision, over an unchanged store when `dead` says so of the answers' path.
struct Toy {
    trail: Vec<u16>,
    dead: fn(&[u16]) -> bool,
    /// Whether the answer path `[1, 1]` is an engine error.
    boom: bool,
}

const DEPTH: usize = 3;
const FAN: u16 = 3;

fn dec(n: usize) -> Decision {
    let kind = if n == 0 { DecisionKind::Priority } else { DecisionKind::Choose };
    Decision { seat: 0, answerer: 0, kind, topic: Topic::Plain, frame: 0, count: FAN, tag: n as u32 }
}

impl Arena for Toy {
    fn restore(&mut self, from: &Self) {
        self.trail.clone_from(&from.trail);
    }
    fn list(&mut self, _: &Decision) -> Vec<u32> {
        // Entry 0 is the abandon, the way out that finishes nothing.
        let mut v = vec![code(class::DONE, gx_core::control::cast::ABANDON)];
        v.extend((1..FAN).map(|i| code(class::CHOOSE, u32::from(i))));
        v
    }
    fn answer(&mut self, _: &Decision, i: u16) -> Result<Outcome, String> {
        self.trail.push(i);
        if self.boom && self.trail == [1, 1] {
            return Err("toy fault".into());
        }
        Ok(Outcome::Decision(dec(DEPTH.saturating_sub(self.trail.len()))))
    }
    fn same(&self, other: &Self) -> bool {
        (self.dead)(&self.trail) && other.trail.is_empty()
    }
    fn card(&self, _: u16) -> u16 {
        0
    }
    fn board(&self) -> String {
        format!("{:?}", self.trail)
    }
}

fn verdict(dead: fn(&[u16]) -> bool, budget: u32) -> Verdict {
    verdict_with(dead, false, budget)
}

fn verdict_with(dead: fn(&[u16]) -> bool, boom: bool, budget: u32) -> Verdict {
    let (live, mut work) = (Toy { trail: vec![], dead, boom }, Toy { trail: vec![], dead, boom });
    let mut left = budget;
    offers::search(&live, &mut work, &dec(0), &mut vec![1], &mut left)
}

#[test]
fn the_search_tells_a_way_from_a_dead_end_from_the_limit() {
    // Every path ends unchanged: a dead end. One path changes the store: completed.
    assert_eq!(verdict(|_| true, 1000), Verdict::Failed);
    assert_eq!(verdict(|t| t != [1, 2, 2], 1000), Verdict::Completed);
    // The same board with a budget of three nodes: neither a pass nor a failure.
    assert_eq!(verdict(|t| t != [1, 2, 2], 3), Verdict::OverLimit);
    // An engine error on one path, no way on the others: its own verdict, with the text; a way
    // that completes still wins.
    assert_eq!(verdict_with(|_| true, true, 1000), Verdict::Error("toy fault".into()));
    assert_eq!(verdict_with(|t| t != [1, 2, 2], true, 1000), Verdict::Completed);
}

/// On the first position of the issue, an invented creature whose activation needs `{1}`, its own
/// `{T}` and a second creature to tap, beside one whose only mana comes from sacrificing itself:
/// no activation is listed (#4456), so nothing is a dead end. With that fix taken out the
/// activation is listed and `offers --hand` prints `FAIL` for it, one tried, none completed.
#[test]
fn the_hand_made_first_position_lists_no_dead_end() {
    let mut r = Report::default();
    offers::run_hand(300, &mut r);
    assert_eq!((r.decisions, r.failed, r.over_limit + r.errored), (1, 0, 0), "{:?}", r.faults.iter().map(|f| f.code).collect::<Vec<_>>());
    assert_eq!(r.tried, r.completed);
}

#[test]
fn a_few_seeded_games_are_checked() {
    let mut r = Report::default();
    match offers::run_games(1, 2, (3, 4, 300), &mut r) {
        Ok(true) => {}
        Ok(false) => return eprintln!("offers_complete: SKIP: {}", gx_front::ogram::ABSENT),
        Err(e) => panic!("{e}"),
    }
    assert!(r.tried > 0 && r.abilities.len() > 1, "{} tried", r.tried);
    assert_eq!(r.tried, r.completed + r.failed + r.over_limit + r.errored);
    assert_eq!(r.faults.len() as u64, r.failed);
    assert_eq!(r.errors.len() as u64, r.errored);
    eprintln!(
        "offers_complete: decisions={} tried={} completed={} failed={} over_limit={} abilities={}",
        r.decisions, r.tried, r.completed, r.failed, r.over_limit, r.abilities.len()
    );
}

/// `offers --under` on the filter position of the hand-made module ("{1}, {T}: add {U}{B}" beside a
/// source of one unit, a spell that costs {U}{B}): the cast is listed, so nothing is
/// under-offered. With the engine's coupled sources left out of the mana potential (a local edit
/// of `potential::coupled::fill`, run through the binary), the cast is not listed and the check
/// prints `UNDER` after the two mana abilities, the source first and then the filter.
#[test]
fn the_filter_position_lists_its_cast() {
    let mut r = Report::default();
    offers::run_hand_under(300, "filter", &mut r);
    assert_eq!((r.decisions, r.under.listed, r.under.tried, r.under.under), (1, 1, 0, 0));
}

/// The other two (a source that taps another creature, a source that sacrifices another, each
/// with a spell of {G}): the cast is listed.
#[test]
fn the_tap_and_sacrifice_positions_list_their_cast() {
    for which in ["tap", "sac"] {
        let mut r = Report::default();
        offers::run_hand_under(300, which, &mut r);
        assert_eq!((r.decisions, r.under.listed, r.under.tried, r.under.under), (1, 1, 0, 0), "{which}");
    }
}

/// The real-card positions of `hand.rs` (the shapes of #4440, #4455, #3783 twice, #4314): on main
/// each lists its cast, so nothing is under-offered. With the fix of its issue taken out of the
/// engine locally (not committed), the binary prints `UNDER` for each.
#[test]
fn the_real_card_positions_list_their_cast() {
    if gx_front::ogram::default_dir().is_none() {
        return eprintln!("offers_complete: SKIP: {}", gx_front::ogram::ABSENT);
    }
    for which in ["bard", "wood", "parents", "tender", "gate"] {
        let mut r = Report::default();
        offers::run_hand_under(300, which, &mut r);
        assert_eq!((r.decisions, r.under.tried, r.under.under), (1, 0, 0), "{which}");
        assert!(r.under.listed >= 1, "{which}");
    }
}

/// A mana set that unlocks an action: the search finds the sets in either order. The toy's pool
/// listing has one action more than its plain listing; it is listed after mana ability 2 and
/// then 1 (never 1 then 2), and `search` completes it.
#[test]
fn under_finds_the_sets_in_the_order_the_abilities_need() {
    struct Mana {
        done: Vec<u32>,
        asked: Vec<u32>,
    }
    const M1: u32 = gx_core::legal::code(class::MANA, 0x100);
    const M2: u32 = gx_core::legal::code(class::MANA, 0x200);
    const CAST: u32 = gx_core::legal::code(class::CAST, 0x300);
    let unlocked = |d: &[u32]| d == [M2, M1];
    impl Arena for Mana {
        fn restore(&mut self, from: &Self) {
            self.done.clone_from(&from.done);
        }
        fn list(&mut self, d: &Decision) -> Vec<u32> {
            if d.kind == DecisionKind::Choose {
                return vec![code(class::DONE, 0)];
            }
            let mut v = vec![code(class::PASS, 0)];
            v.extend([M1, M2].into_iter().filter(|c| !self.done.contains(c)));
            if self.done == [M2, M1] {
                v.push(CAST);
            }
            v
        }
        fn answer(&mut self, d: &Decision, i: u16) -> Result<Outcome, String> {
            let c = self.list(d)[usize::from(i)];
            self.asked.push(c);
            if d.kind == DecisionKind::Choose {
                return Ok(Outcome::Decision(Decision { kind: DecisionKind::Priority, ..*d }));
            }
            if c == CAST {
                return Ok(Outcome::Decision(Decision { kind: DecisionKind::Choose, ..*d }));
            }
            self.done.push(c);
            Ok(Outcome::Decision(*d))
        }
        fn same(&self, other: &Self) -> bool {
            self.done == other.done && self.asked.is_empty()
        }
        fn card(&self, _: u16) -> u16 {
            0
        }
        fn board(&self) -> String {
            format!("{:?}", self.done)
        }
    }
    let _ = unlocked;
    let mk = || Mana { done: vec![], asked: vec![] };
    let (live, mut work, mut aux) = (mk(), mk(), mk());
    let d = Decision { seat: 0, answerer: 0, kind: DecisionKind::Priority, topic: Topic::Plain, frame: 0, count: 4, tag: 0 };
    let mut left = 100;
    let got = offers::under::reach((&live, &mut work, &mut aux), &d, CAST, &mut vec![], &mut left);
    assert_eq!(got, offers::under::Reach::Found(vec![M2, M1]));
}

/// The invented positions of `hand.rs` with one activation `.1` left out of every priority listing,
/// as a listing that drops it would.
struct Hide(offers::hand::Hand, u32);

impl Arena for Hide {
    fn restore(&mut self, from: &Self) {
        self.0.restore(&from.0);
    }
    fn list(&mut self, d: &Decision) -> Vec<u32> {
        let mut v = self.0.list(d);
        if d.kind == DecisionKind::Priority {
            v.retain(|&c| c != self.1);
        }
        v
    }
    fn flooded(&mut self, d: &Decision) -> Vec<u32> {
        let mut v = self.0.flooded(d);
        v.retain(|&c| c != self.1);
        v
    }
    fn answer(&mut self, d: &Decision, i: u16) -> Result<Outcome, String> {
        self.0.answer(d, i)
    }
    fn force(&mut self, d: &Decision, code: u32) -> Result<Outcome, String> {
        self.0.force(d, code)
    }
    fn activations(&mut self, d: &Decision) -> Vec<u32> {
        self.0.activations(d)
    }
    fn same(&self, other: &Self) -> bool {
        self.0.same(&other.0)
    }
    fn card(&self, slot: u16) -> u16 {
        self.0.card(slot)
    }
    fn board(&self) -> String {
        self.0.board()
    }
}

/// `boards::unlisted` on the position `start` with the seat's first activation hidden (or none):
/// (the activation's code, the codes reported).
fn hidden(start: fn() -> (offers::hand::Hand, Decision), hide: bool) -> (u32, Vec<u32>) {
    let (h, d) = start();
    let mut live = Hide(h, 0);
    let act = live.activations(&d)[0];
    live.1 = if hide { act } else { 0 };
    let (mut work, mut aux) = (Hide(start().0, live.1), Hide(start().0, live.1));
    let plain = live.list(&d);
    let mut b = Boards::default();
    let got = boards::unlisted((&mut live, &mut work, &mut aux), &d, &plain, 300, &mut b);
    (act, got)
}

/// A payable activation the listing does not offer is reported (#6350; CR 602.2b, 605.3a): on
/// the invented position `act` ("{1}, {T}: gain 1 life" beside a source of {G}) with the
/// activation hidden, it is begun without the listing, paid in the window and reported, even
/// though the list over a flooded pool lacks it too. Not hidden, it is listed, and nothing is
/// reported. The first position's activation ("{1}, {T}, tap an untapped creature you control",
/// beside a source that sacrifices itself) cannot be paid: hidden or not (it is not listed,
/// #4456), it is never reported.
#[test]
fn an_unlisted_payable_activation_is_reported() {
    let (act, got) = hidden(offers::hand::Hand::act, true);
    assert_eq!(got, [act]);
    assert_eq!(hidden(offers::hand::Hand::act, false).1, [0u32; 0]);
    for hide in [true, false] {
        assert_eq!(hidden(offers::hand::Hand::start, hide).1, [0u32; 0], "hidden {hide}");
    }
}

/// The boards of seeds `1..=BOARDS` (`offers --boards --seeds 48`).
const BOARDS: u64 = 48;

/// Every disagreement the boards of seeds `1..=BOARDS` show on main, with its issue: (seed,
/// kind, the action's card by Oracle id, issue). The fix of an issue deletes its lines.
#[rustfmt::skip]
const KNOWN: &[(u64, &str, &str, u32)] = &[
    (1, "UNDER", "05075332-6856-4147-a22d-3a5bd1e96b7b", 6244),
    (4, "UNDER", "78b2b68d-6e27-49f3-8373-6e19faf6f679", 6243),
    (4, "UNDER", "00173df7-a584-410c-af1d-ada9c791056a", 6243),
    (26, "UNDER", "09537e9f-6c8e-4849-9d35-d4f3950a64d7", 6245),
    (48, "UNDER", "00cfbea0-e862-468b-90d5-7478eb9847c0", 6243),
];

/// One payment model for listing and paying (#6239; CR 117.1a, 601.2f to 601.2h, 602.2b, 605.3a):
/// on each seeded board every listed cast and activation completes, and every one the seat can
/// pay for in one action is listed (`offers --boards`). A finding not in [`KNOWN`] fails, and so
/// does a known one that is gone, so the list only shrinks. Skips, saying so, without the release.
#[test]
fn the_seeded_boards_list_what_they_can_pay() {
    let pool = match gx_bench::real_cmdr::link::Pool::load() {
        Ok(p) => p,
        Err(gx_bench::real::Missing::Absent) => {
            return eprintln!("offers_complete: SKIP: {}", gx_front::ogram::ABSENT);
        }
        Err(e) => panic!("{e:?}"),
    };
    let mut b = Boards::default();
    boards::run(&pool, &offers::corpus::CORPUS, 1..=BOARDS, 300, &mut b);
    let got: Vec<(u64, &str, &str)> = b.found.iter().map(|(s, f)| (*s, f.kind, f.card)).collect();
    let known: Vec<(u64, &str, &str)> = KNOWN.iter().map(|&(s, k, c, _)| (s, k, c)).collect();
    let new: Vec<_> = got.iter().filter(|f| !known.contains(f)).collect();
    let gone: Vec<_> = KNOWN.iter().filter(|k| !got.contains(&(k.0, k.1, k.2))).collect();
    eprintln!(
        "offers_complete boards: played={} skipped={} listed={} unlisted={} activations={} findings={}",
        b.played, b.skipped, b.listed, b.unlisted, b.activations, got.len()
    );
    assert!(b.played >= BOARDS * 9 / 10, "{} of {BOARDS} boards played", b.played);
    assert!(
        new.is_empty() && gone.is_empty(),
        "new findings (replay: offers --boards --first SEED --seeds 1 --min --trace): {new:?}; \
         gone, delete from KNOWN: {gone:?}"
    );
}
