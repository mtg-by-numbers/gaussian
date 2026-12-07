//! The gaussian adapter against the canonical decision conformance fixtures
//! (`tools/xengine/parity/golden/decisions.tsv`, design
//! `docs/hld/26-policies.md#canonical-decisions`): each row with a gaussian listing is fed to
//! the encoder it names, whose sorted candidates must be the row's options,
//! each answering its own native listing position. Rows needing a live store
//! carry `-`; the session tests beside this file cover them.

use gx_bench::transition::n4::{Dv, St};
use gx_core::legal::{class, code};
use gx_oracle::canon::{StartGame, act};
use gx_oracle::trace::parse_hex64;
use gx_state::scratch::n4::Scratch;

use super::super::{CanonKind, CanonSession};
use crate::canon_state::RefTable;
use crate::self_check::StandInBook;

use super::tests::test_session;

const FIXTURE: &str = include_str!("../../../../tools/xengine/parity/golden/decisions.tsv");

fn session<'a>(
    g: &'a mut St,
    d: &'a mut Dv,
    x: &'a mut Scratch,
    book: &'a StandInBook,
) -> CanonSession<'a, StandInBook> {
    let start = StartGame::parse(
        r#"{"schema":1,"game":0,"seed":42,"first":0,"life":40,"seats":[{"deck":"s0.txt","commanders":[0],"hand":[],"library":[]}]}"#,
    )
    .expect("parse start");
    test_session(
        g,
        d,
        x,
        book,
        CanonKind::Fixed,
        false,
        None,
        start,
        RefTable::new(16),
    )
}

/// The native codes of a listing: `DONE` or `C<n>` (`CHOOSE n`).
fn native(list: &str, id: &str) -> Vec<u32> {
    list.split(',')
        .map(|t| match t {
            "DONE" => code(class::DONE, 0),
            _ => {
                let n = t
                    .strip_prefix('C')
                    .and_then(|n| n.parse().ok())
                    .unwrap_or_else(|| panic!("{id}: bad native code {t}"));
                code(class::CHOOSE, n)
            }
        })
        .collect()
}

#[test]
fn the_gaussian_adapter_encodes_every_fixture_listing() {
    let book = StandInBook::new();
    let mut encoders = Vec::new();
    for line in FIXTURE
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let c: Vec<&str> = line.split('\t').collect();
        let (id, listing) = (c[0], c[6]);
        if listing == "-" {
            continue;
        }
        let (encoder, list) = listing
            .split_once(':')
            .unwrap_or_else(|| panic!("{id}: bad gaussian listing {listing}"));
        let codes = native(list, id);
        let (mut g, mut d, mut x) = (
            Box::new(St::EMPTY),
            Box::new(Dv::ZERO),
            Box::new(Scratch::ZERO),
        );
        let mut sess = session(&mut g, &mut d, &mut x, &book);
        let ok = match encoder {
            "targets" => sess.encode_targets(&codes),
            "modes" => sess.encode_modes(&codes),
            "numbers" => sess.encode_numbers(&codes, act::NUMBER),
            "modevalues" => sess.encode_numbers(&codes, act::MODE),
            "yesno" => sess.encode_yes_no(&codes),
            "spellpay" => sess.encode_spell_pay(&codes),
            _ => panic!("{id}: unknown encoder {encoder}"),
        };
        assert!(ok.is_some() && !sess.stopped, "{id}: {encoder} stopped");
        let mut got: Vec<(u64, u16)> = sess.cands.iter().map(|c| (c.code, c.native_idx)).collect();
        got.sort_unstable();
        let want: Vec<u64> = c[4]
            .split(',')
            .map(|h| parse_hex64(h).expect("expected hex"))
            .collect();
        let codes_got: Vec<u64> = got.iter().map(|&(c, _)| c).collect();
        assert_eq!(codes_got, want, "{id}: {encoder} options");
        let idx: std::collections::BTreeSet<u16> = got.iter().map(|&(_, i)| i).collect();
        assert_eq!(
            idx.len(),
            codes.len(),
            "{id}: one native position per option"
        );
        if !encoders.contains(&encoder) {
            encoders.push(encoder);
        }
    }
    encoders.sort_unstable();
    assert_eq!(
        encoders,
        [
            "modes",
            "modevalues",
            "numbers",
            "spellpay",
            "targets",
            "yesno"
        ],
        "every question-shape encoder is pinned by a fixture row"
    );
}
