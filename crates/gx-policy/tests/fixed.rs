//! The `fixed` and `fixed-commander` baselines over real four-seat Commander
//! games: each rule is checked on real decisions found by scanning games
//! (the expectation is read from the seat view and the legal list, apart
//! from the policy), whole games play to the end or the turn cap with no
//! capacity stall and no allocation inside `answer`, with automatic payment
//! off and on, and one seed gives one answer list. The real decks must be
//! present: a missing release fails the test.

gx_alloc::install!();

#[path = "fixed/harness.rs"]
mod harness;

use gx_core::control::step::id as stepid;
use gx_core::control::{DecisionKind, Topic};
use gx_core::legal::operand::{Action, OBJECT_BASE, decode};
use gx_core::legal::{class, class_of};
use gx_encode::view::{Named, Place};
use gx_encode::{Pending, SeatView};
use gx_policy::{Baseline, Fixed, Policy, baseline, info, names};
use harness::{N, load, play};

/// Activations per turn at most (the bench's `ACTIVATIONS`).
const CAP: u32 = 4;

/// How many times each rule was seen applied to a real decision.
#[derive(Debug, Default)]
struct Seen {
    keep: u32,
    pass: u32,
    land: u32,
    no_land: u32,
    commander: u32,
    post_cast: u32,
    activation: u32,
    cap_pass: u32,
    attack: u32,
    no_block: u32,
    done: u32,
    abandon: u32,
    mana: u32,
    skipped_taken: u32,
    target_seat: u32,
    target_object: u32,
    target_first: u32,
    other_first: u32,
}

/// The scan's own record of each seat's turn: what the rules say next.
struct Scan {
    commander: bool,
    seen: Seen,
    land: [u32; N],
    no_cast: [u32; N],
    acts: [(u32, u32); N],
    taken: [Vec<u32>; N],
}

impl Scan {
    fn new(commander: bool) -> Self {
        Scan {
            commander,
            seen: Seen::default(),
            land: [u32::MAX; N],
            no_cast: [u32::MAX; N],
            acts: [(u32::MAX, 0); N],
            taken: Default::default(),
        }
    }

    fn at(codes: &[u32], f: impl Fn(u32) -> bool) -> Option<usize> {
        codes.iter().position(|&c| f(c))
    }

    fn first(codes: &[u32], k: u8) -> Option<usize> {
        Self::at(codes, |c| class_of(c) == k)
    }

    /// The first cast of a card in the command zone.
    fn commander_cast(v: &SeatView<'_>, p: &Pending<'_>) -> Option<usize> {
        let o = v.options(p).ok()?;
        (0..p.codes.len()).find(|&i| {
            class_of(p.codes[i]) == class::CAST
                && matches!(o.get(i).map(|a| a.subject), Some(Named::Object(at))
                    if v.objects().nth(usize::from(at)).is_some_and(|x| x.place == Place::Command))
        })
    }

    fn observe(&mut self, v: &SeatView<'_>, p: &Pending<'_>, i: u16) {
        let s = usize::from(v.seat());
        let t = v.turn();
        let codes = p.codes;
        let i = usize::from(i);
        let chosen = codes.get(i).copied().unwrap_or(0);
        let k = class_of(chosen);
        if p.kind != DecisionKind::Choose {
            self.taken[s].clear();
        }
        match p.kind {
            DecisionKind::Mulligan => {
                assert_eq!(k, class::KEEP, "mulligan: keep");
                self.seen.keep += 1;
            }
            DecisionKind::Priority => self.priority(v, p, s, t, i),
            DecisionKind::DeclareAttackers => {
                let want = Self::first(codes, class::ATTACK).or(Self::first(codes, class::DONE));
                assert_eq!(Some(i), want, "attack with the first listed attacker");
                self.seen.attack += u32::from(k == class::ATTACK);
            }
            DecisionKind::DeclareBlockers => {
                let want = Self::first(codes, class::DONE).unwrap_or(0);
                assert_eq!(i, want, "block nothing when done is legal, else first listed block");
                self.seen.no_block += u32::from(
                    k == class::DONE && Self::first(codes, class::BLOCK).is_some(),
                );
            }
            DecisionKind::Choose => self.choose(v, p, s, t, i),
            DecisionKind::TriggerOrder => {
                assert_eq!(i, 0, "trigger order: first listed");
                self.seen.other_first += 1;
            }
        }
    }

