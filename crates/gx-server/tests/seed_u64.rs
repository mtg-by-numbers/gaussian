//! A deal seed is a `u64` (issue 719): `create` takes any seed from 0 to
//! 2^64 - 1, refuses a negative or fractional one naming the seed, and the
//! setup writes and reads the seed unsigned.

gx_alloc::install!();

use gx_server::session::Setup;
use gx_server::table::read_create;
use gx_server::wire;

fn create(seed: &str) -> Result<gx_server::table::Create, String> {
    let line = format!(
        r#"{{"t":"create","v":1,"format":0,"seats":["fixed","fixed","fixed","fixed"],"deal":{{"seed":{seed},"toss":0,"libraries":[[],[],[],[]]}}}}"#
    );
    read_create(&wire::read(&line)?)
}

#[test]
fn a_seed_from_zero_to_u64_max_is_read_whole() {
    for (text, want) in [
        ("0", 0),
        ("7", 7),
        ("9223372036854775807", i64::MAX as u64),
        ("9223372036854775808", 1 << 63),
        ("18446744073709551615", u64::MAX),
    ] {
        let c = create(text).unwrap_or_else(|e| panic!("{text}: {e}"));
        assert_eq!(c.deal.map(|d| d.seed), Some(want), "{text}");
    }
}

#[test]
fn a_negative_or_fractional_seed_is_refused_naming_the_seed() {
    for text in ["-1", "1.5", "18446744073709551616", "\"7\""] {
        let e = create(text).expect_err(text);
        assert!(e.contains("seed") && !e.contains("no seed"), "{text}: {e}");
    }
    let line = r#"{"t":"create","v":1,"format":0,"seats":["fixed","fixed","fixed","fixed"],"deal":{"toss":0,"libraries":[[],[],[],[]]}}"#;
    let e = read_create(&wire::read(line).expect("json")).expect_err("absent");
    assert!(e.contains("no seed"), "{e}");
}

#[test]
fn the_setup_seed_round_trips_unsigned() {
    for seed in [0u64, 7, 1 << 63, u64::MAX] {
        let mut o = gx_server::json::Out::new();
        o.obj();
        let s = Setup {
            seed,
            ..Setup::default()
        };
        wire::write_setup(&mut o, &s);
        o.end_obj();
        let text = o.finish();
        assert!(text.contains(&format!(r#""seed":{seed},"#)), "{text}");
        let v = wire::read(&text).expect("json");
        let back =
            wire::read_setup(v.get("setup").expect("setup")).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(back.seed, seed);
    }
    // A record an older writer made holds the same bits as a negative integer.
    let v = wire::read(
        r#"{"seed":-1,"life":40,"format":0,"decks":[[],[],[],[]],"commanders":[[],[],[],[]]}"#,
    )
    .expect("json");
    assert_eq!(wire::read_setup(&v).map(|s| s.seed), Ok(u64::MAX));
}
