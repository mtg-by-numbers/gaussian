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
