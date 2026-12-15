//! `gxtrain/1` (`gx_log::train`): a record round-trips exactly, the cells
//! cost a byte each when small, a torn tail is counted and not refused, and
//! each refusal is by its Rust name; the `gxtrain` command's report.

gx_alloc::install!();

use gx_log::game::{End, fnv64};
use gx_log::train::{
    Cand, Decision, Ending, Header, Refused, Shape, Writer, header, inspect, read, record_digest,
};

fn shape(name: &str, width: u16, max: u16) -> Shape {
    Shape {
        name: name.into(),
        width,
        max,
    }
}

fn head() -> Header {
    let game = gx_log::game::Header {
        commit: "c0ffee".into(),
        cards: "d06a".into(),
        source: "fixed".into(),
        decks: vec![1, 2],
        arms: vec!["search".into(), "hbot".into()],
        cap: 500,
    };
    Header {
        commit: "c0ffee".into(),
        cards: "d06a".into(),
        label: "search sims=64".into(),
        record: record_digest(&game),
        encoder: "rows/2".into(),
        hash: 0xfeed,
        seats: 2,
        one: 65_536,
        blocks: vec![shape("game", 3, 1), shape("objects", 4, 5)],
        options: shape("options", 2, 8),
    }
}

/// Decision `k` of a game: `k % 5` objects, `k % 3 + 2` options, extremes in
/// the cells, and padding past the counts that is never written.
struct Owned {
    at: u64,
    rows: Vec<u16>,
    cells: Vec<i32>,
    options: Vec<i32>,
    cands: Vec<Cand>,
    value: Vec<i64>,
}

fn owned(k: u64) -> Owned {
    let objects = (k % 5) as u16;
    let mut cells = vec![999; 3 + 4 * 5];
    cells[..3].copy_from_slice(&[k as i32, -1, i32::MIN]);
    for (i, c) in cells[3..3 + 4 * usize::from(objects)]
        .iter_mut()
        .enumerate()
    {
        *c = i as i32 * 37 - 60;
    }
    if objects > 0 {
        cells[3] = i32::MAX;
    }
    let n = (k % 3 + 2) as usize;
    Owned {
        at: 3 * k + 1,
        rows: vec![1, objects],
        cells,
        options: (0..2 * n as i32).map(|i| i - 2).collect(),
        cands: (0..n.min(3) as u16)
            .map(|o| Cand {
                option: o,
                visits: u32::from(o) * 20,
                prior: 65_536 / 3,
                q: if o == 0 {
                    i64::MIN
                } else {
                    i64::from(o) * -9_000
                },
            })
            .collect(),
        value: vec![40_000, i64::MAX],
    }
}

fn decision(o: &Owned) -> Decision<'_> {
    Decision {
        at: o.at,
        turn: (o.at / 4) as u32,
        seat: (o.at % 2) as u8,
        choice: 1,
        rows: &o.rows,
        cells: &o.cells,
        options: &o.options,
        cands: &o.cands,
        value: &o.value,
    }
}

fn ending(seed: u64, end: End) -> Ending {
    Ending {
        seed,
        rotation: (seed % 2) as u8,
        end,
        turn: 11,
        place2: vec![2, 4],
        shares: vec![65_536, 0],
        left: vec![0, 9],
    }
}

/// Three games of 4, 0 and 6 samples, and where each frame starts.
fn record() -> (Vec<u8>, Vec<usize>) {
    let h = head();
    let mut b = Vec::new();
    header(&h, &mut b);
    let mut at = vec![b.len()];
    let mut w = Writer::default();
    for (seed, end, n) in [(1u64, End::Over, 4), (2, End::Capped, 0), (3, End::Over, 6)] {
        for k in 0..n {
            w.sample(&h, &decision(&owned(k))).expect("fits");
        }
        assert_eq!(w.samples(), n);
        w.finish(&h, &ending(seed, end), &mut b).expect("fits");
        at.push(b.len());
    }
    (b, at)
}

