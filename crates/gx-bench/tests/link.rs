//! A program linked per game from deck lists (`gx_bench::real_cmdr::link`)
//! and the legality word from the release's statuses (15 "Legality word",
//! CR 100.2a, 903.5): a banned card is refused by a format row reading the
//! field it is banned in and passes a row whose field marks it legal; the
//! four Commander decks still pass; linking their lists by Oracle id plays
//! the same game; a list with blocked cards is refused card by card; more
//! cards than the program's id space is refused; a list whose counts pass the
//! largest deck is refused before any deck is built. Prints Oracle ids and
//! counts only; skips, saying so, when the release is absent.

gx_alloc::install!();

use std::collections::BTreeMap;
use std::sync::OnceLock;

use gx_bench::real::{Missing, Real};
use gx_bench::real_cmdr::{self, link};
use gx_bench::transition::n4;
use gx_prog::card::CardId;
use gx_view::derive::Program as _;
use gx_prog::format::{DeckError, FIELDS, FORMATS, Format, LegalityField, Status};

/// Turns a game may take (as `real_commander`'s test).
const TURNS: u32 = 240;

/// The pool, loaded once for the binary: (pool, load CPU ms on this
/// thread, resident kB before and after).
fn pool() -> Option<&'static link::Pool> {
    static POOL: OnceLock<Option<(link::Pool, u64, u64, u64)>> = OnceLock::new();
    POOL.get_or_init(|| {
        let before = rss_kb();
        let t = cpu_ms();
        let p = match link::Pool::load() {
            Ok(p) => p,
            Err(Missing::Absent) => return None,
            Err(Missing::Broken(e)) => panic!("{e}"),
        };
        let (d, after) = (cpu_ms() - t, rss_kb());
        println!("link: Pool::load cpu_ms={d} rss_kb_before={before} rss_kb_after={after}");
        Some((p, d, before, after))
    })
    .as_ref()
    .map(|(p, ..)| p)
}

fn skip() {
    println!("link: SKIP: {}", gx_front::ogram::ABSENT);
}

/// This thread's CPU time in ms (Linux `schedstat`), 0 elsewhere: the
/// workspace bans the wall clock, and CPU time is steady on a loaded box.
fn cpu_ms() -> u64 {
    std::fs::read_to_string("/proc/thread-self/schedstat")
        .ok()
        .and_then(|s| s.split_whitespace().next()?.parse::<u64>().ok())
        .map_or(0, |ns| ns / 1_000_000)
}

/// Resident set size in kB (Linux), 0 elsewhere.
fn rss_kb() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("VmRSS:"))
                .and_then(|l| l.split_whitespace().nth(1)?.parse().ok())
        })
        .unwrap_or(0)
}

/// The constructed row reading `field` (no commanders, 60 cards).
fn row_of(field: LegalityField) -> Option<&'static Format> {
    FORMATS
        .iter()
        .find(|f| f.commander.is_none() && f.legality == field)
}

/// The Oracle id of `c`'s card id `id`, through its name.
fn oracle_of(p: &link::Pool, c: &real_cmdr::RealCmdr, id: u16) -> String {
    let name = &c.names[usize::from(id) - 1];
    p.resolve(name).expect("a deck card resolves").to_owned()
}

/// CR 100.2a: a pool card the release marks banned in a constructed field
/// fails the deck check of the row reading that field, and passes the row
/// of a field marking it legal. Prints pool counts by status per field.
#[test]
fn banned_card_refused_by_its_field_only() {
    let Some(p) = pool() else { return skip() };
    let mut counts = [[0usize; 4]; 7];
    for id in p.lowered_ids() {
        let w = p.legality(id);
        for (k, (f, _)) in FIELDS.iter().enumerate() {
            counts[k][w.get(*f) as usize] += 1;
        }
    }
    for (k, (_, name)) in FIELDS.iter().enumerate() {
        let [n, l, r, b] = counts[k];
        println!("link: lowered pool {name} not_legal={n} legal={l} restricted={r} banned={b}");
    }
    let pick = p.lowered_ids().find_map(|id| {
        let w = p.legality(id);
        let banned = FIELDS
            .iter()
            .map(|f| f.0)
            .find(|&f| w.get(f) == Status::Banned && row_of(f).is_some())?;
        let legal = FIELDS
            .iter()
            .map(|f| f.0)
            .find(|&f| w.get(f) == Status::Legal && row_of(f).is_some())?;
        p.reasons(id)
            .is_empty()
            .then(|| (id.to_owned(), banned, legal))
    });
    let (card, banned, legal) =
        pick.expect("a linkable pool card banned in one constructed field and legal in another");
    println!("link: banned card {card} field {banned:?}, legal in {legal:?}");
    let c = real_cmdr::load().unwrap_or_else(|e| panic!("{e:?}"));
    let basic = oracle_of(p, &c, *c.decks[0].last().expect("a deck"));
    let list = link::List {
        main: vec![(card.clone(), 1), (basic, 59)],
        commanders: Vec::new(),
    };
    let l = link::link(p, &[list]).unwrap_or_else(|r| panic!("{:?}", r.by_reason));
    let id = l.decks[0][0];
    let fb = row_of(banned).expect("row");
    let fl = row_of(legal).expect("row");
    assert_eq!(
        l.check(0, fb),
        Err(DeckError::Banned(CardId(id))),
        "banned in {}",
        fb.name
    );
    assert_eq!(l.check(0, fl), Ok(()), "legal in {}", fl.name);
}

