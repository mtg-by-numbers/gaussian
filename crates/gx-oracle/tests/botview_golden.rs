//! Golden-vector and contract tests for the bot view (`gx_oracle::canon::BotView`).
//!
//! Setting `GX_WRITE_GOLDEN=1` rewrites `tools/xengine/parity/golden/botview.tsv`.
//! Changing it is an owner-visible contract change: the Go copy and `parity.py`
//! read the same file.

gx_alloc::install!();

#[allow(dead_code)]
#[path = "canon_golden/proj_cases.rs"]
mod proj_cases;

#[path = "botview_golden/cases.rs"]
mod cases;

use std::path::Path;

use gx_oracle::canon::{
    FactsParseError, FactsRow, ROLLING_INIT, StartGame, created_ref, dealt_index, dealt_ref,
    fnv1a64, rolling, seat_ref,
};
use gx_oracle::trace::{
    BotViewRec, Record, ViewBytesRec, is_digest_line, parse_hex_bytes_into, parse_hex64, parse_line,
};

const BOTVIEW_GOLDEN: &str = include_str!("../../../tools/xengine/parity/golden/botview.tsv");

const V1_HEX: &str = "0300030000040028000000000005005a00000400000000000000000028000000000005005a00000400000000000000000028000000000005005a00000400000000000000000028000000000005005a000004000000000000000000000000000000000000000100000300110002021300044014000001000000000000";
const V2_HEX: &str = "0300030000040028000000000005005a00000400000000000000000028000000000005005a00000400000000000000000028000000000005005a00000400000000000000000028000000000005005a000004000000000000000000000000000100100000000000010000030011000202120006201300044001001000040200000000";
const V3_HEX: &str = "0600060100040028000000000005005a00000400000000000000000028000000000005005a00000400000000000000000028000000000005005a00000400000000000000000028000000000005005a0000040000000000000000000000000000000300140000000000000000000000ffff150000000000000000000000ffff960001010000000000000000ffff000001000000000000030003000300020000ffff03000300020000ffff020002000200010000010014009600";

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn maybe_write_golden(rel: &str, content: &str) -> bool {
    if std::env::var_os("GX_WRITE_GOLDEN").as_deref() == Some(std::ffi::OsStr::new("1")) {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tools/xengine/parity/golden")
            .join(rel);
        std::fs::write(&path, content).expect("write golden file");
        true
    } else {
        false
    }
}

#[test]
fn botview_golden_vectors() {
    let generated = cases::format_botview_tsv();
    if maybe_write_golden("botview.tsv", &generated) {
        return;
    }
    assert_eq!(
        generated, BOTVIEW_GOLDEN,
        "botview.tsv drifted (set GX_WRITE_GOLDEN=1 for an intentional contract change)"
    );
    let mut rows = 0usize;
    for line in BOTVIEW_GOLDEN
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(cols.len(), 4, "botview.tsv column count: {}", cols[0]);
        let mut buf = [0u8; 4096];
        let n = parse_hex_bytes_into(cols[2], &mut buf).expect("view hex");
        let want = parse_hex64(cols[3]).expect("hash");
        assert_eq!(fnv1a64(&buf[..n]), want, "row {rows} fnv1a64 mismatch");
        rows += 1;
    }
    assert!(rows >= 12, "expected >= 12 botview rows, got {rows}");
    assert_eq!(rows, cases::cases().len());
}

#[test]
fn worked_vectors_by_value() {
    let want = [
        ("hand-only", 124, "a2ee2988d040694c", V1_HEX),
        ("castable-commander", 130, "14078e887a2abee3", V2_HEX),
        ("perm-and-declared", 185, "faa6b1eb93970ee0", V3_HEX),
    ];
    let all = cases::cases();
    for (name, len, hash, hex_str) in want {
        let (_, v) = all.iter().find(|(n, _)| *n == name).expect("case");
        let (bytes, h) = v.encode();
        assert_eq!(bytes.len(), len, "{name} length");
        assert_eq!(hex(&bytes), hex_str, "{name} bytes");
        assert_eq!(format!("{h:016x}"), hash, "{name} hash");
        assert_eq!(fnv1a64(&bytes), h, "{name} fnv1a64 of bytes");
    }
}

#[test]
fn bytes_into_short_buffer_returns_zero() {
    let all = cases::cases();
    let (_, v) = &all[0];
    let (bytes, _) = v.encode();
    let seat_refs = v.proj.seat_refs();
    let view = gx_oracle::canon::BotView {
        projection: v.proj.projection(&seat_refs),
        seat: v.seat,
        mulligans: v.mulligans,
        hand: &v.hand,
        castable: &v.castable,
        perm: &v.perm,
        declared: &v.declared,
    };
    assert_eq!(view.byte_len(), bytes.len());
    let mut short = vec![0xAAu8; bytes.len() - 1];
    assert_eq!(view.bytes(&mut short), 0);
    assert!(short.iter().all(|&b| b == 0xAA), "short buffer untouched");
    let mut exact = vec![0u8; bytes.len()];
    assert_eq!(view.bytes(&mut exact), bytes.len());
    assert_eq!(exact, bytes);
    assert_eq!(view.bytes(&mut []), 0);
}

