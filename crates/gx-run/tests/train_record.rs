//! `pair --train-record` (`gx_run::pair::train`) on real four-seat games: a
//! tree arm's searched decisions become `gxtrain/1` samples, one per searched
//! decision, the games are the games played without it, the file reads back
//! and inspects, names the paired `gxgame/1` header by its digest, is the
//! same bytes on a second run, and refuses a trainer of another schema by
//! name. The card data must be present.

gx_alloc::install!();

use std::cell::Cell;
use std::rc::Rc;

use gx_encode::rows::ROWS_2;
use gx_log::train::{self as tr, Refused};
use gx_policy::Policies;
use gx_run::pair::arm::{self, Arm, Pos};
use gx_run::pair::game::Tables;
use gx_run::pair::{game, record, train};
use gx_search::tree::Outcome;

const CAP: u64 = 600;
const COMMIT: &str = "test-commit";
const SEARCH: &str = "search-tree-4";

/// An arm that counts the tree searches its inner arm ran, then hands each
/// on as the inner arm would.
struct Counting<'p> {
    inner: Box<dyn Arm + 'p>,
    searched: Rc<Cell<u64>>,
    root: Option<Outcome>,
}

impl Arm for Counting<'_> {
    fn name(&self) -> &str {
        self.inner.name()
    }
    fn reset(&mut self, seed: u64, seat: u8) {
        self.inner.reset(seed, seat);
    }
    fn answer(
        &mut self,
        pos: &mut Pos<'_, '_>,
        dec: &gx_core::control::Decision,
        codes: &[u32],
        cx: &gx_policy::Ctx,
    ) -> u16 {
        let i = self.inner.answer(pos, dec, codes, cx);
        self.root = self.inner.take_root();
        let n = u64::from(self.root.is_some_and(|o| o.searched));
        self.searched.set(self.searched.get() + n);
        i
    }
    fn take_root(&mut self) -> Option<Outcome> {
        self.root.take()
    }
}

fn path(name: &str, ext: &str) -> std::path::PathBuf {
    let dir = std::env::var_os("TEST_TMPDIR").map_or_else(std::env::temp_dir, Into::into);
    dir.join(format!("gx-run-{name}-{}.{ext}", std::process::id()))
}

/// The search arm at seat `rot`, `hbot` at the others, its searches counted
/// in `n`.
fn seated<'p>(
    t: &'p Tables,
    p: &Policies,
    rot: usize,
    n: &Rc<Cell<u64>>,
) -> [Box<dyn Arm + 'p>; 4] {
    core::array::from_fn(|s| {
        let name = if s == rot { SEARCH } else { "hbot" };
        let inner = arm::arm(p, name, &t.book, &t.facts).expect("arm");
        let searched = if s == rot {
            Rc::clone(n)
        } else {
            Rc::default()
        };
        Box::new(Counting {
            inner,
            searched,
            root: None,
        }) as Box<dyn Arm + 'p>
    })
}

/// Two games recorded both ways: the training file's bytes, the game
/// record's header and the recorded seat's searched decisions.
fn run(t: &Tables, name: &str) -> (Vec<u8>, gx_log::game::Header, u64) {
    let p = Policies::builtin();
    let labels = [SEARCH, "hbot", "hbot", "hbot"].map(String::from);
    let h = record::header(t, COMMIT, labels, CAP);
    let (gp, tp) = (path(name, "gxgame"), path(name, "gxtrain"));
    let digest = tr::record_digest(&h);
    let mut sinks = record::Sinks {
        game: Some(record::Writer::create(&gp, &h).expect("file")),
        train: Some(
            train::Trainer::create(&tp, train::ENCODER, COMMIT, SEARCH, digest).expect("file"),
        ),
    };
    let searched: Rc<Cell<u64>> = Rc::default();
    for (seed, rot) in [(1u64, 0usize), (2, 3)] {
        let got = record::play(
            t,
            seed,
            rot,
            &mut seated(t, &p, rot, &searched),
            CAP,
            &mut sinks,
        );
        let (spare, none) = (Rc::default(), &mut record::Sinks::default());
        let bare = record::play(t, seed, rot, &mut seated(t, &p, rot, &spare), CAP, none);
        assert_eq!(got, bare, "seed {seed}: recording changed the game");
    }
    let lines = sinks.finish().expect("written");
    assert!(
        lines[1].contains("(0 searched decisions not written)"),
        "{}",
        lines[1]
    );
    let game = gx_log::game::read(&std::fs::read(&gp).expect("read")).expect("gxgame/1");
    let bytes = std::fs::read(&tp).expect("read back");
    let _ = (std::fs::remove_file(&gp), std::fs::remove_file(&tp));
    (bytes, game.header, searched.get())
}

#[test]
fn a_training_record_samples_every_searched_decision() {
    let t = game::fixed().expect("the pinned card release is present");
    let (bytes, game_header, searched) = run(&t, "train-a");
    let r = tr::read(&bytes).expect("a gxtrain/1 file");
    assert_eq!((r.games.len(), r.torn), (2, 0));
    let h = &r.header;
    assert_eq!(
        h.record,
        tr::record_digest(&game_header),
        "pairs its gxgame/1"
    );
    assert_eq!((h.label.as_str(), h.encoder.as_str()), (SEARCH, "rows/2"));
    assert_eq!((h.hash, h.one), (ROWS_2.hash(), 65_536));
    let samples: usize = r.games.iter().map(|g| g.samples.len()).sum();
    assert!(searched > 0, "the tree searched");
    assert_eq!(samples as u64, searched, "one sample per searched decision");
    for (g, rot) in r.games.iter().zip([0u8, 3]) {
        assert_eq!(g.result.rotation, rot);
        for s in &g.samples {
            assert_eq!(s.seat, rot, "only the recorded seat");
            assert!(s.cands.len() >= 2 && usize::from(s.choice) < usize::from(s.n));
            let visits: u32 = s.cands.iter().map(|c| c.visits).sum();
            let prior = 65_536 / s.cands.len() as u32;
            assert!(s.cands.iter().all(|c| c.prior == prior));
            if visits > 0 {
                let total: i64 = s.value.iter().sum();
                assert!((60_000..=65_536).contains(&total), "value {:?}", s.value);
            }
        }
    }
    tr::inspect(&bytes).expect("inspects");

    // A second run is the same bytes.
    assert_eq!(run(&t, "train-b").0, bytes, "deterministic");

    // A trainer of another schema is refused by name.
    let widths: Vec<u16> = ROWS_2
        .blocks
        .iter()
        .chain([&ROWS_2.options])
        .map(|b| b.width() as u16)
        .collect();
    h.check("rows/2", ROWS_2.hash(), &widths)
        .expect("its own schema");
    assert!(matches!(
        h.check("rows/2", ROWS_2.hash() ^ 1, &widths),
        Err(Refused::Hash { .. })
    ));
    assert!(matches!(
        h.check("rows/1", ROWS_2.hash(), &widths),
        Err(Refused::Encoder { .. })
    ));
}
