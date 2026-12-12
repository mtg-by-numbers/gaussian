//! `rows/4` (22 "The reference encoder"): its schema is `rows/2`'s but for
//! one column and its hash is pinned; on real games every cell is `rows/2`'s
//! except a known card's, which is its key; a card the seat does not know
//! has key 0, and the model kit's permutation of hidden identities changes
//! nothing; a table with no keys names no card.

gx_alloc::install!();

#[path = "relations/game.rs"]
mod game;

use game::{Dv, Game, N, St};
use gx_bench::real_cmdr::{self, RealCmdr};
use gx_core::control::Outcome;
use gx_encode::encoder::EncodeError;
use gx_encode::facts::{CardFacts, card_key};
use gx_encode::kit;
use gx_encode::rows::{
    LIBRARY_CARD, OBJECT2_W, OPTION2_W, ROWS_2, ROWS_4, Rows2, Rows4, key_options, key_state,
};
use gx_encode::schema::Schema;
use gx_encode::view::{Board, Pending, SeatView};
use gx_encode::{Out, Registry, SeatEncoder};
use gx_state::scratch::n4::Scratch;

/// `rows/4` version 1 under `gxenc/3`.
const ROWS_4_HASH: u64 = 0xc8ae_553f_1a3e_7d91;

/// `rows/4` over views that carry no facts (the kit makes its own views):
/// `rows/2`'s cells through the same two steps `Rows4` runs, its keys here.
struct Keyed<'f>(&'f CardFacts);

impl SeatEncoder for Keyed<'_> {
    fn schema(&self) -> &Schema {
        &ROWS_4
    }
    fn encode(&self, v: &SeatView<'_>, out: &mut Out<'_>) -> Result<(), EncodeError> {
        Rows2.encode(v, out)?;
        key_state(out.cells, v.object_count(), Some(self.0));
        Ok(())
    }
    fn encode_options(
        &self,
        v: &SeatView<'_>,
        p: &Pending<'_>,
        out: &mut [i32],
    ) -> Result<usize, EncodeError> {
        let n = Rows2.encode_options(v, p, out)?;
        key_options(out, n, Some(self.0));
        Ok(n)
    }
}

/// The fixed decks and their facts with keys, or `None` without the release.
fn load() -> Option<(RealCmdr, CardFacts)> {
    let c = match real_cmdr::load_fixed() {
        Ok(c) => c,
        Err(gx_bench::real::Missing::Absent) => {
            println!("rows4: SKIP: {}", gx_front::ogram::ABSENT);
            return None;
        }
        Err(gx_bench::real::Missing::Broken(e)) => panic!("{e}"),
    };
    let keys: Vec<i32> = c.oracle_ids.iter().map(|id| card_key(id)).collect();
    let f = CardFacts::build(&c.book, c.book.len() as u16);
    assert!(!f.has_keys() && f.key(1) == 0, "no keys until given");
    assert!(f.clone().with_keys(&keys[1..]).is_err(), "one key short");
    assert!(f.clone().with_keys(&vec![0; keys.len()]).is_err(), "key 0");
    let f = f.with_keys(&keys).expect("one key a card");
    assert_eq!((f.key(0), f.key(u16::MAX)), (0, 0));
    assert_eq!(f.key(1), keys[0]);
    Some((c, f))
}

#[test]
fn rows_4_is_rows_2_with_one_column_renamed_and_its_hash_is_pinned() {
    assert_eq!(ROWS_4.check(), Ok(()));
    assert_eq!(ROWS_4.hash(), ROWS_4_HASH, "{:#018x}", ROWS_4.hash());
    assert_eq!(ROWS_4.options, ROWS_2.options);
    let mut changed = Vec::new();
    for (a, b) in ROWS_2.blocks.iter().zip(ROWS_4.blocks) {
        assert_eq!((a.name, a.rows, a.cols.len()), (b.name, b.rows, b.cols.len()));
        let cols = a.cols.iter().zip(b.cols).filter(|(x, y)| x != y);
        changed.extend(cols.map(|(x, y)| (a.name, x.name, y.name)));
    }
    assert_eq!(changed, [("objects", "card", "card_key")]);
    assert!(Registry::builtin().resolve_seat("rows/4", ROWS_4_HASH).is_ok());
}

/// A key is a function of the Oracle id alone: a changed value would
/// silently turn every trained table row into another card's.
#[test]
fn card_keys_are_pinned() {
    let ids = ["", "a", "00000000-0000-0000-0000-000000000000"];
    assert_eq!(ids.map(card_key), [1_339_080_641, 694_300_864, 1_691_014_547]);
}