#[test]
fn a_record_round_trips() {
    let (b, _) = record();
    let r = read(&b).expect("reads");
    assert_eq!(r.header, head());
    assert_eq!((r.torn, r.digest), (0, fnv64(&b)));
    let counts: Vec<usize> = r.games.iter().map(|g| g.samples.len()).collect();
    assert_eq!(counts, [4, 0, 6]);
    for (g, (seed, end)) in r
        .games
        .iter()
        .zip([(1, End::Over), (2, End::Capped), (3, End::Over)])
    {
        assert_eq!(g.result, ending(seed, end));
        for (k, s) in g.samples.iter().enumerate() {
            let o = owned(k as u64);
            let d = decision(&o);
            assert_eq!(
                (s.at, s.turn, s.seat, s.choice),
                (d.at, d.turn, d.seat, d.choice)
            );
            assert_eq!(s.rows, o.rows);
            assert_eq!(s.block(&r.header, 0), &o.cells[..3]);
            let objects = 4 * usize::from(o.rows[1]);
            assert_eq!(s.block(&r.header, 1), &o.cells[3..3 + objects]);
            assert_eq!(s.block(&r.header, 2), &[] as &[i32]);
            assert_eq!(usize::from(s.n) * 2, o.options.len());
            assert_eq!(
                (&s.options, &s.cands, &s.value),
                (&o.options, &o.cands, &o.value)
            );
        }
    }
}

#[test]
fn small_cells_cost_a_byte_each() {
    let mut h = head();
    h.seats = 1;
    let mut b = Vec::new();
    let mut w = Writer::default();
    let rows = [1u16, 5];
    let cells: Vec<i32> = (0..23).map(|i| i - 64).collect();
    let d = Decision {
        at: 0,
        turn: 1,
        seat: 0,
        choice: 0,
        rows: &rows,
        cells: &cells,
        options: &[63, -64],
        cands: &[],
        value: &[0],
    };
    w.sample(&h, &d).expect("fits");
    let end = Ending {
        place2: vec![2],
        shares: vec![0],
        left: vec![0],
        ..ending(0, End::Over)
    };
    w.finish(&h, &end, &mut b).expect("fits");
    // Frame: length 1, game head 7, sample count 1, check 8; sample: length
    // 1, at turn seat choice 4, rows 2, 23 cells, option count 1, 2 cells,
    // candidates 1, value 1.
    assert_eq!(b.len(), 1 + 7 + 1 + 8 + 1 + 4 + 2 + 23 + 1 + 2 + 1 + 1);
}

#[test]
fn a_torn_tail_is_counted_not_refused() {
    let (b, at) = record();
    let cut = &b[..b.len() - 5];
    let r = read(cut).expect("reads");
    assert_eq!(r.games.len(), 2);
    assert_eq!(r.torn, cut.len() - at[2]);
    assert_eq!(r.digest, fnv64(&b[..at[2]]));
    assert_eq!(read(&b[..at[0] + 1]).expect("reads").torn, 1);
}

#[test]
fn each_refusal_by_name() {
    let (b, at) = record();
    let named = |b: &[u8]| format!("{:?}", read(b).expect_err("refused"));
    assert_eq!(named(b"gxtrail\x01\x00\x00\x00"), "Format");
    assert_eq!(named(b"gxtrain\x02\x00\x00\x00"), "Major(2)");
    assert_eq!(named(b"gxtrain\x01\x00\x00\x00\x05ab"), "Header");
    assert_eq!(named(&b[..9]), "Format");
    let mut bad = b.clone();
    bad[at[0] + 3] ^= 0xff;
    assert_eq!(named(&bad), "Digest(0)");
    // A frame that checks but does not parse: game 1's end byte set to 7.
    let mut bad = b.clone();
    let body = at[1] + 1..at[2] - 8;
    bad[body.start + 2] = 7;
    let check = fnv64(&bad[body.clone()]).to_le_bytes();
    bad[body.end..at[2]].copy_from_slice(&check);
    assert_eq!(named(&bad), "Frame(1)");

    let h = read(&b).expect("reads").header;
    assert_eq!(h.check("rows/2", 0xfeed, &[3, 4, 2]), Ok(()));
    let refused = |e: &str, hash, w: &[u16]| format!("{:?}", h.check(e, hash, w).expect_err("no"));
    assert_eq!(
        refused("rows/1", 0xfeed, &[3, 4, 2]),
        r#"Encoder { record: "rows/2", ours: "rows/1" }"#
    );
    assert_eq!(
        refused("rows/2", 1, &[3, 4, 2]),
        "Hash { record: 65261, ours: 1 }"
    );
    assert_eq!(refused("rows/2", 0xfeed, &[3, 5, 2]), "Shape { block: 1 }");
    assert_eq!(refused("rows/2", 0xfeed, &[3, 4]), "Shape { block: 2 }");
    assert_eq!(
        refused("rows/2", 0xfeed, &[3, 4, 2, 1]),
        "Shape { block: 3 }"
    );
}

