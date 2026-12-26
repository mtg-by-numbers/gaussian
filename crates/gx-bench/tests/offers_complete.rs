//! The check that no listed cast or activation is a dead end (`examples/offers/mod.rs`,
//! issue #4458; CR 601.2, 602.2b, 734.1): its search on a toy game with a known answer, the
//! hand-made first position, and a few seeded Commander games of the card-data release (skipped,
//! saying so, when it is absent). The games assert the counts add up, never that no fault is
//! found: the check is a report. The seeded boards (`examples/offers/boards.rs`) are a gate:
//! their findings must be exactly the known ones, and none may be `ILLEGAL` (a payment the window
//! accepts in an order the rules forbid, `examples/offers/order.rs`, #6397).

gx_alloc::install!();

#[allow(dead_code)]
#[path = "../examples/offers/mod.rs"]
mod offers;

use gx_core::control::{Decision, DecisionKind, Outcome, Topic};
use gx_core::legal::{class, class_of, code};
use gx_state::mutant::limit::Limit;
use offers::boards::{self, Boards};
use offers::hand::Hand;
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
    assert_eq!(r.tried, r.completed + r.failed + r.over_limit + r.errored + r.illegal);
    assert_eq!(r.faults.len() as u64, r.failed);
    assert_eq!(r.errors.len() as u64, r.errored);
    let illegal: Vec<_> = r.illegals.iter().map(|f| (f.seed, f.code, &f.error)).collect();
    assert!(illegal.is_empty(), "paid in an order the rules forbid: {illegal:?}");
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
    assert!(got.iter().all(|g| g.1.is_none()), "{got:?}");
    (act, got.into_iter().map(|g| g.0).collect())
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

/// Seeds past `BOARDS` checked beside them, each holding a shape an issue named, so a fix that
/// regresses is a new finding: 3837, a mana ability that taps another creature beside a convoke
/// spell whose green only the creature it would tap pays (#6473); 1768, a sacrifice outlet beside a
/// creature a land's leg taps and a creature that sacrifices itself for mana, where the outlet
/// must take both (#6514); 6020, a creature that sacrifices itself for mana, whose card an escape
/// may exile; 7479 and 5263, a graveyard-exile creature an escape leaves no card, which a mana
/// ability's cost may tap (#6480); 8136 and 9636, a forage source and another graveyard exile, or
/// forage beside convoke, sharing the graveyard (#6529); 2700, 5283, 5578 and 6640, a sacrifice
/// outlet read before a creature that discards a card and sacrifices itself for mana, which must
/// make its own mana instead (#6528); 8825, an escape whose graveyard is a card short until a mana
/// ability's own sacrifice puts one there (#6546); 3269, a convoke spell beside a mana ability that
/// taps a creature counted for its own graveyard-exiling mana, and 9048, a mana ability tapping two
/// creatures, one of them counted for its own mana (#6529).
const SHAPES: &[u64] = &[
    3837, 1768, 6020, 7479, 5263, 8136, 9636, 2700, 5283, 5578, 8825, 3269, 9048, 789, 6640,
];

/// Where each part of these boards begins, by its place in `1..=BOARDS` and then [`SHAPES`], and the end:
/// a test for each part, as all in one take the whole time limit. Seeds 24 and 6640 take as long as a part.
const PARTS: [usize; 6] = [0, 23, 24, 48, 62, 63];

const _: () = assert!(PARTS[5] == BOARDS as usize + SHAPES.len());

/// Every disagreement the boards of seeds `1..=BOARDS` and [`SHAPES`] show on main, with its
/// issue: (seed, kind, the action's card by Oracle id, issue). The fix of an issue deletes its
/// lines. None is left.
#[rustfmt::skip]
const KNOWN: &[(u64, &str, &str, u32)] = &[];

/// Every limit of the payment code (`gx_state::mutant::limit`) that the boards of this file reach
/// on main, with the issue that owns it: (card set, seed, limit, issue). At a limit the engine
/// gives up an exact answer, so on a board this small it is a fault until shown otherwise.
#[rustfmt::skip]
const LIMITS: &[(&str, u64, Limit, u32)] = &[
    ("herd", 3, Limit::Walks, 6653),
    ("herd", 4, Limit::Walks, 6653),
    ("herd", 7, Limit::Walks, 6653),
    ("herd", 57, Limit::Starved, 6653),
    ("herd", 57, Limit::Walks, 6653),
    // Left out: an ability with a cost past mana and {T}, announced inside another such one before its own
    // mana is there; making that mana first and then announcing it is listed, and pays.
    ("corpus", 27, Limit::UndoRoom, 7526),
    ("corpus", 41, Limit::UndoRoom, 7526),
    ("corpus", 5283, Limit::UndoRoom, 7526),
];

