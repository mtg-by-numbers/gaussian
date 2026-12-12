//! A hosted search seat (`search[k=v]`): seat 0 roots `gx-search` at the
//! decision posed to it and plays the search's choice, and every decision it
//! does not search is its base policy's (`native-hbot`), answered as a native
//! seat is with the program's card facts attached (the tree walks with `hbot`
//! and the facts, D26), or without them under `walk = "heuristic"`, the seat
//! before D26. The seat plays a real-card game to its end; a value above a cap
//! is refused by name; the game's simulations are spent and the seat answers
//! with its base from then on; two runs of one seed answer alike; the two walks
//! play different games; and a [`gx_server::session::SearchJob`] answers as
//! `search_choose` does. Skips, saying so, when the card release is absent.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_encode::facts::CardFacts;
use gx_policy::Policy as _;
use gx_policy::registry::{self, Baseline};
use gx_server::bot::{Policy, SearchSeat};
use gx_server::record::Entry;
use gx_server::search_settings::{self, SearchCaps, Strategy, Walk};
use gx_server::session::{Answer, N, Session, State};

/// Decisions a game may pose before a test gives up: a seat that stops
/// answering fails the test instead of hanging.
const LIMIT: u64 = 3_000;
/// Seat 0's settings: small enough that a full game finishes quickly, and a
/// tree search, so the macro-variant path is the one exercised. The walk is
/// the default, `hbot` with the card facts.
const SETTINGS: &str = "search[sims=8;max_steps=32;limit=4]";
/// The same with the walk before D26 reached the server.
const HEURISTIC: &str = "search[sims=8;max_steps=32;limit=4;walk=heuristic]";
/// The same with the flat strategy, which has no tree and no macro edges.
const FLAT: &str = "search[strategy=flat;sims=4;max_steps=16;limit=4]";

/// The real-card game of `seed`, automatic payment on: the search seat's base
/// is `hbot`, which pays for no spell itself (`Info::needs_autopay`).
fn game(seed: u64) -> Option<(Session<&'static RealBook>, &'static RealBook, Vec<String>)> {
    let r = gx_server::real::program().unwrap_or_else(|e| panic!("{e}"))?;
    let setup = gx_server::real::setup(r, seed, true);
    let s = Session::new(&r.book, r.names.clone(), setup).unwrap_or_else(|e| panic!("{e}"));
    Some((s, &r.book, r.names.clone()))
}

/// Prints why a test played no game and reports that it skipped.
fn skip(what: &str) {
    println!("search_seat: SKIP {what}: {}", gx_front::ogram::ABSENT);
}

/// Seat 0's search seat and every seat's `native-hbot` baseline, reset for a
/// game of `seed`.
fn seats(seed: u64, text: &str, caps: &SearchCaps) -> (SearchSeat, [Baseline; N]) {
    let search = match Policy::search(text, caps, seed, 0) {
        Ok(Policy::Search(b)) => *b,
        Ok(_) => panic!("`{text}` is a search policy"),
        Err(e) => panic!("{e}"),
    };
    let bases: [Baseline; N] = core::array::from_fn(|i| {
        let mut b = registry::baseline("hbot").expect("hbot is registered");
        b.reset(seed, i as u8);
        b
    });
    (search, bases)
}

/// Answers the posed decision: seat 0 through its search seat, every other
/// seat through its baseline.
fn step<P: gx_view::ce::part::Program>(
    s: &mut Session<P>,
    search: &mut SearchSeat,
    bases: &mut [Baseline; N],
) -> (u8, Answer) {
    let seat = s.posed().expect("a posed decision").decision.answerer;
    let a = if seat == 0 {
        s.search_choose(0, search).expect("seat 0's search answers")
    } else {
        s.native_choose(seat, &mut bases[usize::from(seat)])
            .expect("a native answer")
    };
    (seat, a)
}

/// Plays `s` to its end or `LIMIT` decisions, answering with `search` and
/// `bases`; a refusal panics with the decision it was at.
fn play<P: gx_view::ce::part::Program>(
    s: &mut Session<P>,
    search: &mut SearchSeat,
    bases: &mut [Baseline; N],
) -> u64 {
    let mut n = 0;
    while n < LIMIT && s.posed().is_some() {
        let (seat, a) = step(s, search, bases);
        s.answer(seat, &a)
            .unwrap_or_else(|e| panic!("decision {n}: seat {seat} refused: {}", e.reason()));
        n += 1;
    }
    n
}