#[test]
fn a_decision_that_does_not_fit_is_refused_by_field() {
    let h = head();
    let o = owned(2);
    let unfit = |d: Decision<'_>| {
        let mut w = Writer::default();
        w.sample(&h, &decision(&owned(0))).expect("fits");
        let e = w.sample(&h, &d).expect_err("unfit");
        assert_eq!(w.samples(), 1);
        e
    };
    let d = decision(&o);
    assert_eq!(unfit(Decision { at: 0, ..d }), Refused::Unfit("at"));
    assert_eq!(unfit(Decision { seat: 2, ..d }), Refused::Unfit("seat"));
    assert_eq!(unfit(Decision { choice: 4, ..d }), Refused::Unfit("choice"));
    assert_eq!(
        unfit(Decision { rows: &[1, 6], ..d }),
        Refused::Unfit("rows")
    );
    assert_eq!(unfit(Decision { rows: &[1], ..d }), Refused::Unfit("rows"));
    assert_eq!(
        unfit(Decision {
            cells: &o.cells[1..],
            ..d
        }),
        Refused::Unfit("cells")
    );
    assert_eq!(
        unfit(Decision {
            options: &o.options[1..],
            ..d
        }),
        Refused::Unfit("options")
    );
    assert_eq!(
        unfit(Decision {
            options: &[0; 18],
            ..d
        }),
        Refused::Unfit("options")
    );
    assert_eq!(
        unfit(Decision { value: &[0], ..d }),
        Refused::Unfit("value")
    );
    let far = [Cand {
        option: 4,
        visits: 1,
        prior: 0,
        q: 0,
    }];
    assert_eq!(
        unfit(Decision { cands: &far, ..d }),
        Refused::Unfit("cands")
    );
    let mut w = Writer::default();
    let short = Ending {
        shares: vec![1],
        ..ending(1, End::Over)
    };
    let e = w.finish(&h, &short, &mut Vec::new());
    assert_eq!(e, Err(Refused::Unfit("result")));
}

#[test]
fn inspect_prints_identity_shapes_samples_and_bytes() {
    let (b, at) = record();
    let out = inspect(&b).expect("reads");
    let h = head();
    let games = b.len() - at[0];
    let want = format!(
        "gxtrain/1.0, commit c0ffee, cards d06a, label search sims=64, record {:#018x}\n\
         encoder rows/2 0x000000000000feed, seats 2, pot 65536\n\
         block game: width 3, max 1, mean rows 1.0\n\
         block objects: width 4, max 5, mean rows 1.6\n\
         block options: width 2, max 8, mean rows 2.9\n\
         3 games (over 2, capped 1, stalled 0), 10 samples, 2.6 candidates a sample\n\
         {} bytes: header {}, games {games} ({} a sample), torn tail 0, digest {:#018x}",
        h.record,
        b.len(),
        at[0],
        games / 10,
        fnv64(&b)
    );
    assert_eq!(out, want);
    let e = inspect(&b[..8]).expect_err("short");
    assert_eq!(e, Refused::Format);
}