/// Fails when a board of `seeds` in `set` or a copy played on from it met a question with no answer
/// (clauses 1 and 3 of `R-OFF-4`: posed, or ended by the engine's net; CR 601.2, 734.1), and
/// when it reaches a limit that is not in [`LIMITS`] or no longer reaches one that is: that list
/// only shrinks. What the tool itself begins without a listing (`forced`) may have no answer. A
/// release build notes neither.
fn check_limits(set: &str, seeds: &[u64], b: &Boards) {
    if !cfg!(debug_assertions) {
        return;
    }
    let empty = |k: &str| k.starts_with("R-OFF-4/1 ") || k.starts_with("R-OFF-4/3 ");
    let empty: Vec<_> = b.monitors.found.iter().filter(|(k, _)| empty(k) && !k.ends_with(" forced")).collect();
    let empty: Vec<_> = empty.iter().map(|(k, s)| (k, s.seed, s.detail)).collect();
    assert!(empty.is_empty(), "{set}: a question with no answer (clause, seed, frame): {empty:?}");
    let known: Vec<(u64, Limit)> = LIMITS.iter().filter(|k| k.0 == set && seeds.contains(&k.1)).map(|k| (k.1, k.2)).collect();
    let new: Vec<_> = b.limits.iter().filter(|l| !known.contains(l)).collect();
    let gone: Vec<_> = known.iter().filter(|k| !b.limits.contains(k)).collect();
    assert!(
        new.is_empty() && gone.is_empty(),
        "{set}: limits reached on a small board: {new:?}; no longer reached, delete from LIMITS: {gone:?}"
    );
}

/// One payment model for listing and paying (#6239; CR 117.1a, 601.2f to 601.2h, 602.2b, 605.3a):
/// on each seeded board every listed cast and activation completes, and every one the seat can
/// pay for in one action is listed (`offers --boards`). A finding not in [`KNOWN`] fails, and so
/// does a known one that is gone, so the list only shrinks. Skips, saying so, without the release.
fn the_seeded_boards_list_what_they_can_pay(part: usize) {
    let pool = match gx_bench::real_cmdr::link::Pool::load() {
        Ok(p) => p,
        Err(gx_bench::real::Missing::Absent) => {
            return eprintln!("offers_complete: SKIP: {}", gx_front::ogram::ABSENT);
        }
        Err(e) => panic!("{e:?}"),
    };
    let mut b = Boards::default();
    let all: Vec<u64> = (1..=BOARDS).chain(SHAPES.iter().copied()).collect();
    let seeds = &all[PARTS[part]..PARTS[part + 1]];
    boards::run(&pool, &offers::corpus::CORPUS, seeds.iter().copied(), 300, &mut b);
    // `ONEOPT` (#6499) is counted by decision kind in the sweep, never a gate: its findings are
    // the open work of the engine's own questions.
    let got: Vec<(u64, &str, &str)> = b
        .found
        .iter()
        .filter(|(_, f)| f.kind != "ONEOPT")
        .map(|(s, f)| (*s, f.kind, f.card))
        .collect();
    let known: Vec<_> = KNOWN.iter().filter(|k| seeds.contains(&k.0)).map(|k| (k.0, k.1, k.2)).collect();
    let new: Vec<_> = got.iter().filter(|f| !known.contains(f)).collect();
    let gone: Vec<_> = known.iter().filter(|k| !got.contains(k)).collect();
    eprintln!(
        "offers_complete boards: played={} skipped={} listed={} unlisted={} activations={} findings={}",
        b.played, b.skipped, b.listed, b.unlisted, b.activations, got.len()
    );
    assert!(b.played * 10 >= seeds.len() as u64 * 9, "{} of {} boards played", b.played, seeds.len());
    // A payment the window accepts in an order the rules forbid is a rules bug, never a known
    // finding (#6397).
    let illegal: Vec<_> = b.found.iter().filter(|(_, f)| f.kind == "ILLEGAL").collect();
    assert!(illegal.is_empty(), "paid in an order the rules forbid: {illegal:?}");
    assert!(
        new.is_empty() && gone.is_empty(),
        "new findings (replay: offers --boards --first SEED --seeds 1 --min --trace): {new:?}; \
         gone, delete from KNOWN: {gone:?}"
    );
    check_limits("corpus", seeds, &b);
}

#[test]
fn the_first_seeded_boards_list_what_they_can_pay_shard_a() {
    the_seeded_boards_list_what_they_can_pay(0);
}

#[test]
fn the_board_of_seed_24_lists_what_it_can_pay_shard_c() {
    the_seeded_boards_list_what_they_can_pay(1);
}

#[test]
fn the_other_seeded_boards_list_what_they_can_pay_shard_d() {
    the_seeded_boards_list_what_they_can_pay(2);
}

#[test]
fn the_named_shapes_list_what_they_can_pay_shard_e() {
    the_seeded_boards_list_what_they_can_pay(3);
}

#[test]
fn the_board_of_seed_6640_lists_what_it_can_pay_shard_f() {
    the_seeded_boards_list_what_they_can_pay(4);
}

/// The board of `seed` (#6571), whose payable cast or activation is listed only because the payment
/// judge is asked: a source or a card that two costs want, given to the wrong one by the count of the
/// mana. Every payable play is listed, and every listed one completes (CR 601.2g, 601.2h, 602.2b,
/// 605.3a). A test for each seed, as one takes seconds in a debug build.
fn lists_what_it_can_pay(seed: u64) {
    let pool = match gx_bench::real_cmdr::link::Pool::load() {
        Ok(p) => p,
        Err(gx_bench::real::Missing::Absent) => {
            return eprintln!("offers_complete: SKIP: {}", gx_front::ogram::ABSENT);
        }
        Err(e) => panic!("{e:?}"),
    };
    let mut b = Boards::default();
    boards::run(&pool, &offers::corpus::CORPUS, seed..=seed, 300, &mut b);
    assert_eq!(b.played, 1);
    let found: Vec<_> = b.found.iter().filter(|(_, f)| f.kind != "ONEOPT").collect();
    assert!(found.is_empty(), "replay: offers --boards --first {seed} --seeds 1 --min: {found:?}");
    check_limits("corpus-unlisted", &[seed], &b);
}