/// CR 903.5: the four built decks pass the Commander check under the
/// release's own statuses, and the facts carry those statuses (not one
/// word for every card).
#[test]
fn commander_decks_pass_with_release_statuses() {
    let c = match real_cmdr::load() {
        Ok(c) => c,
        Err(Missing::Absent) => return skip(),
        Err(Missing::Broken(e)) => panic!("{e}"),
    };
    for k in 0..4 {
        c.check(k).unwrap_or_else(|e| panic!("deck {k}: {e:?}"));
    }
    let words: std::collections::BTreeSet<u16> =
        c.facts.iter().skip(1).map(|f| f.legality.0).collect();
    println!(
        "link: distinct legality words in the Commander program: {}",
        words.len()
    );
    assert!(words.len() > 1, "the facts carry each card's own statuses");
    assert!(
        // The dungeons come from outside the decks (CR 309.2).
        (c.facts.iter().skip(1).zip(&c.families)).all(|(f, &family)| {
            family == "dungeon"
                || f.legality.get(LegalityField::Commander) == Status::Legal
                || f.legality.get(LegalityField::Commander) == Status::Restricted
        }),
        "every picked Commander deck card is Commander-legal"
    );
}

/// The four Commander decks' lists, by Oracle id, in library order.
fn lists_of(p: &link::Pool, c: &real_cmdr::RealCmdr) -> Vec<link::List> {
    (0..4)
        .map(|k| {
            let mut main: Vec<(String, u32)> = Vec::new();
            for &id in &c.decks[k] {
                let o = oracle_of(p, c, id);
                match main.last_mut() {
                    Some((last, n)) if *last == o => *n += 1,
                    _ => main.push((o, 1)),
                }
            }
            link::List {
                main,
                commanders: vec![oracle_of(p, c, c.commanders[k])],
            }
        })
        .collect()
}

/// Linking the four decks' lists gives the same program ids, decks and
/// facts as `real_cmdr::load`, and its seed-1 game the same chain hash,
/// turns and winners as `real_cmdr_play(1, ..)`. Prints the link time.
#[test]
fn linked_lists_play_the_built_game() {
    let Some(p) = pool() else { return skip() };
    let c = real_cmdr::load().unwrap_or_else(|e| panic!("{e:?}"));
    let lists = lists_of(p, &c);
    let t = cpu_ms();
    let l = link::link(p, &lists).unwrap_or_else(|r| panic!("{:?}", r.by_reason));
    println!(
        "link: link of four 100-card lists cpu_ms={} cards={}",
        cpu_ms() - t,
        l.book.len()
    );
    assert_eq!(l.names, c.names, "same cards, same ids");
    assert_eq!(l.facts, c.facts, "same deck facts");
    for k in 0..4 {
        assert_eq!(l.decks[k], c.decks[k], "deck {k}");
        assert_eq!(l.commanders[k], vec![c.commanders[k]], "commander {k}");
        l.check(k, &FORMATS[0])
            .unwrap_or_else(|e| panic!("deck {k}: {e:?}"));
    }
    let want = n4::real_cmdr_play(1, TURNS)
        .unwrap_or_else(|e| panic!("{e:?}"))
        .expect("release present");
    let colours: [u8; 4] = core::array::from_fn(|k| {
        let cm = l.commanders[k][0];
        l.facts[usize::from(cm)].identity.bits().trailing_zeros() as u8
    });
    let real = Real {
        lowerable: l.book.len(),
        decks: core::array::from_fn(|k| l.decks[k].clone()),
        names: l.names.clone(),
        colours,
        spells: [real_cmdr::SPELLS; 4],
        facts: l.facts.clone(),
        book: l.book,
    };
    let seating = n4::Seating {
        libraries: core::array::from_fn(|i| real.decks[i % 4].clone()),
        commanders: core::array::from_fn(|i| Some(l.commanders[i % 4][0])),
        partners: [None; 4],
        seed: 1,
        commander: true,
        options: gx_core::control::game::Options::DEFAULT,
        policy: n4::Policy::Commander,
        record: true,
    };
    let (mut w, mut d) = n4::RealWorld::seat(real, seating).unwrap_or_else(|e| panic!("{e:?}"));
    while w.stats.turns <= TURNS {
        match w
            .play_j::<gx_state::journal::Full>(&d)
            .unwrap_or_else(|e| panic!("{e:?}"))
        {
            gx_core::control::Outcome::Decision(next) => d = next,
            _ => break,
        }
    }
    let hash = w.reach.as_ref().expect("recorded").hash();
    println!(
        "link: seed 1 turns={} winners={:#06b}",
        w.stats.turns, w.stats.winners
    );
    assert_eq!(hash, want.reach.hash(), "chain hash");
    assert_eq!(w.stats.turns, want.stats.turns, "turns");
    assert_eq!(w.stats.winners, want.stats.winners, "winners");
}