#[test]
fn minor_version_allows_trailing_bytes_in_header_and_game() {
    let (b, at) = record();
    // Header opens with 7-byte magic + 2-byte major + 2-byte minor = 11 bytes.
    let read_var = |src: &[u8], mut pos: usize| {
        let (mut v, mut shift) = (0usize, 0u32);
        loop {
            let byte = src[pos];
            pos += 1;
            v |= usize::from(byte & 0x7f) << shift;
            if byte < 0x80 {
                return (v, pos);
            }
            shift += 7;
        }
    };
    let push_var = |dst: &mut Vec<u8>, mut v: usize| {
        while v >= 0x80 {
            dst.push((v as u8) | 0x80);
            v >>= 7;
        }
        dst.push(v as u8);
    };
    let (h_len, h_start) = read_var(&b, 11);
    assert_eq!(h_start + h_len, at[0]);
    let mut h_body = b[h_start..at[0]].to_vec();
    // Minor 2's `sight`, then a later minor's bytes.
    h_body.extend_from_slice(&[4, b'p', b'e', b'e', b'k', 0xca, 0xfe]);

    let (g_len, g_start) = read_var(&b, at[0]);
    let g_orig = &b[g_start..g_start + g_len];
    let mut g_body = g_orig.to_vec();
    g_body.extend_from_slice(&[0xba, 0xbe]);

    // Also append trailing bytes inside the first sample frame of game 0:
    // skip seed(var), rot+end(2), turn(var), place2(2), shares(2 vars), left(2 vars), samples(var).
    let mut sp = 0usize;
    (_, sp) = read_var(g_orig, sp); // seed
    sp += 2; // rotation, end
    (_, sp) = read_var(g_orig, sp); // turn
    sp += 2; // place2 (seats == 2)
    for _ in 0..5 {
        (_, sp) = read_var(g_orig, sp); // 2 shares, 2 left, sample count
    }
    let (s0_len, s0_start) = read_var(g_orig, sp);
    let mut g_sample_ext = g_orig[..sp].to_vec();
    push_var(&mut g_sample_ext, s0_len + 3);
    g_sample_ext.extend_from_slice(&g_orig[s0_start..s0_start + s0_len]);
    // Minor 1's `random` (none), then a later minor's bytes.
    g_sample_ext.extend_from_slice(&[0x00, 0xde, 0xad]);
    g_sample_ext.extend_from_slice(&g_orig[s0_start + s0_len..]);
    g_sample_ext.extend_from_slice(&[0xba, 0xbe]);

    let build = |minor: u16, hb: &[u8], gb: &[u8]| {
        let mut out = Vec::new();
        out.extend_from_slice(&b[..9]);
        out.extend_from_slice(&minor.to_le_bytes());
        push_var(&mut out, hb.len());
        out.extend_from_slice(hb);
        push_var(&mut out, gb.len());
        out.extend_from_slice(gb);
        out.extend_from_slice(&fnv64(gb).to_le_bytes());
        out
    };

    assert_eq!(read(&build(0, &h_body, &g_body)), Err(Refused::Header));
    assert_eq!(
        read(&build(0, &b[h_start..at[0]], &g_sample_ext)),
        Err(Refused::Frame(0))
    );
    let r = read(&build(3, &h_body, &g_sample_ext)).expect("a later minor skips trailing bytes");
    assert_eq!(r.header, head());
    assert_eq!(r.games.len(), 1);
    assert_eq!(r.games[0].result.place2, vec![2, 4]);
    assert_eq!(r.games[0].samples.len(), 4);
}

#[test]
fn zero_option_sample_round_trips_and_rejects_bad_choice_or_cands() {
    let (h, o) = (head(), owned(0));
    let acting = decision(&o);
    let alt = Decision {
        seat: 1 - acting.seat, choice: 0, options: &[], cands: &[], value: &[0, 0], ..acting
    };
    let (mut b, mut w) = (Vec::new(), Writer::default());
    header(&h, &mut b);
    w.sample(&h, &acting).expect("acting fits");
    w.sample(&h, &alt).expect("zero-option view fits");
    w.finish(&h, &ending(7, End::Over), &mut b).expect("finish");
    let r = read(&b).expect("reads zero-option sample");
    let s1 = &r.games[0].samples[1];
    assert_eq!((s1.at, s1.seat, s1.n, s1.choice), (acting.at, alt.seat, 0, 0));
    assert!(s1.options.is_empty() && s1.cands.is_empty() && s1.value == [0, 0]);
    let mut w2 = Writer::default();
    assert_eq!(w2.sample(&h, &Decision { choice: 1, ..alt }), Err(Refused::Unfit("choice")));
    let bad = [Cand { option: 0, visits: 1, prior: 0, q: 0 }];
    assert_eq!(w2.sample(&h, &Decision { cands: &bad, ..alt }), Err(Refused::Unfit("cands")));
}

/// One game of `n` samples, the third marked when `marks`: its file's bytes.
fn marked_file(marks: bool, random: Option<u16>) -> Vec<u8> {
    let h = head();
    let mut b = Vec::new();
    let mut w = if marks {
        gx_log::train::header_marked(&h, &mut b);
        Writer::marking()
    } else {
        header(&h, &mut b);
        Writer::default()
    };
    for k in 0..3 {
        let o = owned(k);
        let at = if k == 2 { random } else { None };
        w.sample_marked(&h, &decision(&o), at).expect("fits");
    }
    w.finish(&h, &ending(1, End::Over), &mut b).expect("fits");
    b
}

#[test]
fn the_random_candidate_is_marked_and_read_back() {
    let r = read(&marked_file(true, Some(1))).expect("reads");
    let marks: Vec<Option<u16>> = r.games[0].samples.iter().map(|s| s.random).collect();
    assert_eq!(marks, [None, None, Some(1)]);
    assert_eq!(&marked_file(true, Some(1))[7..11], &[1, 0, 1, 0], "gxtrain/1.1");
}

