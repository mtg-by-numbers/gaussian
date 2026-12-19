//! #6238: the seed list names game numbers. `xengine` deals game number `n`,
//! and seeds its seats, from `game_seed(NUMBERED, n)` (`docs/seeding.md`),
//! never `n`; the start line carries that game seed for the followers and the
//! digest keeps the number.

use std::collections::BTreeSet;

use gx_bench::transition::n4::{Dv, St};
use gx_oracle::canon::{FNV1A_OFFSET, StartGame};
use gx_policy::seed::{NUMBERED, game_seed, seat_seed};
use gx_prog::format::FormatId;
use gx_state::scratch::n4::Scratch;

use crate::canon_state::SeatDeck;
use crate::out::RunLog;
use crate::self_check::StandInBook;
use crate::{RunBuffers, RunTotals, parse, run_one_game};

/// The default seed list of `--games 4`: `1..=4`.
const NUMBERS: [u64; 4] = [1, 2, 3, 4];

/// Plays `NUMBERS` through `run_one_game` as `xengine --seats 2 --policy
/// <policy>` does; returns the start lines and the digest.
fn play(policy: &str) -> (Vec<StartGame>, String) {
    let argv = ["--seats", "2", "--policy", policy].map(String::from);
    let a = parse(&argv).expect("args");
    let book = StandInBook::new();
    let d0: Vec<u16> = vec![1, 2, 4, 1, 2, 1, 4, 2, 2, 1, 4, 1, 2, 1, 4, 2, 1, 2, 1, 4];
    let d1: Vec<u16> = vec![4, 2, 1, 2, 1, 4, 1, 1, 2, 4, 2, 1, 1, 2, 4, 1, 2, 2, 1, 4];
    let seats = [
        SeatDeck {
            file_name: "a.txt",
            main: &d0,
            commanders: &[],
            expanded: &d0,
        },
        SeatDeck {
            file_name: "b.txt",
            main: &d1,
            commanders: &[],
            expanded: &d1,
        },
    ];
    let (mut g, mut d, mut x) = (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    );
    let (mut digest, mut start_buf) = (String::new(), String::new());
    let (mut trace_body, mut offer_body) = (String::new(), String::new());
    let mut ls_run = RunLog::new(NUMBERS.len() as u64);
    let mut fold = FNV1A_OFFSET;
    let mut tot = RunTotals::default();
    let mut buf = RunBuffers {
        script: None,
        ls: None,
        lslog: false,
        tot: &mut tot,
        fold: &mut fold,
        digest: &mut digest,
        start_buf: &mut start_buf,
        trace_body: &mut trace_body,
        offer_body: &mut offer_body,
        ls_run: &mut ls_run,
        kinds: None,
    };
    for (i, &n) in NUMBERS.iter().enumerate() {
        let meta = (i as u32, n, 20, FormatId::Legacy as u8);
        run_one_game(
            &a,
            (&mut g, &mut d, &mut x),
            &book,
            None,
            meta,
            &seats,
            &mut buf,
        )
        .unwrap_or_else(|e| panic!("{policy} game {n}: {e}"));
    }
    let starts = start_buf
        .lines()
        .map(|l| StartGame::parse(l).expect("start line"))
        .collect();
    (starts, digest)
}

#[test]
fn a_listed_number_is_dealt_from_its_hash_and_no_two_seats_share_a_stream() {
    for policy in ["canon-random", "random"] {
        let (starts, digest) = play(policy);
        let dealt: Vec<u64> = starts.iter().map(|s| s.seed).collect();
        let want: Vec<u64> = NUMBERS.iter().map(|&n| game_seed(NUMBERED, n)).collect();
        assert_eq!(dealt, want, "{policy}: the start lines' game seeds");
        let named: Vec<u64> = digest
            .lines()
            .map(|l| l.split('\t').next().and_then(|c| c.parse().ok()))
            .collect::<Option<_>>()
            .expect("digest numbers");
        assert_eq!(named, NUMBERS, "{policy}: the digest names the number");
        let streams: BTreeSet<u64> = dealt
            .iter()
            .flat_map(|&g| (0..2u8).map(move |s| seat_seed(g, s)))
            .collect();
        assert_eq!(streams.len(), 2 * NUMBERS.len(), "{policy}: seat streams");
    }
}