/// Two commanders at one seat (CR 702.124b, 903.6): both are linked, seated
/// in the command zone with the seat's identity their union (CR 702.124c,
/// 903.4), the game plays, and its commander-damage matrix has a cell for
/// each commander (CR 903.10a, 702.124d).
#[test]
fn two_commanders_are_seated_and_play() {
    let Some(p) = pool() else { return skip() };
    let c = real_cmdr::load().unwrap_or_else(|e| panic!("{e:?}"));
    let mut lists = lists_of(p, &c);
    let second = oracle_of(p, &c, c.commanders[1]);
    lists[0].commanders.push(second);
    // The deck stays 100 cards with its two commanders (CR 702.124b).
    match lists[0].main.last_mut() {
        Some((_, n)) if *n > 1 => *n -= 1,
        _ => {
            lists[0].main.pop();
        }
    }
    let l = link::link(p, &lists).unwrap_or_else(|r| panic!("{:?}", r.by_reason));
    assert_eq!(l.commanders[0], vec![c.commanders[0], c.commanders[1]]);
    let runs = gx_bench::real_cmdr::playable::play(p, &lists, &[1, 2], TURNS)
        .unwrap_or_else(|e| panic!("two commanders play: {e}"));
    assert_eq!(runs.len(), 2);
    assert!(runs.iter().all(|r| r.stalls == 0), "{runs:?}");
}

/// A fresh pool lowers nothing at load and, after the four decks are linked,
/// only the distinct chosen cards: not the release's. Prints the load CPU and
/// resident delta.
#[test]
fn linking_lowers_only_the_chosen_cards() {
    let before = rss_kb();
    let t = cpu_ms();
    let fresh = match link::Pool::load() {
        Ok(p) => p,
        Err(Missing::Absent) => return skip(),
        Err(Missing::Broken(e)) => panic!("{e}"),
    };
    println!(
        "link: fresh Pool::load cpu_ms={} rss_kb_delta={}",
        cpu_ms() - t,
        rss_kb().saturating_sub(before)
    );
    assert_eq!(fresh.lowered_count(), 0, "load lowers nothing");
    let Some(p) = pool() else { return skip() };
    let c = real_cmdr::load().unwrap_or_else(|e| panic!("{e:?}"));
    let lists = lists_of(p, &c);
    let l = link::link(&fresh, &lists).unwrap_or_else(|r| panic!("{:?}", r.by_reason));
    println!(
        "link: lowered {} of {} indexed after linking",
        fresh.lowered_count(),
        fresh.lowered_ids().count()
    );
    // The dungeons come from outside the lists (CR 309.2), not from the pool.
    let chosen = l.book.len() - l.book.dungeons().len();
    assert_eq!(fresh.lowered_count(), chosen, "the chosen cards only");
    assert!(fresh.lowered_count() < fresh.lowered_ids().count());
}

