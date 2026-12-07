//! The `gxgame` command (`gx_log::game::inspect`): a tiny record's identity,
//! games by end, decisions and bytes a game; a torn tail; each refusal by
//! its Rust name.

gx_alloc::install!();

use gx_log::game::{End, Game, Header, Mark, Refused, frame, header, inspect};

/// The record and where each frame starts (the header's length first).
fn record() -> (Vec<u8>, Vec<usize>) {
    let h = Header {
        commit: "c0ffee".into(),
        cards: "d06a".into(),
        source: "fixed".into(),
        decks: vec![1, 0xabc],
        arms: vec!["hbot".into(), "random".into()],
        cap: 500,
    };
    let mut b = Vec::new();
    header(&h, &mut b);
    let mut at = vec![b.len()];
    for (seed, end) in [(1u64, End::Over), (2, End::Capped), (3, End::Over)] {
        let g = Game {
            seed,
            rotation: (seed % 2) as u8,
            end,
            winners: 1,
            left: 2,
            place2: vec![2, 4],
            turn: 9,
            stall: String::new(),
            choices: (0..seed as u16 * 10).collect(),
            marks: vec![Mark {
                at: 3,
                turn: 2,
                hash: seed,
            }],
            hash: 7,
        };
        frame(&g, &mut b);
        at.push(b.len());
    }
    (b, at)
}

#[test]
fn inspect_prints_identity_games_and_bytes_a_game() {
    let (b, at) = record();
    let head = at[0];
    let out = inspect(&b).expect("reads");
    let games = b.len() - head;
    let want = format!(
        "gxgame/1.0, commit c0ffee, cards d06a, source fixed, cap 500\n\
         seat 0: arm hbot, deck 0x0000000000000001\n\
         seat 1: arm random, deck 0x0000000000000abc\n\
         3 games (over 2, capped 1, stalled 0), 60 decisions, 3 turn hashes\n\
         {} bytes: header {head}, games {games} ({} a game), torn tail 0",
        b.len(),
        games / 3
    );
    assert_eq!(out, want);
}

#[test]
fn a_torn_tail_is_counted_not_refused() {
    let (b, at) = record();
    let cut = &b[..b.len() - 5];
    let out = inspect(cut).expect("reads");
    assert!(
        out.contains("2 games (over 1, capped 1, stalled 0), 30 decisions"),
        "{out}"
    );
    assert!(
        out.ends_with(&format!("torn tail {}", cut.len() - at[2])),
        "{out}"
    );
}

#[test]
fn each_refusal_by_name() {
    let (b, at) = record();
    let head = at[0];
    let named = |b: &[u8]| format!("{:?}", inspect(b).expect_err("refused"));
    assert_eq!(named(b"gxgamf\x01\x00\x00\x00"), "Format");
    assert_eq!(named(b"gxgame\x02\x00\x00\x00"), "Major(2)");
    assert_eq!(named(b"gxgame\x01\x00\x00\x00\x05ab"), "Header");
    let mut bad = b.clone();
    bad[head + 3] ^= 0xff;
    assert_eq!(named(&bad), "Frame(0)");
    assert_eq!(inspect(&b[..9]).expect_err("short"), Refused::Format);
}