#[test]
fn a_search_seat_plays_a_game_to_the_end() {
    let Some((mut s, _book, _names)) = game(5) else {
        return skip("a search seat plays a game");
    };
    let seed = s.setup().seed;
    let (mut search, mut bases) = seats(seed, SETTINGS, &SearchCaps::DEFAULT);
    let n = play(&mut s, &mut search, &mut bases);
    match s.state() {
        State::Over => {}
        State::Halt(why) => panic!("the game halted after {n} decisions: {why}"),
        State::Posed(_) => assert_eq!(n, LIMIT, "the loop stopped at a posed decision"),
    }
    assert!(
        search.used > 0,
        "the seat searched: {} simulations over {n} decisions",
        search.used
    );
    println!(
        "search_seat: seed {seed}: {n} decisions, {} simulations, {} decisions answered",
        search.used,
        s.decisions()
    );
}

/// The other strategy the settings name: the flat search plays a game too,
/// and its answers go through the same checks.
#[test]
fn a_flat_search_seat_plays_a_game_to_the_end() {
    let Some((mut s, _book, _names)) = game(5) else {
        return skip("a flat search seat plays a game");
    };
    let seed = s.setup().seed;
    let (mut search, mut bases) = seats(seed, FLAT, &SearchCaps::DEFAULT);
    assert_eq!(search.settings.strategy, Strategy::Flat);
    let n = play(&mut s, &mut search, &mut bases);
    match s.state() {
        State::Over => {}
        State::Halt(why) => panic!("the game halted after {n} decisions: {why}"),
        State::Posed(_) => assert_eq!(n, LIMIT, "the loop stopped at a posed decision"),
    }
    assert!(
        search.used > 0,
        "the seat searched: {} simulations",
        search.used
    );
    println!(
        "search_seat: flat, seed {seed}: {n} decisions, {} simulations",
        search.used
    );
}

#[test]
fn the_settings_refuse_a_value_above_the_cap() {
    let e = search_settings::parse("search[sims=128]", &SearchCaps::DEFAULT)
        .expect_err("sims is above the cap");
    assert!(e.contains("sims"), "{e}");
    assert!(e.contains("64"), "the cap is named: {e}");
    let ok = search_settings::parse("search[sims=64]", &SearchCaps::DEFAULT).expect("at the cap");
    assert_eq!(ok.sims, 64);
    // The other two caps, by the same rule.
    for (text, name) in [
        ("search[max_steps=512]", "max_steps"),
        ("search[limit=8]", "limit"),
    ] {
        let e = search_settings::parse(text, &SearchCaps::DEFAULT).expect_err(text);
        assert!(e.contains(name), "{text}: {e}");
    }
}

#[test]
fn edge_state_and_tt_are_real_keys_and_reserved_keys_follow_the_default() {
    use gx_search::sim::Config;
    let caps = SearchCaps::DEFAULT;
    let off = search_settings::parse("search[edge_state=false]", &caps).expect("false");
    assert!(!off.config().edge_state);
    let on = search_settings::parse("search[edge_state=true]", &caps).expect("true");
    assert!(on.config().edge_state);
    // The hosted seat runs without the node cache.
    let plain = Config {
        node_cache: 0,
        ..Config::DEFAULT
    };
    assert_eq!(on.config(), plain);
    let tt = search_settings::parse("search[tt=true]", &caps).expect("tt");
    assert!(tt.config().tt);
    // A reserved key accepts exactly the default and refuses the rest.
    assert!(search_settings::parse("search[name_keys=false]", &caps).is_ok());
    assert!(search_settings::parse("search[name_keys=true]", &caps).is_err());
    // `max_n` is a built search key now, not one a hosted seat reads.
    let e = search_settings::parse("search[max_n=true]", &caps).expect_err("max_n");
    assert!(e.contains("is not a search key"), "{e}");
    let e = search_settings::parse("search[prior_top_k=2]", &caps).expect_err("prior_top_k");
    assert!(!e.contains("not built yet"), "{e}");
}

/// The game budget: with 16 simulations and 8 per searched decision, the seat
/// searches twice and answers with its base from then on, and each of those
/// answers is the base policy's for the same position: with the card facts
/// attached under the `hbot` walk, without them under `walk = "heuristic"`
/// (a native seat's answer, as before D26).
#[test]
fn the_game_budget_falls_back_to_the_base() {
    for (text, with_facts) in [(SETTINGS, true), (HEURISTIC, false)] {
        if !budget(text, with_facts) {
            return skip("the game budget falls back to the base");
        }
    }
}