#[test]
fn the_board_that_listed_too_little_lists_what_it_can_pay_6559() {
    lists_what_it_can_pay(6559);
}

#[test]
fn the_board_that_listed_too_little_lists_what_it_can_pay_6996() {
    lists_what_it_can_pay(6996);
}

#[test]
fn the_board_that_listed_too_little_lists_what_it_can_pay_8909() {
    lists_what_it_can_pay(8909);
}

/// Boards of the tap-cost card set (`offers --boards --taps`, #6735): seeds whose activation or cast
/// automatic payment undid by spending what a tap cost still needed, or by giving up what another
/// source had to tap (CR 601.2g, 601.2h, 602.2b).
const TAP_SEEDS: &[u64] = &[19, 31, 85, 107, 366, 618, 1169];

/// On each of them every listed play some answers complete is completed under automatic payment.
#[test]
fn automatic_payment_leaves_what_a_tap_cost_needs() {
    let pool = match gx_bench::real_cmdr::link::Pool::load() {
        Ok(p) => p,
        Err(gx_bench::real::Missing::Absent) => {
            return eprintln!("offers_complete: SKIP: {}", gx_front::ogram::ABSENT);
        }
        Err(e) => panic!("{e:?}"),
    };
    let mut b = Boards::default();
    boards::run(&pool, &offers::taps::TAPS, TAP_SEEDS.iter().copied(), 300, &mut b);
    assert!(b.played >= TAP_SEEDS.len() as u64 * 3 / 4, "{} boards played", b.played);
    let found: Vec<_> = b.found.iter().filter(|(_, f)| f.kind != "ONEOPT").collect();
    assert!(found.is_empty(), "replay: offers --boards --taps --first SEED --seeds 1 --trace: {found:?}");
    check_limits("taps", TAP_SEEDS, &b);
}

/// Boards of many creatures whose costs tap each other (`offers --boards --herd`): the first eight,
/// and 57, the first that keeps more tap costs for a second look than there is room for.
const HERD_SEEDS: &[u64] = &[1, 2, 3, 4, 5, 6, 7, 8, 57];

/// On each of them the engine reaches the limits of [`LIMITS`] and no other.
#[test]
fn a_herd_reaches_only_the_known_limits() {
    let pool = match gx_bench::real_cmdr::link::Pool::load() {
        Ok(p) => p,
        Err(gx_bench::real::Missing::Absent) => {
            return eprintln!("offers_complete: SKIP: {}", gx_front::ogram::ABSENT);
        }
        Err(e) => panic!("{e:?}"),
    };
    let mut b = Boards::default();
    boards::run(&pool, &offers::herd::HERD, HERD_SEEDS.iter().copied(), 300, &mut b);
    assert!(b.played >= HERD_SEEDS.len() as u64 * 3 / 4, "{} boards played", b.played);
    check_limits("herd", HERD_SEEDS, &b);
}

/// Boards of the hand-cost card set (`offers --boards --hands`, #6751, #6755): on the first three
/// seeds a listed cast could not be completed, its only way out the abandon (a mana window one hand
/// card short, or one card counted for the mana and the cost); on the rest a payable cast or
/// activation was not listed (CR 601.2a, 601.2g, 601.2h, 602.2b, 118.3).
const HAND_SEEDS: &[u64] = &[341, 635, 916, 102, 112, 145, 149];

/// On each of them every listed play completes and every payable one is listed.
#[test]
fn a_source_paid_with_a_hand_card_leaves_no_dead_end() {
    let pool = match gx_bench::real_cmdr::link::Pool::load() {
        Ok(p) => p,
        Err(gx_bench::real::Missing::Absent) => {
            return eprintln!("offers_complete: SKIP: {}", gx_front::ogram::ABSENT);
        }
        Err(e) => panic!("{e:?}"),
    };
    let mut b = Boards::default();
    boards::run(&pool, &offers::hands::HANDS, HAND_SEEDS.iter().copied(), 300, &mut b);
    assert!(b.played >= HAND_SEEDS.len() as u64 * 3 / 4, "{} boards played", b.played);
    let found: Vec<_> = b.found.iter().filter(|(_, f)| f.kind != "ONEOPT").collect();
    assert!(found.is_empty(), "replay: offers --boards --hands --first SEED --seeds 1 --trace: {found:?}");
    check_limits("hands", HAND_SEEDS, &b);
}

/// Boards of the tap-cost card set whose cast windows listed colours no continuation pays with, for
/// sources that tap another permanent as a cost (CR 601.2g, 605.3a, 118.3; #6734).
const TAP_WINDOWS: &[u64] = &[462, 877, 1091, 1529, 1568, 1876, 1920];

