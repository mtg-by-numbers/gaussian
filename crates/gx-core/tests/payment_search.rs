//! `payment::search` against a slow search that tries everything, on dealt tables (CR 601.2g, 601.2h,
//! 605.3a, 118.3).
//!
//! The slow search ([`slow`]) knows neither kinds of mana, nor objects that are alike, nor bounds: it
//! taps plain sources one by one, uses every row with every pick, pays every fee with every unit and
//! chooses every type, and keeps each position it meets. The two must say the same. Every plan is
//! played step by step on the working state ([`replay`]) and has to end paid.
//!
//! `GX_PAY_TABLES=N` deals N tables, `GX_PAY_SEED=S` begins at table S.

gx_alloc::install!();

use gx_core::payment::search::{Answer, Plan, Why, search};
use gx_core::payment::table::{Feeds, Set};

#[path = "payment_search/deal.rs"]
mod deal;
#[path = "payment_search/divide.rs"]
mod divide;
#[path = "payment_search/hand.rs"]
mod hand;
#[path = "payment_search/next.rs"]
mod next;
#[path = "payment_search/open.rs"]
mod open;
#[path = "payment_search/replay.rs"]
mod replay;
#[path = "payment_search/slow.rs"]
mod slow;

use deal::{Deck, Table};
use slow::Slow;

/// A number from the environment.
fn number(name: &str, or: u64) -> u64 {
    let v = std::env::var(name).ok();
    v.and_then(|v| v.parse().ok()).unwrap_or(or)
}

/// What is wrong with the answer for `t` in the light of `truth`, if anything.
fn wrong(t: &Table, truth: Option<Slow>) -> Option<String> {
    let play = t.play();
    let ask = t.ask(&play);
    let mut plan = Plan::EMPTY;
    let told = search(&ask, Some(&mut plan));
    let bare = search(&ask, None);
    let long = told.answer == Answer::Limit(Why::Uses) && bare.answer == Answer::Yes;
    if bare.answer != told.answer && !long {
        return Some(format!("{told:?} with a plan, {bare:?} without"));
    }
    match (truth, told.answer) {
        // A plan that can be played is a yes, whatever the slow search could settle.
        (Some(Slow::Paid) | None, Answer::Yes) => match replay::replay(&ask, ask.state.field, &plan) {
            Err(e) => Some(format!(
                "the plan fails: {e}\n{:?}\n{:x?}",
                plan.steps(),
                plan.uses()
            )),
            Ok(()) => None,
        },
        (Some(Slow::Not), Answer::No) | (Some(Slow::Open), Answer::Limit(Why::Open)) => None,
        // Mana that an open step costs may have no room in the pool: the search does not say so.
        (_, Answer::Limit(Why::Open)) if t.crowded() || vague(t) => None,
        (_, Answer::Limit(Why::Size | Why::Open)) if more(t) => None,
        // Not known is never wrong; the test counts how often it is said.
        (None, _) | (_, Answer::Limit(Why::Positions | Why::Steps | Why::Uses | Why::Pool)) => None,
        (truth, told) => Some(format!("slow {truth:?}, fast {told:?}")),
    }
}

/// Whether one part of the play's own cost feeds more of the rest than the search holds.
fn more(t: &Table) -> bool {
    t.play().feeds(&t.seat) == Feeds::More
}

/// Whether the records of `t` may leave open if two abilities can be begun before their sources leave,
/// one inside the other; or, for a part that asks for a group, what goes with the rest of it.
fn vague(t: &Table) -> bool {
    let rows = t.seat.rows().iter().filter(|r| slow::alone(&t.seat, r));
    rows.count() > 1 || t.sum.as_ref().is_some_and(|p| !p.spares() && p.with.iter().any(|w| *w != Set::MAX))
}

/// Whether the plan for `t` has a step that it can do without, paid as it is.
fn idle(t: &Table) -> bool {
    let play = t.play();
    let (ask, mut plan) = (t.ask(&play), Plan::EMPTY);
    let paid = search(&ask, Some(&mut plan)).answer == Answer::Yes;
    let less = |k| replay::replay(&ask, ask.state.field, &replay::without(&plan, k)).is_ok();
    paid && (0..plan.n).any(less)
}

/// What trying everything says of `t`.
fn truth(t: &Table) -> Option<Slow> {
    slow::answer(&t.ask(&t.play()), number("GX_PAY_MOST", 10_000) as usize)
}

#[test]
fn it_says_what_trying_everything_says() {
    says(Table::deal);
}