/// A list naming an unknown card, a pool card the front end refuses and a
/// lowered card the compiler refuses is refused with each card's reasons,
/// counted by reason, and no program.
#[test]
fn blocked_cards_refused_with_reasons() {
    let Some(p) = pool() else { return skip() };
    let engine = |k: &str| k.starts_with("engine:") || k.starts_with("compile:");
    let front = p
        .ids()
        .find(|id| !p.is_lowered(id) && !p.reasons(id).is_empty())
        .expect("a pool card the front end refuses")
        .to_owned();
    let compile = p
        .lowered_ids()
        .find(|id| p.reasons(id).iter().any(|k| engine(k)))
        .expect("a lowered card the compiler refuses")
        .to_owned();
    let good = p
        .lowered_ids()
        .find(|id| p.reasons(id).is_empty())
        .expect("a card that links")
        .to_owned();
    let unknown = "no-such-card".to_owned();
    let list = link::List {
        main: vec![
            (good, 1),
            (unknown.clone(), 1),
            (front.clone(), 2),
            (compile.clone(), 1),
        ],
        commanders: Vec::new(),
    };
    let r = match link::link(p, &[list]) {
        Ok(_) => panic!("a list with blocked cards links"),
        Err(r) => r,
    };
    println!("link: refused {:?}", r.by_reason);
    let by: BTreeMap<&str, &Vec<String>> = r.cards.iter().map(|(k, v)| (k.as_str(), v)).collect();
    assert_eq!(
        r.cards.len(),
        3,
        "one entry per blocked card: {:?}",
        r.cards
    );
    assert_eq!(
        by.get(unknown.as_str()).map(|v| v.as_slice()),
        Some(&["pool:absent".to_owned()][..])
    );
    assert!(
        by[front.as_str()]
            .iter()
            .all(|k| !engine(k) && k != "pool:absent"),
        "front-end kinds"
    );
    assert!(
        by[compile.as_str()].iter().all(|k| engine(k)),
        "compiler kinds"
    );
    assert_eq!(r.by_reason.get("pool:absent"), Some(&1));
    let total: usize = r.cards.iter().map(|(_, v)| v.len()).sum();
    assert_eq!(
        r.by_reason.values().sum::<usize>(),
        total,
        "each card counted once per reason"
    );
}

/// More distinct cards than the program's routine id space (1,023) is
/// refused `link:id space` before anything compiles.
#[test]
fn past_the_id_space_is_refused() {
    let Some(p) = pool() else { return skip() };
    let main: Vec<(String, u32)> = p
        .lowered_ids()
        .take(link::ID_SPACE + 1)
        .map(|id| (id.to_owned(), 1))
        .collect();
    assert_eq!(main.len(), link::ID_SPACE + 1);
    let r = match link::link(
        p,
        &[link::List {
            main,
            commanders: Vec::new(),
        }],
    ) {
        Ok(_) => panic!("1,024 cards link"),
        Err(r) => r,
    };
    assert_eq!(
        r.by_reason.get("link:id space"),
        Some(&(link::ID_SPACE + 1))
    );
    assert!(r.cards.is_empty());
}

/// A list whose counts pass the largest deck (the Commander row's
/// `deck_max`) is refused `link:deck size` before a deck is built: a count
/// of 4,000,000,000 copies is an error at once, not an 8 GB vector, and
/// two such counts, which overflow a `u32`, are an error too.
#[test]
fn a_count_past_the_largest_deck_is_refused() {
    let Some(p) = pool() else { return skip() };
    let c = real_cmdr::load().unwrap_or_else(|e| panic!("{e:?}"));
    let card = oracle_of(p, &c, c.decks[0][0]);
    let list = |main: Vec<(String, u32)>| link::List {
        main,
        commanders: Vec::new(),
    };
    assert_eq!(link::MAX_DECK, 100, "the Commander row's deck_max");
    let huge = list(vec![(card.clone(), 4_000_000_000)]);
    assert_eq!(huge.size(), 4_000_000_000);
    let twice = list(vec![
        (card.clone(), 4_000_000_000),
        (card.clone(), 4_000_000_000),
    ]);
    assert_eq!(twice.size(), u32::MAX, "an overflow is the largest size");
    for l in [huge, twice] {
        let r = match link::link(p, &[l]) {
            Ok(_) => panic!("a four-billion-card list links"),
            Err(r) => r,
        };
        assert!(r.by_reason.contains_key(link::OVERSIZE), "{r:?}");
        assert!(r.cards.is_empty());
    }
    // One card past the largest deck is refused; the deck itself is not.
    let past = list(vec![(card, link::MAX_DECK + 1)]);
    assert!(link::link(p, &[past]).is_err_and(|r| r.by_reason.contains_key(link::OVERSIZE)));
}

/// CR 718.2: the Attractions of a list do not count toward its size, and are held up to their own number.
#[test]
fn attractions_do_not_count_toward_the_largest_deck() {
    use gx_prog::format::deck::ATTRACTIONS_MAX;
    let Some(p) = pool() else { return skip() };
    let c = real_cmdr::load().unwrap_or_else(|e| panic!("{e:?}"));
    let card = oracle_of(p, &c, c.decks[0][0]);
    let ride = "2155f3d8-c876-42bc-b546-a476425a4133";
    let link = |cards: u32, rides: u32| {
        let main = vec![(card.clone(), cards), (ride.to_owned(), rides)];
        let commanders = Vec::new();
        link::link(p, &[link::List { main, commanders }])
    };
    let l = link(link::MAX_DECK, 15).unwrap_or_else(|r| panic!("{r:?}"));
    assert_eq!(l.decks[0].len(), 115);
    for (cards, rides) in [(link::MAX_DECK + 1, 15), (1, ATTRACTIONS_MAX + 1), (1, u32::MAX)] {
        let r = link(cards, rides).err().expect("too large a list links");
        assert!(r.by_reason.contains_key(link::OVERSIZE), "{r:?}");
    }
}