/// On each of them every answer a cast's mana window lists for such a source is one the cast can be
/// finished with, and some window lists one.
#[test]
fn a_cast_window_lists_a_tap_of_another_only_where_the_cast_can_be_finished() {
    let pool = match gx_bench::real_cmdr::link::Pool::load() {
        Ok(p) => p,
        Err(gx_bench::real::Missing::Absent) => {
            return eprintln!("offers_complete: SKIP: {}", gx_front::ogram::ABSENT);
        }
        Err(e) => panic!("{e:?}"),
    };
    let taps = format!("t/{}", gx_prog::spell::leg::TAP_UNTAPPED);
    let (mut boards, mut kept) = (0, 0);
    for &seed in TAP_WINDOWS {
        let Some((shapes, windows)) =
            offers::windows::of_board(&pool, &offers::taps::TAPS, seed, (300, false))
        else {
            continue;
        };
        boards += 1;
        let another = |c: &u32| shapes.contains(&format!("{c:x}:{taps}"));
        for (play, w) in windows.iter().filter(|(p, _)| class_of(*p) == class::CAST) {
            let dead: Vec<_> = w.dead.iter().filter(|c| another(c)).collect();
            assert!(
                dead.is_empty(),
                "replay: offers --boards --taps --windows --first {seed} --seeds 1: play {play:x} after {:x?} lists {dead:x?}",
                w.path
            );
            kept += w.done.iter().filter(|c| another(c)).count();
        }
    }
    assert!(boards >= TAP_WINDOWS.len() * 3 / 4, "{boards} boards played");
    assert!(kept > 0, "no window lists such a source");
}

/// A cast that is undone completes nothing, though it resets the loop detection's counters
/// (CR 733.4): seed 416's `{G}{U}` spell beside a `{G}`/`{U}` land and one source that taps two
/// creatures for a colour, whose white cannot pay for it (CR 601.2g, 601.2h).
#[test]
fn an_undone_cast_is_no_completion() {
    let Ok(pool) = gx_bench::real_cmdr::link::Pool::load() else {
        return eprintln!("offers_complete: SKIP: {}", gx_front::ogram::ABSENT);
    };
    let (_, windows) =
        offers::windows::of_board(&pool, &offers::corpus::CORPUS, 416, (300, false)).expect("a board");
    let (white, green) = (0x2000_2800, 0x2000_2804);
    let first = |(p, w): &&(u32, offers::windows::Window)| *p == 0x3000_2e00 && w.path.is_empty();
    let (_, w) = windows.iter().find(first).expect("the cast's first window");
    assert!(w.done.contains(&green), "{:x?}", w.done);
    assert!(!w.done.contains(&white), "{:x?}", w.done);
}

/// Boards no seed draws, each holding a shape an issue named, checked like the seeded ones: a
/// finding on any fails (#6473; Oracle ids). No seed can draw them: the corpus's cost changers are
/// cards in hand, and a seeded board holds one permanent at most beside its mana sources.
/// - Two artifacts that make spells cost `{1}` less, an artifact that sacrifices a creature for
///   `{C}{C}`, a green and a white creature and a land for `{C}`, beside a `{3}{G}{W}` convoke
///   creature: only the land and both creatures' taps pay its reduced total (CR 601.2f).
/// - That artifact, four colourless artifact creatures and then a green creature, beside an
///   `{8}{G}` convoke sorcery: four sacrifices and the fifth candidate's green tap pay it.
const HAND_MADE: &[(&[&str], &[&str])] = &[
    (
        &[
            "301a59c1-e372-4c31-a2a8-88c5ba7d822a",
            "301a59c1-e372-4c31-a2a8-88c5ba7d822a",
            "4d18bcba-a346-445e-a182-6cc30b7e066d",
            "14c8f55d-d177-4c25-a931-ebeb9e6062a0",
            "60ba93eb-39e6-4af2-9c66-cd38f72daff2",
            "05d24b0c-904a-46b6-b42a-96a4d91a0dd4",
        ],
        &["54b3ccdc-e5b0-44d9-bc81-a296fc5dc005"],
    ),
    (
        &[
            "4d18bcba-a346-445e-a182-6cc30b7e066d",
            "4caa8e68-e599-416f-b839-3d009569ff29",
            "4caa8e68-e599-416f-b839-3d009569ff29",
            "4caa8e68-e599-416f-b839-3d009569ff29",
            "4caa8e68-e599-416f-b839-3d009569ff29",
            "14c8f55d-d177-4c25-a931-ebeb9e6062a0",
        ],
        &["31fefd48-6fff-41bf-a559-35a1699357ca"],
    ),
];

/// [`HAND_MADE`]'s boards list what they can pay and complete what they list. A board whose cards
/// no longer link (a repin) is skipped, saying so, as a seeded one is. Skips without the release.
#[test]
fn the_hand_made_boards_list_what_they_can_pay() {
    let pool = match gx_bench::real_cmdr::link::Pool::load() {
        Ok(p) => p,
        Err(gx_bench::real::Missing::Absent) => {
            return eprintln!("offers_complete: SKIP: {}", gx_front::ogram::ABSENT);
        }
        Err(e) => panic!("{e:?}"),
    };
    let mut b = Boards::default();
    for (i, (bf, hand)) in HAND_MADE.iter().enumerate() {
        let zones = [bf.to_vec(), hand.to_vec(), vec![]];
        let Some(found) = boards::check(&pool, &zones, 20, 300, &mut b) else {
            eprintln!("offers_complete: hand-made board {i} does not link: skipped");
            continue;
        };
        let found: Vec<_> = found.iter().filter(|f| f.kind != "ONEOPT").collect();
        assert!(found.is_empty(), "hand-made board {i}: {found:?}");
    }
}

use offers::order::{self, Obj, Step};

/// A toy payment window (CR 601.2g, 601.2h, 702.51a): a cast of two mana, a creature in slot 5
/// that can be tapped for convoke (one) or sacrificed by its own mana ability (one), and with
/// `land` a land in slot 6 that taps for one. A position is the codes answered so far.
struct Window {
    trail: Vec<u32>,
    land: bool,
}