    fn priority(&mut self, v: &SeatView<'_>, p: &Pending<'_>, s: usize, t: u32, i: usize) {
        let codes = p.codes;
        let step = v.step();
        let pass = |this: &mut Self, why: &str| {
            assert_eq!(class_of(codes[i]), class::PASS, "{why}: pass");
            this.seen.pass += 1;
        };
        if v.active() != 0 || v.stack_len() != 0 {
            return pass(self, "not the active seat's, or a stack");
        }
        if step == stepid::MAIN1 && self.land[s] != t {
            self.land[s] = t;
            return match Self::at(codes, |c| matches!(decode(c), Action::PlayLand { .. })) {
                Some(l) => {
                    assert_eq!(i, l, "land at the first main: the first listed land");
                    self.seen.land += 1;
                }
                None => {
                    assert_eq!(class_of(codes[i]), class::PASS, "no land listed: pass");
                    self.seen.no_land += 1;
                }
            };
        }
        let main = step == stepid::MAIN1 || step == stepid::MAIN2;
        let cast_ok = self.no_cast[s] != t;
        if self.commander
            && main
            && cast_ok
            && let Some(c) = Self::commander_cast(v, p)
        {
            assert_eq!(i, c, "the first listed commander cast");
            self.seen.commander += 1;
            return;
        }
        if step != stepid::MAIN2 {
            return pass(self, "outside the postcombat main");
        }
        let cast = if cast_ok {
            Self::first(codes, class::CAST)
        } else {
            None
        };
        if let Some(c) = cast {
            assert_eq!(i, c, "postcombat main: the first listed spell");
            self.seen.post_cast += 1;
            return;
        }
        let act = Self::first(codes, class::ACTIVATE);
        assert!(
            self.commander || act != Some(i),
            "plain never activates (picked {i} of {codes:?})"
        );
        match act {
            Some(a) if self.commander => {
                if self.acts[s].0 != t {
                    self.acts[s] = (t, 0);
                }
                if self.acts[s].1 < CAP {
                    assert_eq!(i, a, "the first listed ability");
                    self.acts[s].1 += 1;
                    self.seen.activation += 1;
                } else {
                    assert_eq!(class_of(codes[i]), class::PASS, "past the cap: pass");
                    self.seen.cap_pass += 1;
                }
            }
            _ => pass(self, "nothing to do"),
        }
    }

    /// Topic-blind `Choose` in the wire bot's order: `done`, `abandon`,
    /// first untaken mana option, then the target rule, else first listed.
    fn choose(&mut self, v: &SeatView<'_>, p: &Pending<'_>, s: usize, t: u32, i: usize) {
        let codes = p.codes;
        if let Some(d) = Self::at(codes, |c| decode(c) == Action::Done) {
            assert_eq!(i, d, "choose: done when listed");
            self.seen.done += 1;
            return;
        }
        if let Some(a) = Self::at(codes, |c| decode(c) == Action::Abandon) {
            assert_eq!(i, a, "choose: abandon when listed");
            self.no_cast[s] = t;
            self.seen.abandon += 1;
            return;
        }
        let taken = &self.taken[s];
        if let Some(w) = Self::at(codes, |c| class_of(c) == class::MANA && !taken.contains(&c)) {
            assert_eq!(i, w, "the first mana option not taken in this payment");
            let first = Self::first(codes, class::MANA);
            self.seen.skipped_taken += u32::from(first != Some(i));
            self.taken[s].push(codes[i]);
            self.seen.mana += 1;
            return;
        }
        self.target(v, p, i);
    }