/// Times `Pool::all()` on a fresh pool for before/after batching comparison.
#[test]
#[ignore]
fn time_pool_all() {
    let fresh = match link::Pool::load() {
        Ok(p) => p,
        Err(Missing::Absent) => return skip(),
        Err(Missing::Broken(e)) => panic!("{e}"),
    };
    let t = cpu_ms();
    let count = fresh.all().count();
    let elapsed = cpu_ms() - t;
    println!(
        "link: Pool::all count={count} lowered_count={} cpu_ms={elapsed}",
        fresh.lowered_count()
    );
    assert_eq!(count, fresh.lowered_count());
}

/// A stand-in card whose ability takes the initiative (CR 726.2), by Oracle id.
const INITIATIVE: &str = "269a02ca-1425-4b32-81f3-440e1caadb17";

/// A game holding a card that takes the initiative or ventures holds the
/// release's dungeons from outside the game (CR 701.49a, 701.49d), so the
/// venture it triggers has a dungeon to begin (CR 726.2, 309.4c); a game
/// without one links none, and the cards' ids do not move.
#[test]
fn an_initiative_card_brings_the_dungeons_into_the_program() {
    use gx_view::ce::part::Program;
    let Some(p) = pool() else { return skip() };
    let plain = p
        .lowered_ids()
        .find(|id| *id != INITIATIVE && p.reasons(id).is_empty())
        .expect("a plain card")
        .to_owned();
    let list = |c: &str| link::List {
        main: vec![(c.to_owned(), 1)],
        commanders: Vec::new(),
    };
    let with = link::link(p, &[list(INITIATIVE)]).expect("links");
    let without = link::link(p, &[list(&plain)]).expect("links");
    assert!(
        without.book.dungeons().is_empty(),
        "no dungeon without a card that ventures"
    );
    let ds = with.book.dungeons();
    assert!(!ds.is_empty(), "the initiative's dungeon is linked");
    assert!(
        ds.iter().all(|d| d.card > 1),
        "the dungeons follow the lists' cards"
    );
    assert_eq!(with.decks, vec![vec![1]], "the list's card keeps id 1");
    assert_eq!(
        without.oracle_ids.len(),
        without.book.len(),
        "oracle_ids is 1:1 with book"
    );
    assert_eq!(
        with.oracle_ids.len(),
        with.book.len(),
        "oracle_ids includes appended dungeon cards"
    );
    assert_eq!(with.oracle_ids[0], INITIATIVE);
    assert!(with.oracle_ids.len() > 1);
}

/// The five basic lands by Oracle id, one per colour.
const BASICS: [&str; 5] = [
    "ac8cc74d-e43b-4118-bba0-dfa8b9c04d45",
    "5b2460a5-6ae5-4cad-ba94-1a9e98e6e4c0",
    "56719f6a-1a6c-4c0a-8d21-18f7d7350b68",
    "a3fb7228-e76b-4e96-a40e-20b5fed75685",
    "5f0d3be8-e63e-4ade-ae58-6b0c14f2ce6d",
];