const CAST: u32 = code(class::CAST, 0x0700);
const OPEN: u32 = code(class::CHOOSE, gx_core::control::cast::convoke::OPEN);
const SAC: u32 = code(class::MANA, 0x0500);
const TAP: u32 = code(class::MANA, 0x0600);
const DONE: u32 = code(class::DONE, 0);

fn at(kind: DecisionKind, topic: Topic, frame: u16) -> Decision {
    Decision { seat: 0, answerer: 0, kind, topic, frame, count: 0, tag: 0 }
}

impl Arena for Window {
    fn restore(&mut self, from: &Self) {
        self.trail.clone_from(&from.trail);
    }
    fn list(&mut self, d: &Decision) -> Vec<u32> {
        let has = |c| self.trail.contains(&c);
        if d.kind == DecisionKind::Priority {
            return vec![CAST];
        }
        let mut v = vec![];
        // The faulty window: it offers the sacrifice after the convoke tap.
        if !has(OPEN) && !has(SAC) {
            v.push(OPEN);
        }
        if !has(SAC) {
            v.push(SAC);
        }
        if self.land && !has(TAP) {
            v.push(TAP);
        }
        if self.trail.iter().filter(|&&c| c != CAST).count() >= 2 {
            v.push(DONE);
        }
        v
    }
    fn answer(&mut self, d: &Decision, i: u16) -> Result<Outcome, String> {
        let c = self.list(d)[usize::from(i)];
        self.trail.push(c);
        let next = if c == DONE {
            at(DecisionKind::Priority, Topic::Plain, 0)
        } else {
            at(DecisionKind::Choose, Topic::Mana, 8)
        };
        Ok(Outcome::Decision(next))
    }
    fn same(&self, other: &Self) -> bool {
        self.trail == other.trail
    }
    fn card(&self, _: u16) -> u16 {
        0
    }
    fn board(&self) -> String {
        format!("{:x?}", self.trail)
    }
    fn field(&self) -> Vec<Obj> {
        let has = |c| self.trail.contains(&c);
        let mut v = vec![];
        if !has(SAC) {
            v.push(Obj { slot: 5, incarnation: 1, tapped: has(OPEN) });
        }
        if self.land {
            v.push(Obj { slot: 6, incarnation: 1, tapped: has(TAP) });
        }
        v
    }
}

/// A payment the window accepts only in a forbidden order is `ILLEGAL`, never a pass (#6397): on
/// the toy window without the land, the one way to two mana taps the creature for convoke and
/// then sacrifices it for mana. With the land, the search goes on past that path to a legal one
/// (convoke, then the land) and completes.
#[test]
fn a_payment_only_a_forbidden_order_completes_is_illegal() {
    for (land, want) in [(false, false), (true, true)] {
        let mk = || Window { trail: vec![], land };
        let (live, mut work) = (mk(), mk());
        let mut left = 100;
        let v = offers::search(&live, &mut work, &at(DecisionKind::Priority, Topic::Plain, 0), &mut vec![0], &mut left);
        if want {
            assert_eq!(v, Verdict::Completed);
        } else {
            let Verdict::Illegal(why) = v else { panic!("{v:?}") };
            assert!(why.contains("gives up slot 0x5, tapped to pay"), "{why}");
        }
    }
}

/// The order check on hand-made paths: a mana ability that gives up a permanent an earlier step
/// of the window tapped for convoke, or whose source an earlier step gave up, is forbidden; a
/// mana ability on a permanent tapped for convoke that leaves it on the battlefield is not (its
/// mana could have been made first), nor is a sacrifice before the tap.
#[test]
fn the_order_check_flags_a_permanent_given_up_after_it_paid() {
    let w = |frame| at(DecisionKind::Choose, Topic::Mana, frame);
    let creature = |tapped| Obj { slot: 5, incarnation: 1, tapped };
    let land = |tapped| Obj { slot: 6, incarnation: 1, tapped };
    let step = |d, code, after: &[Obj]| Step { d, code, after: after.to_vec() };
    let prio = at(DecisionKind::Priority, Topic::Plain, 0);
    let before = [creature(false), land(false)];
    // Cast, convoke tap, sacrifice the creature for mana, pay.
    let bad = [
        step(prio, u32::MAX, &before),
        step(w(8), OPEN, &[creature(true), land(false)]),
        step(w(8), SAC, &[land(false)]),
        step(w(8), DONE, &[land(false)]),
    ];
    let why = order::illegal(&before, &bad).expect("a convoked creature sacrificed for mana");
    assert!(why.starts_with("answer 2:"), "{why}");
    // The sacrifice first, then the convoke tap of something else: legal.
    let good = [
        step(prio, u32::MAX, &before),
        step(w(8), SAC, &[land(false)]),
        step(w(8), OPEN, &[land(true)]),
        step(w(8), DONE, &[land(true)]),
    ];
    assert_eq!(order::illegal(&before, &good), None);
    // A mana ability of the convoked creature that keeps it: legal by making its mana first.
    let keeps = [
        step(prio, u32::MAX, &before),
        step(w(8), OPEN, &[creature(true), land(false)]),
        step(w(8), SAC, &[creature(true), land(false)]),
        step(w(8), DONE, &[creature(true), land(false)]),
    ];
    assert_eq!(order::illegal(&before, &keeps), None);
    // Given up by another source's chosen cost inside the mana ability's own part (a question of
    // another frame): still the mana ability's.
    let outlet = [
        step(prio, u32::MAX, &before),
        step(w(8), OPEN, &[creature(true), land(false)]),
        step(w(8), TAP, &[creature(true), land(false)]),
        step(at(DecisionKind::Choose, Topic::Permanent, 12), code(class::CHOOSE, 21), &[land(true)]),
        step(w(8), DONE, &[land(true)]),
    ];
    assert!(order::illegal(&before, &outlet).is_some_and(|w| w.contains("gives up slot 0x5")));
    // A mana ability of a source already given up.
    let twice = [
        step(prio, u32::MAX, &before),
        step(w(8), SAC, &[land(false)]),
        step(w(8), SAC, &[land(false)]),
    ];
    assert!(order::illegal(&before, &twice).is_some_and(|w| w.contains("already given up")));
    // The prefilter: a convoke tap and one mana ability, or two mana abilities, may be illegal.
    assert!(order::may_be_illegal(&[u32::MAX, OPEN, SAC, DONE]));
    assert!(order::may_be_illegal(&[u32::MAX, SAC, TAP, DONE]));
    assert!(!order::may_be_illegal(&[u32::MAX, OPEN, DONE]));
    assert!(!order::may_be_illegal(&[u32::MAX, TAP, DONE]));
}

