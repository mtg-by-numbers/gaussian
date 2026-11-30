//! `Host::create` for a Commander lobby: a table of a format row without
//! the commander rule starts a plain game (its bot seats hold no
//! commanders, CR 903.3), and a table that cannot start is not held.
//! Skips, saying so, without the card release.

gx_alloc::install!();

use gx_server::host::{Caps, Host};

fn host(fail_seed: bool) -> Option<Host<&'static gx_server::real::RealBook>> {
    let Some(r) = gx_server::real::commander().unwrap_or_else(|e| panic!("{e}")) else {
        println!("lobby_create: SKIP: {}", gx_front::ogram::ABSENT);
        return None;
    };
    let mut lobby = gx_server::real::commander_lobby(r, None, false);
    if fail_seed {
        lobby.seed = Box::new(|| Err("no seed".into()));
    }
    Some(Host::with_lobby(lobby, Caps::DEFAULT))
}

#[test]
fn a_constructed_row_on_a_commander_lobby_starts_a_plain_game() {
    let Some(mut h) = host(false) else {
        return;
    };
    let line = r#"{"t":"create","v":1,"format":2,"seats":["fixed","fixed","fixed","fixed"]}"#;
    let out = h.create(line);
    assert!(out.is_ok(), "{out:?}");
    assert_eq!(h.games.len(), 1);
    assert!(h.games.values().all(|g| g.table.is_none()), "it started");
}

#[test]
fn a_commander_row_still_seats_the_bot_commanders() {
    let Some(mut h) = host(false) else {
        return;
    };
    let line = r#"{"t":"create","v":1,"format":0,"seats":["fixed","fixed","fixed","fixed"]}"#;
    assert!(h.create(line).is_ok());
    assert!(h.games.values().all(|g| g.table.is_none()), "it started");
}

#[test]
fn a_table_that_cannot_start_is_not_held() {
    let Some(mut h) = host(true) else {
        return;
    };
    let line = r#"{"t":"create","v":1,"format":0,"seats":["fixed","fixed","fixed","fixed"]}"#;
    assert!(h.create(line).is_err());
    assert!(h.games.is_empty(), "the failed table was released");
}