#[test]
fn a_record_with_the_key_off_is_byte_for_byte_as_before() {
    let off = marked_file(false, None);
    assert_eq!(&off[7..11], &[1, 0, 0, 0], "gxtrain/1.0");
    let (plain, _) = record();
    let first = read(&off).expect("reads");
    assert!(first.games[0].samples.iter().all(|s| s.random.is_none()));
    // The same samples through `sample` give the same bytes as `sample_marked(None)`.
    let h = head();
    let (mut a, mut b) = (Writer::default(), Writer::default());
    let o = owned(0);
    a.sample(&h, &decision(&o)).expect("fits");
    b.sample_marked(&h, &decision(&o), None).expect("fits");
    let (mut x, mut y) = (Vec::new(), Vec::new());
    a.finish(&h, &ending(1, End::Over), &mut x).expect("fits");
    b.finish(&h, &ending(1, End::Over), &mut y).expect("fits");
    assert_eq!(x, y);
    assert!(!plain.is_empty());
}

#[test]
fn a_marked_sample_only_adds_its_trailing_field() {
    let (on, off) = (marked_file(true, None), marked_file(false, None));
    // Three samples, each one byte longer, and the frame's and samples' lengths.
    assert_eq!(on.len(), off.len() + 3);
}

#[test]
fn a_mark_that_does_not_fit_is_refused() {
    let h = head();
    let o = owned(0);
    let d = decision(&o);
    let far = o.cands.len() as u16;
    assert_eq!(
        Writer::marking().sample_marked(&h, &d, Some(far)),
        Err(Refused::Unfit("random"))
    );
    assert_eq!(
        Writer::default().sample_marked(&h, &d, Some(0)),
        Err(Refused::Unfit("random"))
    );
}

#[test]
fn a_sighted_header_says_how_the_search_saw_and_an_older_file_says_nothing() {
    let h = head();
    let mut sighted = Vec::new();
    gx_log::train::header_sighted(&h, "peek", &mut sighted);
    let mut w = Writer::marking();
    for k in 0..3 {
        w.sample(&h, &decision(&owned(k))).expect("fits");
    }
    w.finish(&h, &ending(1, End::Over), &mut sighted).expect("fits");
    assert_eq!(&sighted[7..11], &[1, 0, 2, 0], "gxtrain/1.2");
    assert_eq!(gx_log::train::sight(&sighted).as_deref(), Some("peek"));
    let r = read(&sighted).expect("reads");
    assert_eq!((r.header, r.games[0].samples.len()), (h, 3));
    assert!(inspect(&sighted).expect("inspects").contains("saw the cards: peek"));
    for old in [marked_file(false, None), marked_file(true, None)] {
        assert_eq!(gx_log::train::sight(&old), None);
    }
    assert_eq!(gx_log::train::sight(&sighted[..12]), None, "a cut header");
}

#[test]
fn zstd_framed_files_round_trip_transparently_and_deterministically() {
    use std::io::Write;
    let h = head();
    let mut raw = Vec::new();
    gx_log::train::header_sighted(&h, "peek", &mut raw);
    let mut w = Writer::marking();
    for k in 0..8 {
        w.sample(&h, &decision(&owned(k))).expect("fits");
    }
    w.finish(&h, &ending(7, End::Over), &mut raw).expect("fits");

    let compressed = gx_log::train::compress(&raw).expect("compress");
    assert!(gx_log::train::is_zstd(&compressed));
    assert!(!gx_log::train::is_zstd(&raw));
    assert!(compressed.len() < raw.len(), "zstd should shrink gxtrain/1");

    // Streaming ZstdWriter produces bit-for-bit identical bytes to compress().
    let mut zw = gx_log::train::ZstdWriter::new(Vec::new()).expect("zstd writer");
    zw.write_all(&raw[..17]).expect("write part 1");
    zw.write_all(&raw[17..]).expect("write part 2");
    let streamed = zw.finish().expect("finish");
    assert_eq!(streamed, compressed, "streaming zstd is deterministic");

    assert_eq!(read(&compressed), read(&raw));
    assert_eq!(gx_log::train::sight(&compressed), gx_log::train::sight(&raw));
    assert_eq!(inspect(&compressed), inspect(&raw));

    // Truncated or corrupted zstd frame is refused cleanly as Refused::Format.
    let truncated = &compressed[..compressed.len() / 2];
    assert_eq!(read(truncated), Err(Refused::Format));
    assert_eq!(gx_log::train::sight(truncated), None);
}