    fn target(&mut self, v: &SeatView<'_>, p: &Pending<'_>, i: usize) {
        let seat = u32::from(v.seat());
        let by_seat = p.codes.iter().position(
            |&c| matches!(decode(c), Action::Choose { n } if n < OBJECT_BASE && n != seat),
        );
        let o = v.options(p).expect("the answerer's list");
        let own_is_self = |named: Named| {
            matches!(named, Named::Object(at)
                if v.objects().nth(usize::from(at)).is_some_and(|x| x.owner == 0))
        };
        let by_obj = || {
            p.codes.iter().enumerate().position(|(idx, &c)| {
                let Action::Choose { n } = decode(c) else {
                    return false;
                };
                if !(OBJECT_BASE..OBJECT_BASE + 0xffff).contains(&n) {
                    return false;
                }
                match p.topic {
                    Topic::Target => o.get(idx).is_none_or(|a| !own_is_self(a.target)),
                    Topic::Hand | Topic::Permanent | Topic::StateBased => {
                        o.get(idx).is_none_or(|a| !own_is_self(a.subject))
                    }
                    _ => true,
                }
            })
        };
        match by_seat.or_else(by_obj) {
            Some(w) => {
                assert_eq!(i, w, "an opponent seat, then an opponent's object");
                if by_seat.is_some() {
                    self.seen.target_seat += 1;
                } else {
                    self.seen.target_object += 1;
                }
            }
            None => {
                assert_eq!(i, 0, "no opponent target: first listed");
                if p.topic == Topic::Target {
                    self.seen.target_first += 1;
                } else {
                    self.seen.other_first += 1;
                }
            }
        }
    }
}

fn team(commander: bool) -> [Fixed; N] {
    core::array::from_fn(|_| {
        if commander {
            Fixed::commander()
        } else {
            Fixed::plain()
        }
    })
}

/// Scans games of `seeds` under `commander()` or `plain()`, autopay off
/// (so mana windows are posed), and checks every decision.
fn scan(commander: bool, seeds: core::ops::Range<u64>) -> Seen {
    let c = load();
    let mut all = Seen::default();
    for seed in seeds {
        let mut sc = Scan::new(commander);
        let mut pols = team(commander);
        play(&c, seed, false, &mut pols, &mut |v, p, i| {
            sc.observe(v, p, i)
        });
        let s = sc.seen;
        all.keep += s.keep;
        all.pass += s.pass;
        all.land += s.land;
        all.no_land += s.no_land;
        all.commander += s.commander;
        all.post_cast += s.post_cast;
        all.activation += s.activation;
        all.cap_pass += s.cap_pass;
        all.attack += s.attack;
        all.no_block += s.no_block;
        all.done += s.done;
        all.abandon += s.abandon;
        all.mana += s.mana;
        all.skipped_taken += s.skipped_taken;
        all.target_seat += s.target_seat;
        all.target_object += s.target_object;
        all.target_first += s.target_first;
        all.other_first += s.other_first;
    }
    all
}

#[test]
fn the_commander_rules_hold_on_real_decisions() {
    let s = scan(true, 1..7);
    println!("{s:?}");
    assert!(s.keep > 0, "keep");
    assert!(s.pass > 0, "pass");
    assert!(s.land > 0, "a land at the first main");
    assert!(s.commander > 0, "a commander cast");
    assert!(s.post_cast > 0, "a postcombat cast");
    assert!(s.activation > 0, "an activation");
    assert!(s.cap_pass > 0, "the activation cap");
    assert!(s.attack > 0, "an attack");
    assert!(s.no_block > 0, "no block");
    assert!(s.done > 0, "a mana window answered done");
    assert!(s.mana > 0, "a mana option");
    assert!(s.target_seat > 0, "a target: an opponent seat");
    assert!(s.target_object > 0, "a target: an opponent's object");
    assert!(s.other_first > 0, "another choose");
}

#[test]
fn the_plain_rules_hold_on_real_decisions() {
    let s = scan(false, 1..7);
    println!("{s:?}");
    assert!(s.land > 0 && s.post_cast > 0 && s.attack > 0 && s.no_block > 0);
    assert_eq!(s.activation + s.cap_pass, 0, "plain never activates");
}

#[test]
fn the_payment_rule_is_seen() {
    let s = scan(true, 1..50);
    println!("{s:?}");
    assert!(
        s.skipped_taken > 0,
        "a mana option listed again in its own window is skipped"
    );
}

/// CR 605.3a: the question which colour an ability adds does not end the payment, so "{1}: add one
/// mana" is not taken again after it. A game of real decks went on for ever there.
#[test]
fn a_mana_option_is_not_taken_again_after_the_question_it_asks() {
    use gx_core::legal::code;
    let window = [
        code(class::MANA, 2),
        code(class::CHOOSE, 0),
        code(class::CHOOSE, 1),
    ];
    let colour = [code(class::CHOOSE, 0), code(class::CHOOSE, 2)];
    let choose = DecisionKind::Choose;
    for mut f in [Fixed::plain(), Fixed::commander()] {
        assert_eq!(posed(&mut f, 5, choose, &window), decode(window[0]));
        posed(&mut f, 5, choose, &colour);
        assert_ne!(posed(&mut f, 5, choose, &window), decode(window[0]));
        // The next payment may use it.
        posed(&mut f, 5, DecisionKind::Priority, &[code(class::PASS, 0)]);
        assert_eq!(posed(&mut f, 5, choose, &window), decode(window[0]));
    }
}