/// [`the_game_budget_falls_back_to_the_base`] for one setting; `false` when
/// the card release is absent.
fn budget(text: &str, with_facts: bool) -> bool {
    let Some((mut s, book, names)) = game(5) else {
        return false;
    };
    let seed = s.setup().seed;
    let caps = SearchCaps {
        game_sims: 16,
        ..SearchCaps::DEFAULT
    };
    let (mut search, mut bases) = seats(seed, text, &caps);
    assert_eq!(search.settings.hbot(), with_facts, "{text}");
    let cards = u16::try_from(names.len()).expect("a u16 card count");
    let table = CardFacts::build(book, cards);
    let facts = with_facts.then_some(&table);
    // The base policy, answering the same decisions the seat's base answers,
    // from the same seed and seat: its answers are the ones to compare.
    let mut compare = bases[0];
    let mut fell_back = 0u64;
    let mut n = 0;
    while n < LIMIT {
        let Some(p) = s.posed() else { break };
        let seat = p.decision.answerer;
        let a = if seat == 0 {
            let spent = search.used >= search.caps.game_sims;
            let a = s.search_choose(0, &mut search).expect("seat 0 answers");
            if spent {
                let b = s
                    .native_choose_with(0, &mut compare, facts)
                    .expect("a native answer");
                assert_eq!(
                    a.ids, b.ids,
                    "{text}: decision {n}, after {} simulations: the base's answer",
                    search.used
                );
                fell_back += 1;
            }
            a
        } else {
            s.native_choose(seat, &mut bases[usize::from(seat)])
                .expect("a native answer")
        };
        s.answer(seat, &a)
            .unwrap_or_else(|e| panic!("decision {n}: seat {seat} refused: {}", e.reason()));
        n += 1;
    }
    assert!(
        search.used >= caps.game_sims,
        "{text}: the budget was spent: {} of {} simulations",
        search.used,
        caps.game_sims
    );
    assert!(
        fell_back > 0,
        "{text}: an answer after the budget was compared with the base"
    );
    println!(
        "search_seat: {text}: seed {seed}: {} simulations, {fell_back} answers after the budget, {n} decisions",
        search.used
    );
    true
}

/// Two runs of one seed and one setting give the same answers: the search
/// reads no clock and draws only from the table's bot seed.
#[test]
fn a_search_seat_is_deterministic() {
    let played = |seed: u64| -> Option<Vec<Entry>> {
        let (mut s, _book, _names) = game(seed)?;
        let bot_seed = s.setup().seed;
        let (mut search, mut bases) = seats(bot_seed, SETTINGS, &SearchCaps::DEFAULT);
        play(&mut s, &mut search, &mut bases);
        Some(s.entries())
    };
    let (Some(a), Some(b)) = (played(5), played(5)) else {
        return skip("a search seat is deterministic");
    };
    assert!(!a.is_empty(), "the game was played");
    assert_eq!(a, b, "two runs of seed 5");
    println!("search_seat: seed 5: {} identical entries", a.len());
}

/// The default walk is `hbot` (D26), and `walk = "heuristic"` keeps the
/// earlier seat: the two play seed 5 differently, and each is deterministic.
/// That the heuristic walk answers exactly as the seat before D26 did is
/// checked against main's binary when the default changes (the pull request
/// that made it), since a pinned game would move with every rules change.
#[test]
fn the_walk_key_names_the_earlier_seat() {
    let played = |text: &str| -> Option<(Walk, Vec<Entry>)> {
        let (mut s, _book, _names) = game(5)?;
        let bot_seed = s.setup().seed;
        let (mut search, mut bases) = seats(bot_seed, text, &SearchCaps::DEFAULT);
        play(&mut s, &mut search, &mut bases);
        Some((search.settings.walk, s.entries()))
    };
    let (Some(hbot), Some(heur), Some(again)) =
        (played(SETTINGS), played(HEURISTIC), played(HEURISTIC))
    else {
        return skip("the walk key names the earlier seat");
    };
    assert_eq!((hbot.0, heur.0), (Walk::Hbot, Walk::Heuristic));
    assert_eq!(heur.1, again.1, "two runs of the heuristic walk");
    assert_ne!(hbot.1, heur.1, "the hbot walk plays a different game");
    println!(
        "search_seat: seed 5: hbot walk {} entries, heuristic walk {} entries",
        hbot.1.len(),
        heur.1.len()
    );
}