/// A toy cast (invented, no card): the first question has two options, the second exactly one
/// (`DONE`), of topic `then`. A position is the codes answered so far.
struct Ask {
    trail: Vec<u32>,
    then: Topic,
}

impl Arena for Ask {
    fn restore(&mut self, from: &Self) {
        self.trail.clone_from(&from.trail);
    }
    fn list(&mut self, d: &Decision) -> Vec<u32> {
        match (d.kind, self.trail.len()) {
            (DecisionKind::Priority, _) => vec![CAST],
            (_, 1) => vec![TAP, SAC],
            _ => vec![DONE],
        }
    }
    fn answer(&mut self, d: &Decision, i: u16) -> Result<Outcome, String> {
        let c = self.list(d)[usize::from(i)];
        self.trail.push(c);
        Ok(Outcome::Decision(match self.trail.len() {
            1 => at(DecisionKind::Choose, Topic::Mana, 8),
            2 => at(DecisionKind::Choose, self.then, 8),
            _ => at(DecisionKind::Priority, Topic::Plain, 0),
        }))
    }
    fn same(&self, other: &Self) -> bool {
        self.trail == other.trail
    }
    fn card(&self, _: u16) -> u16 {
        0
    }
    fn board(&self) -> String {
        format!("{:x?}", self.trail)
    }
}

/// A completed action that posed a question with exactly one legal option reports its decision
/// kind and topic (#6499), the optional "may" among them (topic `YesNo`, told apart by the
/// topic); a two-option question is never reported.
#[test]
fn a_question_posed_with_one_option_is_reported_with_its_kind() {
    for then in [Topic::Mana, Topic::YesNo] {
        let mk = || Ask { trail: vec![], then };
        let (live, mut work) = (mk(), mk());
        let mut left = 100;
        let prio = at(DecisionKind::Priority, Topic::Plain, 0);
        let (v, ones, _) = offers::search_ones(&live, &mut work, &prio, &mut vec![0], &mut left);
        assert_eq!(v, Verdict::Completed);
        assert_eq!(ones, vec![(DecisionKind::Choose, then, false, false)], "the first question has two options, so it is no first window");
    }
}

/// Board D of `restricted_pays_filter.rs` (an invented board, no card): a restricted pair of
/// `{C}{C}` pays an artifact's `{2}`, and the artifact's `{U}{R}` pay the cast. Under automatic
/// payment the cast poses no mana question with one option (#6454, fixed by #6498, #6499). On main
/// before #6498 it posed one `Choose`/`Mana` that was the first mana window of the cast
/// (`ones` was `[(Choose, Mana, true, true)]`).
#[test]
fn board_d_under_automatic_payment_poses_no_one_option_mana_question() {
    let (mut live, d) = Hand::wright(true);
    let (mut work, _) = Hand::wright(true);
    let cast = live.list(&d).iter().position(|&c| class_of(c) == class::CAST).expect("listed");
    let mut left = 300;
    let (v, ones, _) = offers::search_ones(&live, &mut work, &d, &mut vec![cast as u16], &mut left);
    assert_eq!(v, Verdict::Completed);
    assert_eq!(ones, vec![]);
}

/// A toy cast whose first mana window lists the one entry `lone` (board D before #6498, #6454):
/// `TAP` is a free mana ability, `SAC` a costly one (`free_mana`).
struct Lone {
    trail: Vec<u32>,
    lone: u32,
}

impl Arena for Lone {
    fn restore(&mut self, from: &Self) {
        self.trail.clone_from(&from.trail);
    }
    fn list(&mut self, d: &Decision) -> Vec<u32> {
        if d.kind == DecisionKind::Priority { vec![CAST] } else { vec![self.lone] }
    }
    fn answer(&mut self, d: &Decision, i: u16) -> Result<Outcome, String> {
        let c = self.list(d)[usize::from(i)];
        self.trail.push(c);
        Ok(Outcome::Decision(if c == CAST {
            at(DecisionKind::Choose, Topic::Mana, 8)
        } else {
            at(DecisionKind::Priority, Topic::Plain, 0)
        }))
    }
    fn free_mana(&self, code: u32) -> bool {
        code == TAP
    }
    fn same(&self, other: &Self) -> bool {
        self.trail == other.trail
    }
    fn card(&self, _: u16) -> u16 {
        0
    }
    fn board(&self) -> String {
        format!("{:x?}", self.trail)
    }
}