#[test]
fn facts_row_parse_accepts() {
    assert_eq!(FactsRow::parse(""), Ok(None));
    assert_eq!(FactsRow::parse("\n"), Ok(None));
    assert_eq!(FactsRow::parse("   "), Ok(None));
    assert_eq!(FactsRow::parse("# facts/1 deck list"), Ok(None));
    let row = FactsRow::parse("deck_a.txt\t12\t4\t02\n").unwrap().unwrap();
    assert_eq!(
        (row.deck, row.index, row.mana_value, row.types),
        ("deck_a.txt", 12, 4, 0x02)
    );
    let row = FactsRow::parse("d\t65535\t255\tff\r\n").unwrap().unwrap();
    assert_eq!(
        (row.deck, row.index, row.mana_value, row.types),
        ("d", 65535, 255, 0xff)
    );
    let row = FactsRow::parse("d\t0\t0\ta0").unwrap().unwrap();
    assert_eq!((row.index, row.mana_value, row.types), (0, 0, 0xa0));
}

#[test]
fn facts_row_parse_rejects() {
    use FactsParseError::*;
    let cases = [
        ("d\t1\t2", MissingColumn),
        ("d", MissingColumn),
        ("d\t1\t2\t01\textra", ExtraColumn),
        ("\t1\t2\t01", EmptyDeck),
        ("d\t65536\t2\t01", BadIndex),
        ("d\t-1\t2\t01", BadIndex),
        ("d\t+1\t2\t01", BadIndex),
        ("d\tx\t2\t01", BadIndex),
        ("d\t\t2\t01", BadIndex),
        ("d\t99999999999999999999\t2\t01", BadIndex),
        ("d\t1\t256\t01", BadManaValue),
        ("d\t1\tx\t01", BadManaValue),
        ("d\t1\t2\tFF", BadTypes),
        ("d\t1\t2\t0g", BadTypes),
        ("d\t1\t2\t1", BadTypes),
        ("d\t1\t2\t001", BadTypes),
        ("d\t1\t2\t", BadTypes),
        ("d\t1\t2\t\u{e9}", BadTypes),
    ];
    for (line, err) in cases {
        assert_eq!(FactsRow::parse(line), Err(err), "line {line:?}");
    }
}

#[test]
fn dealt_index_on_start_fixture() {
    let line = r#"{"schema":1,"game":7,"seed":123456789,"first":2,"life":40,"seats":[{"deck":"deck_a.txt","commanders":[0],"hand":[1,2,3],"library":[4,5]},{"deck":"deck_b.txt","library":[9,8],"hand":[7],"commanders":[6]}]}"#;
    let g = StartGame::parse(line).expect("parse start line");
    assert_eq!(dealt_index(&g, dealt_ref(0, 0)), Some((0, 0)));
    assert_eq!(dealt_index(&g, dealt_ref(0, 2)), Some((0, 2)));
    assert_eq!(dealt_index(&g, dealt_ref(0, 5)), Some((0, 5)));
    assert_eq!(dealt_index(&g, dealt_ref(1, 0)), Some((1, 6)));
    assert_eq!(dealt_index(&g, dealt_ref(1, 3)), Some((1, 8)));
    // Past the seat's deal, an unused seat, and non-dealt refs.
    assert_eq!(dealt_index(&g, dealt_ref(0, 6)), None);
    assert_eq!(dealt_index(&g, dealt_ref(2, 0)), None);
    assert_eq!(dealt_index(&g, dealt_ref(7, 127)), None);
    assert_eq!(dealt_index(&g, created_ref(0)), None);
    assert_eq!(dealt_index(&g, seat_ref(0)), None);
    assert_eq!(dealt_index(&g, u16::MAX), None);
}

#[test]
fn bot_view_records_do_not_change_rolling_hash() {
    let b = BotViewRec {
        game: 0,
        k: 1,
        view_hash: 0xa2ee_2988_d040_694c,
    };
    let mut b_line = String::new();
    b.write(&mut b_line).unwrap();
    assert_eq!(b_line, "B\t0\t1\ta2ee2988d040694c");
    assert_eq!(parse_line(&b_line), Ok(Record::BotView(b)));
    let mut u_line = String::new();
    ViewBytesRec {
        game: 0,
        k: 1,
        bytes: &[0x03, 0x00, 0xab],
    }
    .write(&mut u_line)
    .unwrap();
    assert_eq!(u_line, "U\t0\t1\t0300ab");
    assert_eq!(
        parse_line(&u_line),
        Ok(Record::ViewRaw {
            game: 0,
            k: 1,
            raw: "0300ab"
        })
    );
    assert!(!is_digest_line(&b_line));
    assert!(!is_digest_line(&u_line));

    let base = [
        "S\t0\t1\tfedcba9876543210",
        "D\t0\t1\t0\t0\t0000000000000000\t2\t1111222233334444\t0\t0100000000000000",
        "E\t0\t0\t5\t2\t2\t0",
    ];
    let with = [base[0], b_line.as_str(), u_line.as_str(), base[1], base[2]];
    let hash = |lines: &[&str]| {
        lines.iter().fold(ROLLING_INIT, |acc, &l| {
            if is_digest_line(l) {
                rolling(acc, l.as_bytes())
            } else {
                acc
            }
        })
    };
    assert_ne!(hash(&base), ROLLING_INIT);
    assert_eq!(hash(&with), hash(&base));
}
