//! `gxsearch/1` (`gx_log::train::search`): streaming writer, standalone offline
//! reader/iterator, round-trip equality, truncation, corruption, and validation.

gx_alloc::install!();

use std::io::{self, Read};

use gx_log::game::{self, End, fnv64};
use gx_log::train::search::*;

fn samples() -> (DecisionRecord, DecisionRecord, GameOutcome) {
    let g = game::Game {
        seed: 42,
        rotation: 1,
        end: End::Over,
        winners: 5,
        left: 10,
        place2: vec![3, 6, 3, 8],
        turn: 12,
        stall: String::new(),
        choices: vec![0, 2],
        marks: Vec::new(),
        hash: 0xfeed,
    };
    let h0 = DecisionHeader {
        game_id: 7,
        decision_ordinal: 0,
        seat: 2,
        turn: 4,
        step: 5,
        decision_kind: 1,
        topic: 0xab_cd01,
        chosen_idx: 1,
    };
    let stats = SearchStats {
        sims: 128,
        root_value_q15: [i16::MIN, -1234, 16384, i16::MAX, 0, 0, 0, 0],
        cand_stats: [
            (10, i32::MIN, 1000),
            (98, 24_576, u16::MAX),
            (20, i32::MAX, 0),
        ]
        .map(|(visits, q_value, prior)| CandStat {
            visits,
            q_value,
            prior,
        })
        .into(),
    };
    let d0 = DecisionRecord {
        header: h0,
        candidates: vec![1, 0xdead_beef, u32::MAX],
        stats,
    };
    let mut d1 = DecisionRecord::default();
    (d1.header.game_id, d1.header.decision_ordinal) = (7, 1);
    let end = GameOutcome {
        game_id: 7,
        seats: 4,
        outcome_mask: 5,
        turns: 12,
        decisions: 2,
        seed: 42,
        replay_digest: game_replay_digest(&g),
    };
    (d0, d1, end)
}

fn stream() -> (Vec<u8>, [usize; 3], Vec<Record>) {
    let (d0, d1, end) = samples();
    let (mut buf, h, c, s) = (Vec::new(), &d0.header, &d0.candidates, &d0.stats);
    let mut w = Writer::new(&mut buf).expect("open");
    let v = s.root_value_q15;
    w.write_decision(h, c, s.sims, v, &s.cand_stats).unwrap();
    w.write_decision(&d1.header, &[], 0, [0; 8], &[]).unwrap();
    w.write_game_outcome(&end).unwrap();
    w.flush().unwrap();
    assert_eq!(w.records_written(), 3);
    let flen = |at: usize| u32::from_le_bytes(buf[at..at + 4].try_into().unwrap()) as usize;
    let f0 = 16 + flen(12) + 8;
    let f1 = f0 + 4 + flen(f0) + 8;
    let want = vec![
        Record::Decision(d0),
        Record::Decision(d1),
        Record::GameEnd(end),
    ];
    (buf, [12, f0, f1], want)
}

struct Chunked<'a>(&'a [u8], usize, usize);
impl Read for Chunked<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.2 += 1;
        if self.2.is_multiple_of(5) {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "eintr"));
        }
        let n = (self.0.len() - self.1).min(buf.len()).min(1 + self.2 % 3);
        buf[..n].copy_from_slice(&self.0[self.1..self.1 + n]);
        self.1 += n;
        Ok(n)
    }
}

#[test]
fn round_trip_and_streaming_reader() {
    let (bytes, _, want) = stream();
    assert_eq!(read(&bytes), Ok(want.clone()));
    let mut r = Reader::new(Chunked(&bytes, 0, 0)).expect("opens");
    let got: Vec<Record> = (&mut r).collect::<Result<_, _>>().expect("iterates");
    assert_eq!(got, want);
    assert_eq!((r.minor(), r.records_read(), r.next()), (0, 3, None));
}

#[test]
fn truncation_corruption_version_and_minor_compat() {
    use Refused::*;
    let (bytes, off, want) = stream();
    for cut in 0..12 {
        assert_eq!(read(&bytes[..cut]), Err(Format));
    }
    assert_eq!(read(&bytes[..12]), Ok(Vec::new()));
    for cut in off[1] + 1..off[2] {
        let mut r = Reader::new(&bytes[..cut]).expect("open");
        assert_eq!(r.next(), Some(Ok(want[0].clone())));
        assert_eq!((r.next(), r.next()), (Some(Err(Truncated(1))), None));
    }
    assert_eq!(read(b"gxsearcX\x01\x00\x00\x00"), Err(Format));
    let mut bad = bytes.clone();
    bad[8..10].copy_from_slice(&(MAJOR + 1).to_le_bytes());
    assert_eq!(read(&bad), Err(Major(MAJOR + 1)));
    for (at, mask, idx) in [(off[0] + 5, 0x80, 0), (bytes.len() - 1, 1, 2)] {
        let mut x = bytes.clone();
        x[at] ^= mask;
        assert_eq!(read(&x), Err(Digest(idx)));
    }
    let frame = |minor: u16, body: &[u8]| {
        let mut out = [MAGIC.as_slice(), &MAJOR.to_le_bytes(), &minor.to_le_bytes()].concat();
        out.extend((body.len() as u32).to_le_bytes());
        out.extend(body);
        out.extend(fnv64(body).to_le_bytes());
        out
    };
    assert_eq!(read(&frame(0, &[99, 1, 2, 3])), Err(Frame(0)));
    let mut f0 = bytes[16..off[1] - 8].to_vec();
    f0.extend([0xbe, 0xef]);
    assert_eq!(read(&frame(0, &f0)), Err(Frame(0)));
    assert_eq!(read(&frame(1, &f0)), Ok(vec![want[0].clone()]));
}

#[test]
fn writer_rejects_unfit_inputs_without_corrupting_stream() {
    let (d0, _, end) = samples();
    let mut w = Writer::new(Vec::new()).expect("open");
    let (c, st) = (d0.candidates.as_slice(), d0.stats.cand_stats.as_slice());
    for (seat, idx, cs, ss, f) in [
        (8, 1, c, st, "seat"),
        (2, 1, c, &st[..1], "cand_stats"),
        (2, 3, c, st, "chosen_idx"),
        (0, 1, &[][..], &[][..], "chosen_idx"),
    ] {
        let mut h = d0.header;
        (h.seat, h.chosen_idx) = (seat, idx);
        let res = w.write_decision(&h, cs, 0, [0; 8], ss);
        assert_eq!(res, Err(Refused::Unfit(f)));
    }
    for (seats, mask, f) in [(0, 0, "seats"), (9, 0, "seats"), (4, 0x10, "outcome_mask")] {
        let mut o = end;
        (o.seats, o.outcome_mask) = (seats, mask);
        assert_eq!(w.write_game_outcome(&o), Err(Refused::Unfit(f)));
    }
    assert_eq!(w.records_written(), 0);
    w.write_game_outcome(&end).expect("valid");
    assert_eq!(read(&w.into_inner()), Ok(vec![Record::GameEnd(end)]));
}