/// The verdict on a toy of the old board D (#6454): a first mana window whose only entry is a
/// free mana ability is `ONEOPT`; a lone costly one is not (the payer hands those to the player,
/// `autopay` rules 1, 3 and 5) and is counted as context.
#[test]
fn a_lone_free_mana_ability_is_a_finding_a_costly_one_is_context() {
    for (lone, findings, costly) in [(TAP, 1, 0), (SAC, 0, 1)] {
        let mk = || Lone { trail: vec![], lone };
        let (mut auto, mut work) = (mk(), mk());
        let d = at(DecisionKind::Priority, Topic::Plain, 0);
        let (mut b, mut out) = (Boards::default(), vec![]);
        let acts = [(0usize, ("card", (48u8, 0u8, 0u8)))].into_iter();
        boards::auto_ones((&mut auto, &mut work, &d), acts, 100, (&mut b, &mut out));
        assert_eq!(out.len(), findings, "{lone:#x}");
        assert!(out.iter().all(|f| f.kind == "ONEOPT" && f.error == "Choose/Mana first"));
        assert_eq!(b.context.get("Choose/Mana costly").copied().unwrap_or(0), costly, "{lone:#x}");
    }
}

/// A toy cast whose first answer of two fills a capacity and whose second completes; with
/// `finishes` false the second is another engine error.
struct Stalls {
    trail: Vec<u32>,
    finishes: bool,
}

impl Arena for Stalls {
    fn restore(&mut self, from: &Self) {
        self.trail.clone_from(&from.trail);
    }
    fn list(&mut self, d: &Decision) -> Vec<u32> {
        if d.kind == DecisionKind::Priority { vec![CAST] } else { vec![TAP, SAC] }
    }
    fn answer(&mut self, d: &Decision, i: u16) -> Result<Outcome, String> {
        let c = self.list(d)[usize::from(i)];
        self.trail.push(c);
        match c {
            TAP => Err("Stall(toy)".into()),
            SAC if !self.finishes => Err("Invalid".into()),
            CAST => Ok(Outcome::Decision(at(DecisionKind::Choose, Topic::Mana, 8))),
            _ => Ok(Outcome::Decision(at(DecisionKind::Priority, Topic::Plain, 0))),
        }
    }
    fn free_mana(&self, _: u32) -> bool {
        false
    }
    fn same(&self, other: &Self) -> bool {
        self.trail == other.trail
    }
    fn card(&self, _: u16) -> u16 {
        0
    }
    fn board(&self) -> String {
        format!("{:x?}", self.trail)
    }
}

/// #6666: under automatic payment a capacity stall on a path walked is a `STALL` finding, when
/// another path completes the play and when none does.
#[test]
fn a_capacity_stall_under_automatic_payment_is_a_finding() {
    for (finishes, want) in [(true, vec!["STALL"]), (false, vec!["STALL"])] {
        let mk = || Stalls { trail: vec![], finishes };
        let (mut auto, mut work) = (mk(), mk());
        let d = at(DecisionKind::Priority, Topic::Plain, 0);
        let (mut b, mut out) = (Boards::default(), vec![]);
        let acts = [(0usize, ("card", (48u8, 0u8, 0u8)))].into_iter();
        boards::auto_ones((&mut auto, &mut work, &d), acts, 100, (&mut b, &mut out));
        let kinds: Vec<_> = out.iter().map(|f| f.kind).collect();
        assert_eq!(kinds, want, "finishes {finishes}");
    }
}

/// A play one head lists and another does not is named, though no finding changes (#6350): the
/// loss that reaches no `UNDER` (a play the check cannot begin, or one over its budget) is seen.
#[test]
fn a_play_that_stops_being_listed_is_named() {
    use offers::boards::listed::{diff, lines, parse};
    let base = parse("noise\nLISTED seed=1 a:1.0.0 b:2.0.0 b:2.0.0\nLISTED seed=2 a:1.0.0\n");
    assert_eq!(parse(&lines(&base)), base);
    let same = diff(&base, &base);
    assert_eq!(same, (vec!["offers --listed-diff: 0 of 2 boards differ".to_owned()], false));
    let (out, lost) = diff(&base, &parse("LISTED seed=1 a:1.0.0 b:2.0.0 c:1.0.0\n"));
    assert!(lost);
    assert_eq!(
        out,
        [
            "LOST seed=1 b:2.0.0",
            "GAINED seed=1 c:1.0.0",
            "SKIPPED seed=2 played only by base",
            "offers --listed-diff: 2 of 2 boards differ",
        ]
    );
    assert!(!diff(&parse("LISTED seed=1\n"), &parse("LISTED seed=1 a:1.0.0\n")).1);
    assert!(diff(&parse(""), &parse("")).1, "two empty outputs compare nothing");
}

/// The boards record what they list, one line for each board played.
#[test]
fn the_seeded_boards_record_what_they_list() {
    let pool = match gx_bench::real_cmdr::link::Pool::load() {
        Ok(p) => p,
        Err(gx_bench::real::Missing::Absent) => {
            return eprintln!("offers_complete: SKIP: {}", gx_front::ogram::ABSENT);
        }
        Err(e) => panic!("{e:?}"),
    };
    let mut b = Boards::default();
    boards::run(&pool, &offers::corpus::CORPUS, 1..=4, 300, &mut b);
    assert_eq!(b.plays.len() as u64, b.played);
    assert_eq!(b.plays.values().map(|p| p.len() as u64).sum::<u64>(), b.listed);
    assert!(b.listed > 0);
}