/// The same with what is rare in a game.
#[test]
fn it_says_so_of_rare_tables() {
    says(Table::rare);
}

fn says(deal: impl Fn(u64, u8) -> Table) {
    let (first, n) = (number("GX_PAY_SEED", 0), number("GX_PAY_TABLES", 4_000));
    // Paid, not, open, not settled by the slow search; where the fast one stopped, and those of them
    // that the slow one settles.
    let mut seen = [0u32; 6];
    let (mut searched, mut idles) = (0u32, 0u32);
    // Where it does not know and the slow one does, for an ability that is begun early.
    let mut unsure = 0u32;
    // Where the pool had no room on the way the fast one found: paid, not, open, not settled.
    let mut full = [0u32; 4];
    for seed in first..first + n {
        let t = deal(seed, 6);
        let said = truth(&t);
        if let Some(e) = wrong(&t, said) {
            let bad = |t: &Table| truth(t).is_some_and(|s| wrong(t, Some(s)).is_some());
            let t = if bad(&t) { t.least(bad) } else { t };
            panic!("table {seed}: {e}\nleast: {:?}\n{t}", wrong(&t, truth(&t)));
        }
        let told = search(&t.ask(&t.play()), None);
        seen[said.map_or(3, |s| s as usize)] += 1;
        full[said.map_or(3, |s| s as usize)] += u32::from(told.answer == Answer::Limit(Why::Pool));
        let open = told.answer == Answer::Limit(Why::Open);
        unsure += u32::from(open && matches!(said, Some(Slow::Paid | Slow::Not)));
        let stopped =
            matches!(told.answer, Answer::Limit(w) if !matches!(w, Why::Open | Why::Pool));
        let stopped = stopped && !more(&t);
        seen[4] += u32::from(stopped);
        seen[5] += u32::from(stopped && said.is_some());
        searched += u32::from(told.positions != 0);
        idles += u32::from(idle(&t));
    }
    let [yes, no, open, lost, stopped, settled] = seen;
    println!(
        "{n} tables: {yes} paid, {no} not, {open} with a step out of the records, {lost} not settled \
         by the slow search; {searched} searched, {stopped} stopped at a limit, {settled} of them \
         settled by the slow search; {idles} plans with a step for nothing; no room in the pool {full:?}; \
         {unsure} with an ability begun early that the records don't settle"
    );
    let n = n as u32;
    assert!(full.iter().sum::<u32>() <= n / 50 && unsure <= n / 100);
    assert!(yes > n / 5 && no > n / 5 && searched > n / 5 && lost < n / 10 && settled <= n / 1_000);
    assert!(idles <= n / 1_000);
}

/// The tables have what it takes to find an engine that counts the counters of a cost once, before the mana is made
/// (CR 118.3, 601.2h), or forgets that part of the cost: both say yes where nothing pays.
#[test]
fn counters_that_the_mana_takes_are_not_there_for_the_cost() {
    let (first, n) = (number("GX_PAY_SEED", 0), number("GX_PAY_TABLES", 4_000));
    // Those with such a part, of any kind or from one object too; those each wrong engine is caught on.
    let (mut dealt, mut any, mut one) = (0u32, 0u32, 0u32);
    let (mut once, mut unasked) = (0u32, 0u32);
    for t in (first..first + n).map(|seed| Table::deal(seed, 6)) {
        let Some(read) = t.read_once() else { continue };
        let p = t.sum.expect("the part");
        dealt += 1;
        any += u32::from(p.of.iter().zip(&p.cell).any(|(&n, &c)| n != 0 && c != 0));
        one += u32::from(p.with[0] == 1);
        let truth = truth(&t);
        let wrongs = |t: &Table| {
            let yes = search(&t.ask(&t.play()), None).answer == Answer::Yes;
            u32::from(yes && truth == Some(Slow::Not))
        };
        once += wrongs(&read);
        let mut forgets = t.clone();
        forgets.sum = None;
        unasked += wrongs(&forgets);
    }
    println!(
        "{dealt} tables with counters that the cost and the mana take, {any} of any kind, {one} from one object; \
         read once wrong on {once}, not asked wrong on {unasked}"
    );
    let n = n as u32;
    assert!(dealt > n / 20 && any > n / 100 && one > n / 50 && once >= n / 400 && unasked >= n / 100);
}

/// What was played can be paid: on tables too large to try everything, some steps are taken at will
/// and the play asks for exactly what is there then. The answer may be a limit, never no.
#[test]
fn it_finds_what_was_played() {
    finds(Table::deal);
}