/// A two-seat real-card game whose decks hold a card that takes the
/// initiative: the card's ability resolves, the initiative's venture trigger
/// fires (CR 726.2), the dungeon comes from outside the game (CR 701.49a,
/// 701.49d) and its first room's ability triggers (CR 309.4c): a dungeon
/// card of the program is the source of a trigger put on the stack.
#[test]
fn a_real_game_that_takes_the_initiative_ventures() {
    use gx_bench::real_cmdr::link::Pool;
    use gx_bench::transition::n4::{Policy, RealWorld, Seating};
    use gx_core::control::Outcome;
    let Some(p) = pool() else { return skip() };
    let _: &Pool = p;
    let mut main = vec![(INITIATIVE.to_owned(), 24)];
    main.extend(BASICS.iter().map(|b| ((*b).to_owned(), 7)));
    let list = link::List {
        main,
        commanders: Vec::new(),
    };
    let l = link::link(p, &[list.clone(), list]).expect("links");
    let dungeons: Vec<u16> = {
        use gx_view::ce::part::Program;
        l.book.dungeons().iter().map(|d| d.card).collect()
    };
    assert!(!dungeons.is_empty(), "the dungeons are linked");
    let libs = [
        l.decks[0].clone(),
        l.decks[1].clone(),
        Vec::new(),
        Vec::new(),
    ];
    let real = Real {
        lowerable: l.book.len(),
        decks: libs.clone(),
        names: l.names.clone(),
        colours: [0; 4],
        spells: [24; 4],
        facts: l.facts.clone(),
        book: l.book,
    };
    let seating = Seating {
        libraries: libs,
        commanders: [None; 4],
        partners: [None; 4],
        seed: 7,
        commander: false,
        options: gx_core::control::game::Options::DEFAULT,
        policy: Policy::Commander,
        record: true,
    };
    let (mut w, mut d) = RealWorld::seat(real, seating).expect("seats");
    while w.stats.turns <= 20 {
        match w.play_j::<gx_state::journal::Full>(&d).expect("plays") {
            Outcome::Decision(next) => d = next,
            _ => break,
        }
    }
    let reach = w.reach.as_deref().expect("recorded");
    let from_room: u32 = dungeons
        .iter()
        .map(|&c| {
            reach
                .counts
                .triggered
                .get(usize::from(c))
                .copied()
                .unwrap_or(0)
        })
        .sum();
    println!(
        "link: initiative game casts={} room_triggers={from_room}",
        w.stats.casts
    );
    assert!(w.stats.casts > 0, "the initiative card was cast");
    assert!(
        from_room > 0,
        "a room's ability triggered: the venture happened"
    );
}

/// The committed M1 and M1+ deck lists (`tests/m1`), embedded.
const M1_LISTS: [&str; 8] = [
    include_str!("m1/001.ids.tsv"),
    include_str!("m1/002.ids.tsv"),
    include_str!("m1/004.ids.tsv"),
    include_str!("m1/005.ids.tsv"),
    include_str!("m1/093.ids.tsv"),
    include_str!("m1/094.ids.tsv"),
    include_str!("m1/095.ids.tsv"),
    include_str!("m1/096.ids.tsv"),
];

/// The census's verdict for one lowered card, built here as `gx-compile`'s
/// census test builds it: every face, the Class level bars and the Case marks
/// (`compile_lowered`), with one table holding every pool card's name (CR 201.4).
fn census_verdict(l: &gx_front::lower::Lowered, st: &gx_compile::filter::Subtypes) -> Vec<String> {
    let faces: Vec<&gx_front::ir::card::Card> = std::iter::once(&l.card).chain(&l.faces).collect();
    let levels: Vec<gx_compile::class::ClassBar> = l
        .levels
        .iter()
        .map(|lv| gx_compile::class::ClassBar {
            cost: lv.cost,
            first: lv.first,
        })
        .collect();
    let case = l.case.map(|m| gx_compile::case::CaseBar {
        to_solve: m.to_solve,
        solved_first: m.solved_first,
    });
    st.next_judged();
    gx_compile::layout::compile_lowered(&faces, l.layout, &levels, case, st)
        .err()
        .into_iter()
        .collect()
}

/// The program of one list with one copy of each of `ids`.
fn linked(p: &link::Pool, ids: &[&str]) -> link::Linked {
    let main = ids.iter().map(|c| ((*c).to_owned(), 1)).collect();
    let list = link::List {
        main,
        commanders: Vec::new(),
    };
    link::link(p, &[list]).unwrap_or_else(|e| panic!("{ids:?}: {e:?}"))
}