/// A game that counts: answer 0 adds one, answer 1 changes nothing, answer 2 is refused.
struct Count(u32);

impl Arena for Count {
    fn restore(&mut self, from: &Self) {
        self.0 = from.0;
    }
    fn list(&mut self, _: &Decision) -> Vec<u32> {
        [0, 1, 2].map(|n| code(class::CHOOSE, n)).to_vec()
    }
    fn answer(&mut self, d: &Decision, i: u16) -> Result<Outcome, String> {
        self.0 += u32::from(i == 0);
        if i == 2 {
            return Err("toy fault".into());
        }
        Ok(Outcome::Decision(Decision { tag: d.tag + 1, ..*d }))
    }
    fn same(&self, other: &Self) -> bool {
        self.0 == other.0
    }
    fn card(&self, _: u16) -> u16 {
        0
    }
    fn board(&self) -> String {
        self.0.to_string()
    }
}

/// The walk of `offers --boards --answers` names each answer that changes nothing and each that is
/// refused, by the way to it, and goes on from the others only.
#[test]
fn the_walk_names_an_answer_that_changes_nothing() {
    let mut w = offers::answers::Walk::default();
    w.visit(&mut [0, 0, 0].map(Count), &dec(1));
    let c = |n| code(class::CHOOSE, n);
    assert_eq!((w.asked, w.answers), (2, 6));
    assert_eq!(w.still, [vec![c(0), c(1)], vec![c(1)]]);
    let refused: Vec<_> = w.refused.iter().map(|r| r.0.clone()).collect();
    assert_eq!(refused, [vec![c(0), c(2)], vec![c(2)]]);
}

/// Boards whose mana windows listed a mana ability with no object left for its cost (#6705): of the
/// seeds of `offers --boards --answers` up to 10,000, the one with the fewest answers for each of the
/// twelve cards that did.
const STILL_SEEDS: &[u64] = &[37, 528, 1921, 4036, 4095, 4610, 6016, 6346, 8481, 8538, 8924, 8939];

/// Every answer listed there, three deep, is taken by the engine and changes something (CR 118.3,
/// 601.2g, 605.3a): one that does not is picked again for ever by who sees only the position.
#[test]
fn no_listed_answer_leaves_everything_as_it_was_shard_b() {
    let pool = match gx_bench::real_cmdr::link::Pool::load() {
        Ok(p) => p,
        Err(gx_bench::real::Missing::Absent) => {
            return eprintln!("offers_complete: SKIP: {}", gx_front::ogram::ABSENT);
        }
        Err(e) => panic!("{e:?}"),
    };
    let mut boards = 0;
    for &seed in STILL_SEEDS {
        let board = boards::board(seed, &offers::corpus::CORPUS);
        let Some((w, names)) = offers::answers::of(&pool, &board, false) else {
            continue;
        };
        boards += 1;
        assert!(w.answers > 100, "seed {seed}: {} answers", w.answers);
        assert!(
            names.is_empty() && w.refused.is_empty(),
            "replay: offers --boards --answers --first {seed} --seeds 1: {names:?} {:?}",
            w.refused
        );
    }
    assert!(boards >= STILL_SEEDS.len() * 3 / 4, "{boards} boards played");
}

/// A graveyard cast short of the cards it exiles (CR 601.2g, 601.2h, 702.138a): `{1}{U}` in all and
/// three other cards, two of them there. One is exiled for the first mana, and two sources that give
/// themselves up are the others. No list shows such a cast when it is hidden, one over a full pool
/// neither: the check begins it all the same. The engine lists this one, so nothing is found.
#[test]
fn a_graveyard_cast_short_of_cards_is_listed() {
    const EXILES: &str = "9a39ca64-e1a9-42ef-8efd-6aa3edde3d93";
    const LAND: &str = "29c7f059-2eeb-40f9-8f50-03eba2d0d5e0";
    const SPELL: &str = "5e1b400f-ec5c-4703-bf30-65bb16bd3ca6";
    let pool = match gx_bench::real_cmdr::link::Pool::load() {
        Ok(p) => p,
        Err(gx_bench::real::Missing::Absent) => {
            return eprintln!("offers_complete: SKIP: {}", gx_front::ogram::ABSENT);
        }
        Err(e) => panic!("{e:?}"),
    };
    let check = |zones: [Vec<_>; 3]| {
        let mut b = Boards::default();
        let found = boards::check(&pool, &zones, 20, 3000, &mut b).expect("a board");
        let hidden: Vec<_> = found.iter().filter(|f| f.kind == "UNDER").map(|f| f.card).collect();
        (hidden, b.plays.into_values().flatten().any(|play| play.starts_with(SPELL)))
    };
    let field = vec![
        "a3acc388-4015-42e4-88ff-b35a91134d12",
        "74558981-4226-4961-be33-0af867d0bdf2",
        EXILES,
        "f2fcef65-4873-4b1f-a257-b8648097c990",
    ];
    assert_eq!(check([field, vec![], vec![LAND, SPELL, LAND]]), (vec![], true));
    // The second creature's trigger waits at the first main phase: no Aura is cast before it has
    // resolved, whatever pays for it (CR 303.1).
    let waits = vec![EXILES, "36af3c2c-49d7-46ea-ab02-c254b332448e"];
    let aura = "0a7d6489-b239-4ce8-aea3-7b5d0e436f70";
    assert_eq!(check([waits, vec![], vec![aura, LAND, LAND, LAND]]).0, Vec::<&str>::new());
}