/// A [`gx_server::session::SearchJob`] answers as `search_choose` does: the two
/// sessions are in step, and at the first searched decision the job's answer
/// and the session's own search agree.
#[test]
fn a_job_answers_like_search_choose() {
    let (Some((mut a, book, _names)), Some((mut b, _book_b, _names_b))) = (game(5), game(5)) else {
        return skip("a job answers like search_choose");
    };
    let seed = a.setup().seed;
    let (mut sa, mut bases) = seats(seed, SETTINGS, &SearchCaps::DEFAULT);
    let (mut sb, mut sbases) = seats(seed, SETTINGS, &SearchCaps::DEFAULT);
    let mut compared = 0u64;
    let mut n = 0;
    while n < LIMIT {
        let Some(p) = a.posed() else { break };
        let seat = p.decision.answerer;
        assert_eq!(
            a.posed().map(|q| q.decision),
            b.posed().map(|q| q.decision),
            "decision {n}: the two sessions are in step"
        );
        let ans = if seat == 0 {
            match a.search_job(0, &sa) {
                Some(job) => {
                    let from_job = job.run(book, &mut sa);
                    let from_session = b.search_choose(0, &mut sb).expect("seat 0 answers");
                    assert_eq!(
                        from_job, from_session,
                        "decision {n}: the job and the session's search"
                    );
                    compared += 1;
                    from_job
                }
                None => a.search_choose(0, &mut sa).expect("seat 0 answers"),
            }
        } else {
            let x = a
                .native_choose(seat, &mut bases[usize::from(seat)])
                .expect("a native answer");
            let y = b
                .native_choose(seat, &mut sbases[usize::from(seat)])
                .expect("a native answer");
            assert_eq!(x, y, "decision {n}: seat {seat}'s native answers");
            x
        };
        a.answer(seat, &ans)
            .unwrap_or_else(|e| panic!("decision {n}: seat {seat} refused: {}", e.reason()));
        b.answer(seat, &ans)
            .unwrap_or_else(|e| panic!("decision {n}: seat {seat} refused: {}", e.reason()));
        n += 1;
    }
    assert!(compared > 0, "a searched decision was compared");
    println!("search_seat: seed {seed}: {compared} searched decisions, {n} decisions");
}

/// The base-policy prior share reaches the search: a seat with it plays a
/// short game to its end, searches, and plays differently from a seat with a
/// share of zero (its searches are not all the base answer); the plain seat
/// has the default share, 0.7.
#[test]
fn the_base_prior_share_reaches_the_search() {
    const PRIOR: &str = "search[sims=8;max_steps=32;limit=4;base_prior_own=0.7;base_prior_opp=0.3]";
    const OWN: &str = "search[sims=8;max_steps=32;limit=4;base_prior_own=0.7]";
    const ZERO: &str = "search[sims=8;max_steps=32;limit=4;base_prior_own=0;base_prior_opp=0]";
    let played = |text: &str| -> Option<(Vec<Entry>, u64)> {
        let (mut s, _book, _names) = game(5)?;
        let bot_seed = s.setup().seed;
        let (mut search, mut bases) = seats(bot_seed, text, &SearchCaps::DEFAULT);
        let n = play(&mut s, &mut search, &mut bases);
        match s.state() {
            State::Over => {}
            State::Halt(why) => panic!("the game halted after {n} decisions: {why}"),
            State::Posed(_) => assert_eq!(n, LIMIT, "the loop stopped at a posed decision"),
        }
        Some((s.entries(), search.used))
    };
    let (Some((plain, _)), Some((zero, _)), Some((prior, used)), Some((own, _))) =
        (played(SETTINGS), played(ZERO), played(PRIOR), played(OWN))
    else {
        return skip("the base prior share reaches the search");
    };
    assert!(used > 0, "the seat with a share searched");
    // The default share is 0.7 at own points (D31): written out it is the plain seat.
    assert_eq!(plain, own, "the default share is 0.7");
    assert_ne!(plain, zero, "a share of zero is the earlier search");
    assert_ne!(zero, prior, "the share changed the searches' answers");
}