/// Lists that hold both halves of a meld pair link the card they make, after the lists' cards
/// (CR 701.42a, 713.1): each half then names its partner and that card. One half alone links the
/// lists' cards and nothing else.
#[test]
fn both_halves_of_a_meld_pair_bring_the_card_they_make() {
    const PAIR: [&str; 2] = [
        "0e735ba6-7fd1-4d12-b20c-21525dc1e2b5",
        "7cb29569-48e1-4782-9906-fad155ebfafe",
    ];
    const MADE: &str = "f4905c40-003e-4992-b8d7-3f07ba09c686";
    const END_STEP: [&str; 2] = [
        "bce7e45d-b2c5-43aa-91a6-3a3c24f30850",
        "f3e23d5e-bd88-4e7c-a3fb-db2a8cb05b22",
    ];
    const END_STEP_MADE: &str = "b23587e0-9fb7-492e-8bb4-f218e8e4ce6c";
    // The second has the instruction, the first has not.
    const TO_WALKER: [&str; 2] = [
        "c396db03-bf11-4e20-b630-4f9aa8fd78da",
        "df2af646-3e5b-43a3-8f3e-50565889f456",
    ];
    const WALKER: &str = "759406d7-44ae-4260-9ef5-3bb2c92f751a";
    let Some(p) = pool() else { return skip() };
    let meld = |l: &link::Linked, c: u16| l.book.meld_pair(c);
    let both = linked(p, &PAIR);
    assert_eq!(both.oracle_ids, [PAIR[0], PAIR[1], MADE]);
    assert_eq!(both.decks, [[1, 2]], "no deck holds the melded card");
    assert_eq!((meld(&both, 1), meld(&both, 2)), (Some((2, 3)), Some((1, 3))));
    assert_eq!(meld(&both, 3), None);
    assert_eq!(both.facts.len(), 4);
    for half in PAIR {
        let one = linked(p, &[half]);
        assert_eq!(one.oracle_ids, [half]);
        assert_eq!(meld(&one, 1), None);
    }
    // The pair that melds at the beginning of the end step (#6764).
    let step = linked(p, &END_STEP);
    assert_eq!(step.oracle_ids, [END_STEP[0], END_STEP[1], END_STEP_MADE]);
    assert_eq!((meld(&step, 1), meld(&step, 2)), (Some((2, 3)), Some((1, 3))));
    let walker = linked(p, &TO_WALKER);
    assert_eq!(walker.oracle_ids, [TO_WALKER[0], TO_WALKER[1], WALKER]);
    assert_eq!((meld(&walker, 1), meld(&walker, 2)), (Some((2, 3)), Some((1, 3))));
    let other = linked(p, &[TO_WALKER[0]]);
    assert_eq!(meld(&other, 1), None);
    // Two seats with a half each hold the pair between them; the card is linked once.
    let list = |c: &str| link::List {
        main: vec![(c.to_owned(), 2)],
        commanders: Vec::new(),
    };
    let two = link::link(p, &[list(PAIR[1]), list(PAIR[0]), list(PAIR[1])]).expect("links");
    assert_eq!(two.oracle_ids, both.oracle_ids);
    assert_eq!(two.decks, [[2, 2], [1, 1], [2, 2]]);
}

/// A card whose reasons differ from the census: `(oracle id, reasons, census)`.
type Differs = (String, Vec<String>, Vec<String>);

/// The lowered cards of `ids` whose [`link::Pool::reasons`] differ from the
/// census's verdict, and how many were compared.
fn census_disagreements<'a>(
    p: &link::Pool,
    ids: impl IntoIterator<Item = &'a str>,
) -> (usize, Vec<Differs>) {
    let dir = gx_front::ogram::default_dir().expect("the release is present");
    let rel = gx_front::ogram::Release::open(&dir).expect("the release opens");
    let index = gx_front::lower::index::Index::open(&rel).expect("the index opens");
    let st = gx_compile::filter::Subtypes::default();
    st.set_card_names((0..index.len()).filter_map(|i| Some((index.name_at(i)?, i as u16 + 1))));
    let (mut n, mut bad) = (0, Vec::new());
    for id in ids {
        let Some(l) = index.lower_one(id).ok().flatten() else {
            continue;
        };
        if l.is_meld_result() {
            continue;
        }
        n += 1;
        let (ours, census) = (p.reasons(id), census_verdict(&l, &st));
        if ours != census {
            bad.push((id.to_owned(), ours, census));
        }
    }
    (n, bad)
}

/// Cards a front-face-only compile judged unlike the census, one per shape:
/// a Class whose level bars carry a trigger (CR 717.2a), one reading another
/// card's name (CR 201.4), a back face the compiler refuses (CR 712.1) and a
/// Class refused for a level-gated ability.
const CENSUS_SHAPES: [&str; 4] = [
    "00c1788d-c52f-4839-9cd8-11fb86c418b6",
    "00571e7f-4e40-4a07-a529-34580e942338",
    "8f1c1bd6-8420-4de2-81f4-5faa419da301",
    "5bbc3ad0-4865-43f0-8baf-e7f4af5db656",
];

/// 4289: a deck report's reasons are the census's verdict, card for card, on
/// every lowered card of the M1 and M1+ lists and on [`CENSUS_SHAPES`]: a
/// card's back faces and its Class level bars or Case marks compile with it,
/// and a name it reads is found among the pool's names (CR 201.4, 712.1,
/// 717.2a, 720.3a).
#[test]
fn reasons_agree_with_the_census_on_the_m1_lists() {
    let Some(p) = pool() else { return skip() };
    let ids: std::collections::BTreeSet<String> = M1_LISTS
        .iter()
        .flat_map(|t| real_cmdr::names::ids_tsv(t))
        .map(|(_, id, _)| id)
        .chain(CENSUS_SHAPES.map(str::to_owned))
        .collect();
    let (n, bad) = census_disagreements(p, ids.iter().map(String::as_str));
    println!("link: census agreement: {} of {n} M1, M1+ and shape cards differ", bad.len());
    assert!(n > 0, "the lists hold lowered cards");
    assert!(bad.is_empty(), "reasons differ from the census: {bad:?}");
}

