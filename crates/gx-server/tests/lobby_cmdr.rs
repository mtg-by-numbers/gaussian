//! A Commander lobby's bot seats hold their commanders (CR 903.3): the
//! lobby lists one commander per bot deck, by seat, and `Host::create`
//! seats them; the classic lobby lists none. Skips, saying so, without the
//! card release.

gx_alloc::install!();

#[test]
fn a_commander_lobby_lists_a_commander_per_bot_deck() {
    let Some(r) = gx_server::real::commander().unwrap_or_else(|e| panic!("{e}")) else {
        println!("lobby_cmdr: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let l = gx_server::real::commander_lobby(r, None, false);
    assert_eq!(l.bot_commanders.len(), l.bot_decks.len());
    for (s, c) in l.bot_commanders.iter().enumerate() {
        assert_eq!(c.as_slice(), &[r.commanders[s]], "seat {s}");
    }
    let Some(b) = gx_server::real::program().unwrap_or_else(|e| panic!("{e}")) else {
        return;
    };
    let classic = gx_server::real::lobby(b, None, false);
    assert!(
        classic.bot_commanders.is_empty(),
        "a classic table has no commanders"
    );
}

/// `Host::create` for an all-bot Commander table seats each bot with its
/// lobby commander: every seat's own view names, for every seat, the one
/// commander the lobby listed for it (CR 903.3).
#[test]
fn an_all_bot_commander_table_shows_each_seats_commanders_in_its_view() {
    use gx_front::json::Value;
    use gx_server::host::{Caps, Host};

    let Some(r) = gx_server::real::commander().unwrap_or_else(|e| panic!("{e}")) else {
        println!("lobby_cmdr: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let mut h = Host::with_lobby(
        gx_server::real::commander_lobby(r, None, false),
        Caps::DEFAULT,
    );
    let line = r#"{"t":"create","v":2,"format":0,"seats":["fixed","fixed","fixed","fixed"]}"#;
    assert!(h.create(line).is_ok());
    let g = h.games.values_mut().next().expect("the table started");
    let s = g.session.as_mut().expect("its session");
    for seat in 0..4u8 {
        let lines = s.resync(seat);
        let v = gx_server::wire::read(lines.first().expect("a view line")).expect("view JSON");
        let rows = v
            .get("view")
            .and_then(|b| b.get("seats"))
            .and_then(Value::arr)
            .expect("seat rows");
        assert_eq!(rows.len(), 4, "seat {seat} sees four rows");
        for (row, want) in rows.iter().zip(&r.commanders) {
            let got: Vec<i64> = row
                .get("cmdrs")
                .and_then(Value::arr)
                .unwrap_or_default()
                .iter()
                .filter_map(Value::int)
                .collect();
            assert_eq!(
                got,
                [i64::from(*want)],
                "seat {seat}'s view of a commander row"
            );
        }
    }
}

/// CR 718.2: a full deck and its Attractions are taken: they do not count toward the deck's size, which one more
/// card passes.
#[test]
fn a_full_commander_deck_takes_its_attractions_too() {
    use gx_prog::card::{DeckFacts, Kinds};
    use gx_prog::table::NameId;
    use gx_server::table::{DECK_MAX, read_deck};

    let Some(r) = gx_server::real::commander().unwrap_or_else(|e| panic!("{e}")) else {
        println!("lobby_cmdr: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let mut l = gx_server::real::commander_lobby(r, None, false);
    let deck = &r.decks[0];
    assert_eq!(deck.len(), DECK_MAX - 1);
    let basic = (deck.iter().copied())
        .find(|&c| l.facts[usize::from(c)].kinds.has(Kinds::BASIC))
        .expect("a basic land in the deck");
    let name = |c: u16| l.names[usize::from(c) - 1].clone();
    let mut main: Vec<String> = deck.iter().map(|&c| name(c)).collect();
    let (chief, basic) = (name(r.commanders[0]), name(basic));
    let legality = l.facts[usize::from(r.commanders[0])].legality;
    let rides: Vec<String> = (0..15u16).map(|k| format!("Stand-in Ride {k}")).collect();
    for (k, name) in rides.iter().enumerate() {
        l.ids.insert(name.clone(), l.facts.len() as u16);
        l.facts.push(DeckFacts {
            legality,
            kinds: Kinds::ATTRACTION,
            ..DeckFacts::new(NameId(u32::MAX - k as u32))
        });
    }
    let read = |main: &[String]| {
        let mut held = std::collections::BTreeMap::<&String, u16>::new();
        main.iter().for_each(|n| *held.entry(n).or_default() += 1);
        let lines: Vec<String> = held.iter().map(|(n, k)| format!("[{n:?},{k}]")).collect();
        let v = format!(r#"{{"main":[{}],"commanders":[{chief:?}]}}"#, lines.join(","));
        read_deck(&l, 0, &gx_server::wire::read(&v).expect("deck JSON"))
    };
    main.extend(rides);
    let held = read(&main).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(held.cards.len(), DECK_MAX - 1 + 15);
    main.push(basic);
    let over = read(&main).err().unwrap_or_default();
    assert!(over.contains("101 cards, 15 Attractions and sticker sheets"), "{over}");
}