/// The answer of `f` to a decision of `kind` posed by hand to the active seat, on an otherwise
/// empty table, in turn `turn`'s postcombat main phase.
fn posed(f: &mut Fixed, turn: u32, kind: DecisionKind, codes: &[u32]) -> Action {
    let mut g = Box::new(harness::St::EMPTY);
    g.turn_plan.turn_no = turn;
    g.turn_plan.cursor = stepid::MAIN2;
    let d = gx_core::control::Decision {
        seat: 0,
        answerer: 0,
        kind,
        topic: Topic::Plain,
        frame: 0,
        count: codes.len() as u16,
        tag: 0,
    };
    let cx = gx_policy::Ctx {
        seed: 1,
        seat: 0,
        ordinal: 0,
        turn,
    };
    let v = SeatView::new(gx_encode::Board::new(&mut *g, None), 0);
    decode(codes[usize::from(f.choose(&v, &Pending::of(&d, codes), &cx))])
}

/// CR 601.2g, 601.2h: a payment window that lists `abandon` is one no listed mana can pay, so the
/// policy gives the cast up though a mana option comes first, and casts nothing more that turn.
/// Posed by hand: the engine means to offer no cast that cannot be paid, so no game is sure to
/// hold one.
#[test]
fn an_unpayable_cast_is_abandoned_and_none_follows_that_turn() {
    use gx_core::legal::code;
    let priority = [code(class::PASS, 0), code(class::CAST, 1)];
    let mana = code(class::MANA, 2);
    let window = [mana, code(class::DONE, gx_core::control::cast::ABANDON)];
    let cast = decode(priority[1]);
    for mut f in [Fixed::plain(), Fixed::commander()] {
        let (prio, choose) = (DecisionKind::Priority, DecisionKind::Choose);
        assert_eq!(posed(&mut f, 5, prio, &priority), cast, "a cast begun");
        // The same window without `abandon` is still payable: the mana is taken.
        assert_eq!(posed(&mut f, 5, choose, &[mana]), decode(mana));
        assert_eq!(posed(&mut f, 5, choose, &window), Action::Abandon);
        assert_eq!(posed(&mut f, 5, prio, &priority), Action::Pass);
        assert_eq!(posed(&mut f, 6, prio, &priority), cast, "the next turn");
    }
}

#[test]
fn games_play_to_the_end_with_and_without_autopay() {
    let c = load();
    for autopay in [false, true] {
        for commander in [false, true] {
            for seed in [11u64, 12, 13] {
                let mut pols = team(commander);
                let p = play(&c, seed, autopay, &mut pols, &mut |_, _, _| {});
                let n: usize = p.answers.iter().map(Vec::len).sum();
                println!(
                    "commander={commander} autopay={autopay} seed {seed}: {n} decisions, turn {}{}",
                    p.turn,
                    if p.capped { " (capped)" } else { "" }
                );
                assert!(n > 4, "a real game, not a stub");
            }
        }
    }
}

#[test]
fn one_seed_gives_one_answer_list() {
    let c = load();
    for commander in [false, true] {
        let a = play(&c, 12, false, &mut team(commander), &mut |_, _, _| {});
        let b = play(&c, 12, false, &mut team(commander), &mut |_, _, _| {});
        assert_eq!(a, b, "commander={commander}");
    }
}

#[test]
fn the_registry_names_both() {
    for (name, commander) in [("fixed", false), ("fixed-commander", true)] {
        assert!(names().contains(&name));
        let i = info(name).expect("registered");
        assert_eq!(i.name, name);
        assert!(!i.needs_autopay && !i.needs_chars);
        let b = baseline(name).expect("registered");
        assert_eq!(b.info(), i);
        assert!(matches!(b, Baseline::Fixed(_)));
        assert_eq!(Fixed::plain().info() == i, !commander);
    }
}