/// The same with what is rare in a game.
#[test]
fn it_finds_what_was_played_on_rare_tables() {
    finds(Table::rare);
}

fn finds(deal: impl Fn(u64, u8) -> Table) {
    let (first, n) = (number("GX_PAY_SEED", 0), number("GX_PAY_TABLES", 4_000));
    let (mut yes, mut searched, mut stopped, mut idles) = (0u32, 0u32, 0u32, 0u32);
    let mut full = 0u32;
    for seed in first..first + n {
        let Some(t) = deal(seed, 14).played(&mut Deck::new(!seed)) else {
            continue;
        };
        if let Some(e) = wrong(&t, Some(Slow::Paid)) {
            let bad = |t: &Table| truth(t).is_some_and(|s| wrong(t, Some(s)).is_some());
            let t = if bad(&t) { t.least(bad) } else { t };
            panic!("table {seed}: {e}\nleast: {:?}\n{t}", wrong(&t, truth(&t)));
        }
        let told = search(&t.ask(&t.play()), None);
        yes += u32::from(told.answer == Answer::Yes);
        let room = told.answer != Answer::Limit(Why::Pool);
        full += u32::from(!room);
        stopped += u32::from(room && told.answer != Answer::Yes);
        searched += u32::from(told.positions != 0);
        idles += u32::from(idle(&t));
    }
    println!(
        "{n} tables: {yes} paid, {stopped} stopped at a limit; {searched} searched; {idles} plans \
         with a step for nothing; no room in the pool {full}"
    );
    let n = n as u32;
    assert!(yes > n / 2 && searched > n / 4 && stopped <= n / 100 && idles <= n / 1_000);
    assert!(full <= n / 50);
}

/// A board that did not pay is not searched again: fewer steps are made for the same answer, which a limit alone can
/// turn into the true one.
#[test]
fn it_searches_no_board_twice() {
    let (first, n) = (number("GX_PAY_SEED", 0), number("GX_PAY_TABLES", 1_000));
    let [mut with, mut without, mut less] = [0u32; 3];
    for seed in first..first + n {
        let (t, marks) = open::deal(seed);
        let [a, b] = [true, false].map(|r| open::ask_as(&t, marks, r));
        let limit = matches!(b.told.answer, Answer::Limit(_));
        assert!(limit || a.told.answer == b.told.answer, "table {seed}: {marks:x?}\n{t}");
        assert!(limit || a.made <= b.made, "table {seed}: {} steps, not {}", a.made, b.made);
        (with, without) = (with + a.made, without + b.made);
        less += u32::from(a.made < b.made);
    }
    println!("{n} tables: {with} steps, {without} without the memory; fewer on {less}");
    assert!(less != 0 && with < without);
}

/// Tables of which some steps are not in the records, but made by [`open::Rules`], which knows them:
/// what is said is what the slow search says of the whole table, or a limit.
#[test]
fn it_goes_on_after_steps_that_the_records_do_not_hold() {
    let (first, n) = (number("GX_PAY_SEED", 0), number("GX_PAY_TABLES", 4_000));
    // Paid, not, a limit; those with steps made by the rules, and paid after one.
    let mut seen = [0u32; 5];
    for seed in first..first + n {
        let (t, marks) = open::deal(seed);
        let Some(truth) = truth(&t) else { continue };
        let said = open::ask(&t, marks);
        if let Some(e) = open::wrong(truth, &said) {
            let bad = |t: &Table| {
                let truth = self::truth(t);
                truth.is_some_and(|s| open::wrong(s, &open::ask(t, marks)).is_some())
            };
            let t = if bad(&t) { t.least(bad) } else { t };
            panic!(
                "table {seed}: {e}\n{marks:x?}\nleast: {:?}\n{t}",
                self::truth(&t)
            );
        }
        let place = match said.told.answer {
            Answer::Yes => 0,
            Answer::No => 1,
            Answer::Limit(_) => 2,
        };
        // Those limits are counted by themselves.
        seen[place] += u32::from(place != 2 || !more(&t));
        seen[3] += u32::from(said.made != 0);
        seen[4] += u32::from(said.stands != 0);
    }
    let [yes, no, limit, made, after] = seen;
    println!(
        "{n} tables: {yes} paid, {no} not, {limit} at a limit; {made} with real steps, {after} paid \
         after one"
    );
    let n = n as u32;
    // A part that asks for a group is more often left open: a step nobody told of may bring what goes with the rest.
    assert!(yes > n / 5 && no > n / 5 && limit < n / 16 && made > n / 5 && after > n / 50);
}