/// [`reasons_agree_with_the_census_on_the_m1_lists`] over every lowered pool
/// card (lowers and compiles the whole pool: run with `--ignored`).
#[test]
#[ignore = "lowers the whole pool"]
fn reasons_agree_with_the_census_on_every_pool_card() {
    let Some(p) = pool() else { return skip() };
    let ids: Vec<String> = p.lowered_ids().map(str::to_owned).collect();
    let (n, bad) = census_disagreements(p, ids.iter().map(String::as_str));
    println!("link: census agreement: {} of {n} pool cards differ", bad.len());
    for (id, ours, census) in bad.iter().take(20) {
        println!("link: differs {id} reasons={ours:?} census={census:?}");
    }
    assert!(bad.is_empty(), "{} pool cards differ from the census", bad.len());
}

/// CR 106.6, 903.5a: four Commander decks that hold as many of the wordings of restricted mana as there are, one
/// game. Each wording is a row of the program's table, so a game of the first 64 links with 64 rows, and the game
/// of them all refuses by name if there are more: never a class shared by two wordings.
#[test]
fn four_decks_of_every_mana_wording_link_or_refuse_by_name() {
    use gx_prog::mana_only::ROWS;
    let Some(p) = pool() else { return skip() };
    let dir = gx_front::ogram::default_dir().expect("the pool has loaded");
    let rel = gx_front::ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = gx_front::lower::cached_shared(&rel).expect("the faces decode");
    let legal = gx_bench::real::legalities(&rel).expect("the statuses read");
    let st = gx_compile::filter::Subtypes::default();
    gx_bench::real::faces::name_cards(cards.iter(), &st);
    let legal_in = |id: &str| gx_bench::real::legality::is_commander_legal(legal.get(id));
    // Every distinct row, with the first card that has it.
    let (mut rows, mut picked) = (Vec::new(), Vec::new());
    let (mut every, mut chief) = (Vec::new(), None);
    for l in cards.iter().filter(|l| !l.is_meld_result()) {
        if !census_verdict(l, &st).is_empty() {
            continue;
        }
        let own = st.mana_only();
        for r in own.iter().filter(|r| !every.contains(*r)).collect::<Vec<_>>() {
            every.push(*r);
        }
        if !legal_in(&l.oracle_id) {
            continue;
        }
        let new: Vec<_> = own.into_iter().filter(|r| !rows.contains(r)).collect();
        if !new.is_empty() {
            rows.extend(new);
            picked.push((l.oracle_id.clone(), rows.len()));
        }
        // CR 903.4: a commander of five colours, so any card may be beside it.
        let is = |t| l.card.types.contains(&t);
        if chief.is_none()
            && is(gx_front::ir::filter::CardType::Creature)
            && l.card.supertypes.contains(&gx_front::ir::filter::Supertype::Legendary)
            && gx_compile::layout::identity_of(&[&l.card]) & 0x1f == 0x1f
        {
            chief = Some(l.oracle_id.clone());
        }
    }
    let chief = chief.expect("a commander of five colours");
    println!(
        "link: mana wordings pool {} commander {} cards {}",
        every.len(),
        rows.len(),
        picked.len()
    );
    let decks = |cards: &[(String, usize)]| -> Vec<link::List> {
        (0..4)
            .map(|k| link::List {
                main: (cards.iter().skip(k).step_by(4))
                    .map(|(id, _)| (id.clone(), 1))
                    .collect(),
                commanders: vec![chief.clone()],
            })
            .collect()
    };
    let most = picked.iter().take_while(|(_, n)| *n <= ROWS).count();
    let l = link::link(p, &decks(&picked[..most])).expect("64 wordings are one game");
    assert_eq!(l.book.mana_only().len(), picked[most - 1].1);
    let all = decks(&picked);
    assert!(all.iter().all(|d| d.size() <= 100), "CR 903.5a");
    match link::link(p, &all) {
        Ok(l) => assert_eq!(l.book.mana_only().len(), rows.len()),
        Err(r) => {
            assert!(rows.len() > ROWS);
            assert_eq!(r.by_reason.keys().collect::<Vec<_>>(), [link::PROGRAM]);
            let why = &r.cards[0].1[0];
            assert!(why.contains("compile:mana subtypes"), "{why}");
        }
    }
}