#[test]
fn only_a_library_card_option_is_keyed() {
    let w = usize::from(OPTION2_W);
    let mut o = vec![7; 4 * w];
    for (k, kind) in [LIBRARY_CARD, 3, 2, LIBRARY_CARD].into_iter().enumerate() {
        (o[k * w + 1], o[k * w + 2]) = (kind, 9 | 1 << 16);
    }
    let before = o.clone();
    key_options(&mut o, 3, None);
    assert_eq!(o[2], 0, "no table names no card");
    o[2] = before[2];
    assert_eq!(o, before, "other kinds, and rows past the count, are left");
}

/// Every cell `rows/4` writes for `v`, against `rows/2`'s.
fn compare(v: &SeatView<'_>, f: &CardFacts, seen: &mut [u32; 2]) {
    let cells = |e: &dyn SeatEncoder| {
        let (mut cells, mut rows) = (vec![0; ROWS_2.cells()], vec![0; 4]);
        let mut out = Out {
            cells: &mut cells,
            rows: &mut rows,
        };
        e.encode(v, &mut out).expect("encodes");
        cells
    };
    let (two, mut four) = (cells(&Rows2), cells(&Rows4));
    for o in v.objects() {
        let at = ROWS_2.offset(2) + usize::from(o.at) * usize::from(OBJECT2_W) + 2;
        let want = if o.known { f.key(o.card) } else { 0 };
        assert_eq!(four[at], want, "object {}", o.at);
        assert!(o.known || two[at] == 0);
        seen[usize::from(o.known)] += 1;
        four[at] = two[at];
    }
    assert_eq!(two, four, "every other cell is rows/2's");
}

#[test]
fn rows_4_keys_known_cards_and_hides_the_rest_on_real_games() {
    let Some((c, f)) = load() else { return };
    let mut seen = [0u32; 2];
    let mut moved = 0;
    for seed in [3u64, 11] {
        let (mut w, d) = Game::start(&c, seed);
        let (mut n, mut o) = (0u64, Outcome::Decision(d));
        while let (Outcome::Decision(d), true) = (o, w.turn() <= 20) {
            let codes = w.codes(&d);
            if n.is_multiple_of(23) {
                let (mut dv, mut x) = (Box::new(Dv::ZERO), Box::new(Scratch::ZERO));
                let ok = gx_view::chars::pull(&*w.g, &mut *dv, &c.book, &mut *x).is_ok();
                // A card its owner alone knows, in a zone every seat lists.
                let hide = w.g.slots.iter().position(|s| {
                    gx_state::zone::kind(s.zone, N) == gx_state::zone::ZoneKind::Graveyard
                        && s.card != 0
                });
                let was = hide.map(|s| (s, w.g.slots[s].known));
                if let Some((s, _)) = was {
                    w.g.slots[s].known = 1 << w.g.slots[s].owner();
                }
                for seat in 0..N as u8 {
                    let ch = ok.then(|| gx_view::derive::Buffer::view(&*dv));
                    let v = SeatView::new(Board::new(&mut *w.g, ch), seat).with_facts(&f);
                    compare(&v, &f, &mut seen);
                }
                let p = Pending::of(&d, &codes)
                    .with_names(gx_view::ce::part::Program::choosable_names(&c.book))
                    .with_name_count(gx_view::ce::part::Program::name_count(&c.book));
                let mut pull = |g: &St, d: &mut Dv| {
                    *d = Dv::ZERO;
                    gx_view::chars::pull(g, d, &c.book, &mut *x).is_ok()
                };
                let mut ch = kit::Chars {
                    d: &mut *dv,
                    pull: &mut pull,
                };
                let r = kit::check_seat(&Keyed(&f), &mut *w.g, Some(&mut ch), Some(&p), n)
                    .unwrap_or_else(|e| panic!("seed {seed} decision {n}: {e:?}"));
                assert_eq!(r.hidden_changed, 0);
                moved += r.cards_moved;
                if let Some((s, k)) = was {
                    w.g.slots[s].known = k;
                }
            }
            let i = w.choose(&d, &codes);
            (o, n) = (w.apply(&d, i), n + 1);
        }
    }
    println!("rows4: {} unknown, {} known objects, {moved} moved", seen[0], seen[1]);
    assert!(seen[0] > 0 && seen[1] > 1_000 && moved > 0, "{seen:?}");
}
