//! The seeding contract against `golden/seed.tsv`, a plain data file the Go
//! side reads: every row is recomputed here.

gx_alloc::install!();

use gx_policy::seed::{self, child, decision_seed, seat_seed, splitmix64, stream, tag};
use gx_policy::{Ctx, draw};

const GOLDEN: &str = include_str!("../golden/seed.tsv");

fn u(s: &str) -> u64 {
    let h = s
        .strip_prefix("0x")
        .unwrap_or_else(|| panic!("{s}: a 0x u64"));
    assert_eq!(h.len(), 16, "{s}: 16 hex digits");
    u64::from_str_radix(h, 16).expect("hex")
}

fn rows() -> Vec<Vec<&'static str>> {
    GOLDEN
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .map(|l| l.split_whitespace().collect())
        .collect()
}

#[test]
fn golden_vectors_hold() {
    let (mut decisions, mut seats, mut ordinals) = (0, [false; 4], Vec::new());
    for r in rows() {
        match r.as_slice() {
            ["tag", name, v] => {
                let want = tag::ALL
                    .iter()
                    .find(|(n, _)| n == name)
                    .expect("a listed tag");
                assert_eq!(want.1, u(v), "tag {name}");
            }
            ["decision", g, s, o, ss, ds] => {
                let (g, o, seat) = (u(g), u(o), s.parse::<u8>().expect("seat"));
                assert_eq!(seat_seed(g, seat), u(ss), "seat seed {r:?}");
                assert_eq!(decision_seed(g, seat, o), u(ds), "decision seed {r:?}");
                // The definition, spelled out.
                assert_eq!(u(ds), splitmix64(u(ss) ^ splitmix64(o)));
                decisions += 1;
                seats[usize::from(seat)] = true;
                ordinals.push(o);
            }
            ["child", p, t, out] => assert_eq!(child(u(p), u(t)), u(out), "{r:?}"),
            ["stream", p, t, j, out] => assert_eq!(stream(u(p), u(t), u(j)), u(out), "{r:?}"),
            ["draw", g, s, o, salt, bound, out] => {
                let cx = Ctx {
                    seed: u(g),
                    seat: s.parse().expect("seat"),
                    ordinal: u32::try_from(u(o)).expect("a u32 ordinal"),
                    turn: 0,
                };
                let want = u64::from_str_radix(out.trim_start_matches("0x"), 16).expect("hex");
                let got = draw(&cx, u(salt), bound.parse().expect("bound"));
                assert_eq!(u64::from(got), want, "{r:?}");
            }
            other => panic!("unknown row {other:?}"),
        }
    }
    assert!(decisions >= 16, "at least 16 decision vectors: {decisions}");
    assert!(seats.iter().all(|&s| s), "seats 0..3");
    for o in [0, 1, 1 << 32, u64::MAX] {
        assert!(ordinals.contains(&o), "ordinal {o:#x}");
    }
}

#[test]
fn every_tag_is_in_the_file_and_no_two_share_a_value() {
    let listed: Vec<&str> = rows()
        .iter()
        .filter(|r| r[0] == "tag")
        .map(|r| r[1])
        .collect();
    for (name, v) in tag::ALL {
        assert!(listed.contains(&name), "{name} is in the data file");
        assert_eq!(
            tag::ALL.iter().filter(|(_, x)| *x == v).count(),
            1,
            "{name} is unique"
        );
    }
    assert_eq!(listed.len(), tag::ALL.len());
}

#[test]
fn the_primitives_are_the_stated_functions() {
    // SplitMix64's first output from state 0 (a published value).
    assert_eq!(splitmix64(0), 0xe220_a839_7b1d_cdaf);
    assert_eq!(seed::GOLDEN, 0x9e37_79b9_7f4a_7c15);
    assert_eq!(seat_seed(0xf0, 0), 0xf1);
    assert_eq!(seat_seed(0xf0, 3), 0xf4);
    // Streams of one family and domains of one parent never meet.
    let p = 0x1234;
    assert_ne!(stream(p, tag::SIMULATION, 0), stream(p, tag::SIMULATION, 1));
    assert_ne!(stream(p, tag::SIMULATION, 0), stream(p, tag::REDEAL, 0));
    assert_ne!(child(p, tag::CHANCE), child(p, tag::TIEBREAK));
}

#[test]
fn a_numbered_game_is_seeded_by_the_hash_of_its_number() {
    use gx_policy::seed::{NUMBERED, game_seed};
    assert_eq!(NUMBERED, 0);
    assert_eq!(game_seed(NUMBERED, 0), 0xe220_a839_7b1d_cdaf);
    assert_eq!(game_seed(NUMBERED, 1), 0x910a_2dec_8902_5cc1);
    assert_eq!(game_seed(NUMBERED, 7), 0x63cb_e1e4_5932_0dd7);
    assert_eq!(game_seed(5, 2), splitmix64(5 ^ 2), "base XOR number, hashed");
    // Games 0..256 of the series, four seats each: no two share a stream.
    let mut streams: Vec<u64> = (0..256u64)
        .flat_map(|n| (0..4u8).map(move |s| seat_seed(game_seed(NUMBERED, n), s)))
        .collect();
    streams.sort_unstable();
    streams.dedup();
    assert_eq!(streams.len(), 256 * 4);
}
