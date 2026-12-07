//! `gxgame/1` (`gx_log::game`): a round trip, each refusal by name, and a
//! torn tail that loses only the last game.

gx_alloc::install!();

use gx_log::game::{End, Game, Header, MAJOR, Mark, Refused, frame, header, read};

fn head() -> Header {
    Header {
        commit: "abc123".into(),
        cards: "d06a".into(),
        source: "fixed".into(),
        decks: vec![1, 2, 3, u64::MAX],
        arms: vec![
            "hbot".into(),
            "random".into(),
            "random".into(),
            "random".into(),
        ],
        cap: 20_000,
    }
}

fn game(seed: u64) -> Game {
    Game {
        seed,
        rotation: (seed % 4) as u8,
        end: [End::Over, End::Capped, End::Stalled][(seed % 3) as usize],
        winners: 0b0100,
        left: 0b1011,
        place2: vec![7, 6, 2, 5],
        turn: 31,
        stall: if seed % 3 == 2 {
            "halted".into()
        } else {
            String::new()
        },
        choices: (0..300u16)
            .map(|i| i.wrapping_mul(seed as u16) % 700)
            .collect(),
        marks: (0..31u32)
            .map(|t| Mark {
                at: u64::from(t) * 9,
                turn: t + 1,
                hash: u64::from(t).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ seed,
            })
            .collect(),
        hash: seed.rotate_left(17),
    }
}

/// The header and frames of games `seeds`, and where each frame starts.
fn file(seeds: &[u64]) -> (Vec<u8>, Vec<usize>) {
    let mut b = Vec::new();
    header(&head(), &mut b);
    let mut starts = Vec::new();
    for &s in seeds {
        starts.push(b.len());
        frame(&game(s), &mut b);
    }
    (b, starts)
}

#[test]
fn round_trip() {
    let (b, _) = file(&[1, 2, 3, 1 << 40]);
    let r = read(&b).expect("reads");
    assert_eq!(r.header, head());
    assert_eq!(r.games, [1, 2, 3, 1 << 40].map(game).to_vec());
    assert_eq!(r.torn, 0);
    let (empty, _) = file(&[]);
    assert_eq!(read(&empty).expect("reads").games, Vec::new());
}

#[test]
fn a_torn_tail_loses_only_the_last_game() {
    let (b, starts) = file(&[5, 6, 7]);
    let last = starts[2];
    for cut in last + 1..b.len() {
        let r = read(&b[..cut]).expect("a torn tail is not a refusal");
        assert_eq!(r.games, vec![game(5), game(6)], "cut at {cut}");
        assert_eq!(r.torn, cut - last);
    }
    assert_eq!(read(&b[..last]).expect("reads").games.len(), 2);
}

#[test]
fn refusals_by_name() {
    let (b, starts) = file(&[1, 2]);
    assert_eq!(read(b"gxnet\0\0\0\0\0"), Err(Refused::Format));
    assert_eq!(read(b"gxga"), Err(Refused::Format));
    let mut major = b.clone();
    major[6..8].copy_from_slice(&(MAJOR + 1).to_le_bytes());
    assert_eq!(read(&major), Err(Refused::Major(MAJOR + 1)));
    assert_eq!(read(&b[..12]), Err(Refused::Header));
    let mut flipped = b.clone();
    flipped[starts[1] + 4] ^= 0x10;
    assert_eq!(read(&flipped), Err(Refused::Frame(1)));
    let h = head();
    assert_eq!(h.check("abc123", "d06a", &h.decks), Ok(()));
    assert_eq!(
        h.check("abc124", "d06a", &h.decks),
        Err(Refused::Commit {
            record: "abc123".into(),
            ours: "abc124".into()
        })
    );
    assert!(matches!(
        h.check("abc123", "ffff", &h.decks),
        Err(Refused::Cards { .. })
    ));
    let mut decks = h.decks.clone();
    decks[2] ^= 1;
    assert_eq!(
        h.check("abc123", "d06a", &decks),
        Err(Refused::Deck { seat: 2 })
    );
}

#[test]
fn minor_version_allows_trailing_bytes_in_header_and_game() {
    use gx_log::game::fnv64;
    let (b, starts) = file(&[42]);
    // Header body is at b[10..starts[0]] preceded by a 1-byte varint len (< 128).
    let h_len = usize::from(b[10]);
    assert_eq!(11 + h_len, starts[0]);
    let mut h_body = b[11..starts[0]].to_vec();
    h_body.extend_from_slice(&[0xde, 0xad]);

    // Game frame starts at starts[0]; decode varint len.
    let mut at = starts[0];
    let mut g_len = 0usize;
    let mut shift = 0u32;
    loop {
        let byte = b[at];
        at += 1;
        g_len |= usize::from(byte & 0x7f) << shift;
        if byte < 0x80 {
            break;
        }
        shift += 7;
    }
    let mut g_body = b[at..at + g_len].to_vec();
    g_body.extend_from_slice(&[0xbe, 0xef]);

    let build = |minor: u16| {
        let mut out = Vec::new();
        out.extend_from_slice(&b[..8]);
        out.extend_from_slice(&minor.to_le_bytes());
        let push_var = |dst: &mut Vec<u8>, mut v: usize| {
            while v >= 0x80 {
                dst.push((v as u8) | 0x80);
                v >>= 7;
            }
            dst.push(v as u8);
        };
        push_var(&mut out, h_body.len());
        out.extend_from_slice(&h_body);
        push_var(&mut out, g_body.len());
        out.extend_from_slice(&g_body);
        out.extend_from_slice(&fnv64(&g_body).to_le_bytes());
        out
    };

    assert_eq!(read(&build(0)), Err(Refused::Header));
    let r = read(&build(1)).expect("minor > 0 skips trailing bytes");
    assert_eq!(r.header, head());
    assert_eq!(r.games, vec![game(42)]);
}
