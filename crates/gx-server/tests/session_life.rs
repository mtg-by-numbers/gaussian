//! `gx_server::session::Setup::life` contract (CR 103.4, 119.1, 119.1c,
//! 119.1d): `0` (and `Setup::default()`) derives each seat's starting life
//! from the format row for the seat count; a nonzero value is an explicit
//! override.

gx_alloc::install!();

use gx_prog::format::{self, FormatId};
use gx_server::session::{N, Session, Setup};
use gx_view::derive::NoProgram;

fn decks() -> Vec<Vec<u16>> {
    vec![(1..=12).collect(); N]
}

/// CR 103.4, 119.1, 119.1c, 119.1d: `Setup { life: 0, .. }` (and `Default`)
/// starts every seat at `Format::life(N)` for the chosen format row.
#[test]
fn zero_life_derives_starting_life_from_format_row() {
    assert_eq!(Setup::default().life, 0);
    for (id, want) in [
        (FormatId::Commander, 40i32),
        (FormatId::Brawl, 30),
        (FormatId::Standard, 20),
    ] {
        let row = format::format(id as u8).expect("format row exists");
        assert_eq!(i32::from(row.life(N as u8)), want);
        let setup = Setup {
            decks: decks(),
            format: id as u8,
            ..Setup::default()
        };
        assert_eq!(setup.life, 0);
        let session = Session::new(NoProgram, Vec::new(), setup).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            session.life(),
            [want; N],
            "format {} should start every seat at {want}",
            row.name
        );
    }
}

/// CR 103.4, 119.1: a nonzero `Setup.life` overrides the format row's
/// starting life for every seat.
#[test]
fn nonzero_life_overrides_format_starting_life() {
    let setup = Setup {
        decks: decks(),
        life: 7,
        format: FormatId::Commander as u8,
        ..Setup::default()
    };
    let session = Session::new(NoProgram, Vec::new(), setup).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(session.life(), [7; N]);
}
