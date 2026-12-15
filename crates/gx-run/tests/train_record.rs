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
/// [`SEARCH`] without the base policy's share of the prior (D31): its prior is uniform.
const UNIFORM: &str = "search-tree-4[base_prior_own=0.0]";

/// An arm that counts the tree searches its inner arm ran, then hands each
/// on as the inner arm would.
struct Counting<'p> {
    inner: Box<dyn Arm + 'p>,
    searched: Rc<Cell<u64>>,
    root: Option<Outcome>,
    /// Marks each searched root's first candidate as the random one.
    mark: bool,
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
        if let Some(o) = self.root.as_mut().filter(|o| self.mark && o.searched) {
            o.root_random = Some(0);
        }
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

/// The search arm `arm` at seat `rot`, `hbot` at the others, its searches counted
/// in `n`.
fn seated<'p>(
    t: &'p Tables,
    p: &Policies,
    rot: usize,
    n: &Rc<Cell<u64>>,
    (arm, mark): (&str, bool),
) -> [Box<dyn Arm + 'p>; 4] {
    core::array::from_fn(|s| {
        let name = if s == rot { arm } else { "hbot" };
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
            mark: mark && s == rot,
        }) as Box<dyn Arm + 'p>
    })
}

/// Two games recorded both ways: the training file's bytes, the game
/// record's header and the recorded seat's searched decisions.
fn run(t: &Tables, name: &str) -> (Vec<u8>, gx_log::game::Header, u64) {
    run_as(t, name, SEARCH, (SEARCH, false))
}

/// [`run`] of the arm `arm.0` with the settings label `label`, marking its roots when `arm.1`.
fn run_as(
    t: &Tables,
    name: &str,
    label: &str,
    arm: (&str, bool),
) -> (Vec<u8>, gx_log::game::Header, u64) {
    let p = Policies::builtin();
    let labels = [SEARCH, "hbot", "hbot", "hbot"].map(String::from);
    let h = record::header(t, COMMIT, labels, CAP);
    let (gp, tp) = (path(name, "gxgame"), path(name, "gxtrain.zst"));
    let digest = tr::record_digest(&h);
    let mut sinks = record::Sinks {
        game: Some(record::Writer::create(&gp, &h).expect("file")),
        train: Some(
            train::Trainer::create(&tp, train::ENCODER, COMMIT, label, digest, 4).expect("file"),
        ),
    };
    let searched: Rc<Cell<u64>> = Rc::default();
    for (seed, rot) in [(1u64, 0usize), (2, 3)] {
        let got = record::play(
            t,
            seed,
            rot,
            &mut seated(t, &p, rot, &searched, arm),
            CAP,
            &mut sinks,
        );
        let (spare, none) = (Rc::default(), &mut record::Sinks::default());
        let bare = record::play(t, seed, rot, &mut seated(t, &p, rot, &spare, arm), CAP, none);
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
        assert_valid_place2(g);
        for s in &g.samples {
            assert_eq!(s.seat, rot, "only the recorded seat");
            assert!(s.cands.len() >= 2 && usize::from(s.choice) < usize::from(s.n));
            let visits: u32 = s.cands.iter().map(|c| c.visits).sum();
            assert_priors_sum(s);
            if visits > 0 {
                let total: i64 = s.value.iter().sum();
                assert!((60_000..=65_536).contains(&total), "value {:?}", s.value);
            }
        }
    }
    // D31: by default the base policy's answer takes a share of the prior.
    assert!(
        r.games.iter().flat_map(|g| &g.samples).any(|s| !uniform(s)),
        "no recorded prior holds the base policy's share"
    );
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

/// Whether every candidate of `s` holds the same prior, `1 / n` in Q16.
fn uniform(s: &tr::Sample) -> bool {
    let prior = 65_536 / s.cands.len() as u32;
    s.cands.iter().all(|c| c.prior == prior)
}

/// The priors of `s` sum to one in Q16, less at most one unit of rounding a candidate.
fn assert_priors_sum(s: &tr::Sample) {
    let sum: u32 = s.cands.iter().map(|c| c.prior).sum();
    let least = 65_536 - s.cands.len() as u32;
    assert!((least..=65_536).contains(&sum), "priors sum to {sum}");
}

#[test]
fn without_the_base_share_every_recorded_prior_is_uniform() {
    let t = game::fixed().expect("the pinned card release is present");
    let (bytes, _, searched) = run_as(&t, "train-uniform", UNIFORM, (UNIFORM, false));
    let r = tr::read(&bytes).expect("a gxtrain/1 file");
    let samples: Vec<&tr::Sample> = r.games.iter().flat_map(|g| &g.samples).collect();
    assert!(searched > 0 && samples.len() as u64 == searched);
    for s in samples {
        assert!(uniform(s), "{:?}", s.cands.iter().map(|c| c.prior).collect::<Vec<_>>());
        assert_priors_sum(s);
    }
}

/// A search that sees the cards records what the seat may see (issue #5032): a `-masked` arm
/// with a net and `prior=net` records the plain arm's games, the header's mark apart, and a
/// `-peek` arm's file says how its search saw the cards. One seat changed, three others `hbot`.
#[test]
fn a_clair_arm_records_the_fair_inputs_and_its_header_says_how_it_saw() {
    let t = game::fixed().expect("the pinned card release is present");
    let net = path("clair-net", "gxnet");
    std::fs::write(&net, gx_infer::mlp::test_net(7, 4, None)).expect("a net file");
    let block = format!(
        "[leaf=mix;net={};signals=net:value;weights=64;prior=net]",
        net.display()
    );
    let go = |name: &str, label: &str| run_as(&t, name, label, (label, false));
    let (plain, masked, peek) = (
        format!("search-tree-4{block}"),
        format!("clair-tree-4{block}-masked"),
        format!("clair-tree-4{block}-peek"),
    );
    let ((a, _, n), (b, _, m), (c, _, _)) = (
        go("clair-plain", &plain),
        go("clair-masked", &masked),
        go("clair-peek", &peek),
    );
    let _ = std::fs::remove_file(&net);
    assert!(n > 0 && n == m, "both searched the same decisions");
    let sights = [&a, &b, &c].map(|x| tr::sight(x));
    assert_eq!(sights, [None, Some("masked".into()), Some("peek".into())]);
    let (ra, rb, rc) = (tr::read(&a), tr::read(&b), tr::read(&c));
    let (ra, rb, rc) = (ra.expect("plain"), rb.expect("masked"), rc.expect("peek"));
    assert_eq!(ra.games, rb.games, "the masked arm records the plain arm's games");
    let (mut ha, mut hb) = (ra.header.clone(), rb.header.clone());
    (ha.label, hb.label) = Default::default();
    assert_eq!(ha, hb, "the headers differ in the label alone");
    assert_eq!((rc.header.encoder.as_str(), rc.games.len()), ("rows/2", 2));
    assert!(tr::inspect(&c).expect("inspects").contains("saw the cards: peek"));
}

fn pair_dir(name: &str) -> std::path::PathBuf {
    let base = std::env::var_os("TEST_TMPDIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_default();
    base.join("target")
        .join("pair-tests")
        .join(format!("{name}-{}", std::process::id()))
}

fn run_pair(args: &[&str]) -> Result<(), String> {
    let argv: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
    gx_run::pair::run(&argv, &Policies::builtin())
}

fn assert_valid_place2(g: &tr::Game) {
    let p2 = &g.result.place2;
    assert_eq!(p2.len(), 4, "place2 has one entry per seat: {p2:?}");
    if g.result.end == gx_log::game::End::Stalled {
        assert_eq!(p2, &[0; 4]);
        return;
    }
    assert!(
        p2.iter().all(|&p| (2..=8).contains(&p)),
        "doubled placements in 2..=8: {p2:?}"
    );
    let sum: u32 = p2.iter().map(|&p| u32::from(p)).sum();
    assert_eq!(sum, 20, "four doubled places sum to 20: {p2:?}");
    let best = *p2.iter().min().expect("non-empty");
    for (&share, &p) in g.result.shares.iter().zip(p2) {
        if share > 0 {
            assert_eq!(p, best, "share-holding seat must hold top place: {p2:?}");
        }
    }
}

fn seat_counts(g: &tr::Game) -> ([usize; 4], [usize; 4]) {
    let (mut roots, mut leaves) = ([0usize; 4], [0usize; 4]);
    for s in &g.samples {
        if s.cands.is_empty() {
            leaves[usize::from(s.seat)] += 1;
        } else {
            roots[usize::from(s.seat)] += 1;
        }
    }
    (roots, leaves)
}

#[test]
fn train_record_leaves_and_per_seat_cap_are_exact_and_jobs_identical() {
    let dir = pair_dir("leaves-cap");
    let dir_s = dir.to_string_lossy().into_owned();
    let (out1, out2) = (
        dir.join("j1.json").to_string_lossy().into_owned(),
        dir.join("j2.json").to_string_lossy().into_owned(),
    );
    let base = [
        "--candidate", SEARCH, "--field", SEARCH, "--seeds", "1..2", "--rotations", "1",
        "--cap", "400", "--commit", COMMIT, "--train-record", &dir_s, "--train-all-seats",
        "--train-samples-per-seat", "3", "--train-record-leaves", "5",
    ];
    for (jobs, out) in [("1", &out1), ("2", &out2)] {
        let mut a = base.to_vec();
        a.extend(["--jobs", jobs, "--out", out]);
        run_pair(&a).expect("pair with leaf recording and per-seat cap");
    }
    let b1 = std::fs::read(dir.join("j1.gxtrain.zst")).expect("j1.gxtrain.zst");
    let b2 = std::fs::read(dir.join("j2.gxtrain.zst")).expect("j2.gxtrain.zst");
    assert!(tr::is_zstd(&b1));
    assert_eq!(b1, b2, "--jobs 1 and --jobs 2 must be byte-identical");

    let r = tr::read(&b1).expect("gxtrain/1 parses");
    assert_eq!((r.games.len(), r.torn), (2, 0));
    for g in &r.games {
        let mut last_at = 0u64;
        let mut seen = std::collections::BTreeSet::new();
        for (idx, s) in g.samples.iter().enumerate() {
            assert!(idx == 0 || s.at >= last_at, "samples non-decreasing in at");
            last_at = s.at;
            assert!(seen.insert((s.at, s.seat)), "duplicate (at, seat)");
            assert!(usize::from(s.choice) < usize::from(s.n) && s.n >= 1);
            if s.cands.is_empty() {
                assert!(s.turn >= 1 && s.value == vec![0; 4]);
            }
        }
        assert_eq!(seat_counts(g), ([3; 4], [5; 4]));
        assert_valid_place2(g);
        let share_sum: u64 = g.result.shares.iter().sum();
        assert!((65_533..=65_536).contains(&share_sum), "{:?}", g.result.shares);
    }
    tr::inspect(&b1).expect("inspects");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn train_record_leaves_flags_and_edge_modes() {
    let base = [
        "--candidate", SEARCH, "--field", SEARCH, "--seeds", "1..1", "--commit", COMMIT,
    ];
    for extra in [&["--train-record-leaves", "4"][..], &["--train-samples-per-seat", "4"]] {
        let mut a = base.to_vec();
        a.extend_from_slice(extra);
        assert!(run_pair(&a).is_err(), "{extra:?} requires --train-record");
    }
    let dir = pair_dir("leaves-edge");
    let dir_s = dir.to_string_lossy().into_owned();
    for extra in [&["--train-record-leaves", "abc"][..], &["--train-samples-per-seat", "abc"]] {
        let mut a = base.to_vec();
        a.extend(["--train-record", &dir_s]);
        a.extend_from_slice(extra);
        assert!(run_pair(&a).is_err(), "{extra:?} rejects non-integer");
    }
    type Case<'a> = (&'a str, &'a [&'a str], ([usize; 4], [usize; 4]));
    let cases: &[Case<'_>] = &[
        (
            "leaf-only",
            &["--train-all-seats", "--train-samples-per-seat", "0", "--train-record-leaves", "4"],
            ([0; 4], [4; 4]),
        ),
        (
            "single",
            &["--train-samples-per-seat", "2", "--train-record-leaves", "3"],
            ([2, 0, 0, 0], [3, 0, 0, 0]),
        ),
    ];
    for (stem, extra, want) in cases {
        let out = dir.join(format!("{stem}.json")).to_string_lossy().into_owned();
        let mut a = base.to_vec();
        a.extend(["--rotations", "1", "--cap", "400", "--train-record", &dir_s, "--out", &out]);
        a.extend_from_slice(extra);
        run_pair(&a).expect(stem);
        let r = tr::read(&std::fs::read(dir.join(format!("{stem}.gxtrain.zst"))).expect("file")).expect("read");
        assert_eq!((r.games.len(), seat_counts(&r.games[0])), (1, *want));
    }
    // Uncapped roots + leaves: keeps all root samples plus exact leaf count per seat.
    let out = dir.join("uncapped.json").to_string_lossy().into_owned();
    let mut a = base.to_vec();
    a.extend([
        "--rotations", "1", "--cap", "400", "--train-record", &dir_s,
        "--train-all-seats", "--train-record-leaves", "4", "--out", &out,
    ]);
    run_pair(&a).expect("uncapped");
    let r = tr::read(&std::fs::read(dir.join("uncapped.gxtrain.zst")).expect("file")).expect("read");
    let (roots, leaves) = seat_counts(&r.games[0]);
    assert!(roots.iter().all(|&c| c > 0), "uncapped roots: {roots:?}");
    assert_eq!(leaves, [4; 4]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn train_all_views_records_every_live_seat_with_legal_views_and_jobs_identical() {
    let base = ["--candidate", SEARCH, "--field", SEARCH, "--seeds", "1..1", "--commit", COMMIT];
    assert!(run_pair(&[&base[..], &["--train-all-views"]].concat()).is_err());

    let dir = pair_dir("all-views");
    let dir_s = dir.to_string_lossy().into_owned();
    let rec = [
        "--candidate", SEARCH, "--field", SEARCH, "--seeds", "1..2", "--rotations", "1",
        "--cap", "400", "--commit", COMMIT, "--train-record", &dir_s, "--train-all-seats",
        "--train-all-views", "--train-samples-per-seat", "2", "--train-record-leaves", "3",
    ];
    for (jobs, stem) in [("1", "j1"), ("2", "j2")] {
        let out = dir.join(format!("{stem}.json")).to_string_lossy().into_owned();
        run_pair(&[&rec[..], &["--jobs", jobs, "--out", &out]].concat()).expect("pair");
    }
    let b1 = std::fs::read(dir.join("j1.gxtrain.zst")).expect("j1.gxtrain.zst");
    assert_eq!(b1, std::fs::read(dir.join("j2.gxtrain.zst")).expect("j2"), "byte-identical across --jobs");

    let r = tr::read(&b1).expect("gxtrain/1");
    let (h, seat_w, obj_w) = (&r.header, usize::from(r.header.blocks[1].width), usize::from(r.header.blocks[2].width));
    let (mut checked_pri, mut checked_hands) = (0usize, 0usize);
    for g in &r.games {
        let mut by_at: std::collections::BTreeMap<u64, Vec<&tr::Sample>> = Default::default();
        for s in &g.samples { by_at.entry(s.at).or_default().push(s); }
        assert_eq!(by_at.len(), 20, "4 seats * (2 roots + 3 leaves)");
        for group in by_at.values() {
            let acting: Vec<&&tr::Sample> = group.iter().filter(|s| s.n > 0).collect();
            assert_eq!((acting.len(), group.len()), (1, 4));
            let (act, act_pri) = (*acting[0], acting[0].block(h, 0)[3]);
            let mut hands = Vec::new();
            for (k, &s) in group.iter().enumerate() {
                assert!(k == 0 || s.seat > group[k - 1].seat);
                if s.seat != act.seat {
                    assert_eq!((s.n, s.choice, s.options.is_empty(), s.cands.is_empty()), (0, 0, true, true));
                    assert_eq!(s.value, vec![0; 4]);
                    if act_pri == 0 {
                        let rp = s.block(h, 0)[3];
                        assert!(rp != 0 && (usize::from(s.seat) + rp as usize) % 4 == usize::from(act.seat));
                        checked_pri += 1;
                    }
                }
                let cards: Vec<i32> = s.block(h, 2).chunks_exact(obj_w).filter(|o| o[0] == 6).map(|o| {
                    assert!(o[1] == 0 && o[2] != 0, "Hand objects belong only to viewer");
                    o[2]
                }).collect();
                assert_eq!((cards.len() as i32, s.block(h, 1)[0], s.block(h, 1)[1], s.block(h, 1).len()), (s.block(h, 1)[8], 0, 0, 4 * seat_w));
                if !cards.is_empty() { hands.push(cards); }
            }
            if hands.windows(2).any(|w| w[0] != w[1]) { checked_hands += 1; }
        }
    }
    assert!(checked_pri > 0 && checked_hands > 0);

    // Unbuffered mode + eliminated-seat exclusion (seed 1 to completion, plus 2-seat game).
    for (stem, extra, seats) in [
        ("unbuf", &["--cap", "6000", "--train-all-views"][..], 4usize),
        ("two", &["--game-seats", "2", "--cap", "200", "--train-all-views"][..], 2usize),
    ] {
        let out = dir.join(format!("{stem}.json")).to_string_lossy().into_owned();
        let a = ["--candidate", SEARCH, "--field", "hbot", "--seeds", "1..1", "--rotations", "1", "--commit", COMMIT, "--train-record", &dir_s, "--out", &out];
        run_pair(&[&a[..], extra].concat()).expect(stem);
        let ru = tr::read(&std::fs::read(dir.join(format!("{stem}.gxtrain.zst"))).expect(stem)).expect("read");
        let g = &ru.games[0];
        let mut by_at: std::collections::BTreeMap<u64, Vec<&tr::Sample>> = Default::default();
        for s in &g.samples { by_at.entry(s.at).or_default().push(s); }
        assert!(!by_at.is_empty());
        let mut saw_eliminated = false;
        for group in by_at.values() {
            assert!(group.len() <= seats && group.iter().filter(|s| s.n > 0).count() == 1);
            if group.len() < seats { saw_eliminated = true; }
            for &s in group {
                let lt = g.result.left[usize::from(s.seat)];
                assert!(lt == 0 || lt >= s.turn, "eliminated seat {} at turn {} (left {lt})", s.seat, s.turn);
            }
        }
        if seats == 4 && g.result.left.iter().any(|&lt| lt > 0) {
            assert!(saw_eliminated || g.samples.iter().all(|s| g.result.left.iter().all(|&lt| lt == 0 || s.turn <= lt)));
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn train_capped_no_winner_records_zero_shares_and_is_jobs_identical() {
    let base = ["--candidate", SEARCH, "--field", SEARCH, "--seeds", "1..1", "--commit", COMMIT];
    assert!(run_pair(&[&base[..], &["--train-capped-no-winner"]].concat()).is_err());

    let dir = pair_dir("capped-no-winner");
    let dir_s = dir.to_string_lossy().into_owned();
    let rec = [
        "--candidate", SEARCH, "--field", SEARCH, "--seeds", "1..2", "--rotations", "1",
        "--cap", "200", "--commit", COMMIT, "--train-record", &dir_s, "--train-all-seats",
        "--train-samples-per-seat", "2", "--train-record-leaves", "2",
    ];
    for (jobs, stem) in [("1", "nw1"), ("2", "nw2")] {
        let out = dir.join(format!("{stem}.json")).to_string_lossy().into_owned();
        let a = [&rec[..], &["--train-capped-no-winner", "--jobs", jobs, "--out", &out]].concat();
        run_pair(&a).expect("pair with --train-capped-no-winner");
    }
    let b1 = std::fs::read(dir.join("nw1.gxtrain.zst")).expect("nw1.gxtrain.zst");
    assert_eq!(b1, std::fs::read(dir.join("nw2.gxtrain.zst")).expect("nw2"), "byte-identical across --jobs");
    let r = tr::read(&b1).expect("gxtrain/1");
    assert_eq!((r.games.len(), r.torn), (2, 0));
    for g in &r.games {
        assert_eq!(g.result.end, gx_log::game::End::Capped);
        assert_eq!(g.result.shares, vec![0; 4], "capped no-winner sets all shares to 0");
        assert_valid_place2(g);
    }

    // Default (without --train-capped-no-winner) stays unchanged: capped games split pot among live seats.
    let def_out = dir.join("def.json").to_string_lossy().into_owned();
    run_pair(&[&rec[..], &["--out", &def_out]].concat()).expect("default pair");
    let r_def = tr::read(&std::fs::read(dir.join("def.gxtrain.zst")).expect("def")).expect("read");
    for g in &r_def.games {
        assert_eq!(g.result.end, gx_log::game::End::Capped);
        let sum: u64 = g.result.shares.iter().sum();
        assert!((65_533..=65_536).contains(&sum), "default keeps split shares: {:?}", g.result.shares);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_cand_random_recording_marks_the_random_candidate() {
    let t = game::fixed().expect("the pinned card release is present");
    let (plain, _, _) = run(&t, "train-off");
    assert!(tr::is_zstd(&plain));
    let plain_raw = tr::decompress(&plain).expect("zstd decompress");
    assert_eq!(&plain_raw[7..11], &[1, 0, 0, 0], "the key off writes minor 0");
    let label = "search-tree-4[cand_random=true]";
    let (bytes, _, _) = run_as(&t, "train-on", label, (SEARCH, true));
    assert!(tr::is_zstd(&bytes));
    let raw = tr::decompress(&bytes).expect("zstd decompress");
    assert_eq!(&raw[7..11], &[1, 0, 1, 0], "the key on writes minor 1");
    let r = tr::read(&bytes).expect("a gxtrain/1.1 file");
    let samples: Vec<&tr::Sample> = r.games.iter().flat_map(|g| &g.samples).collect();
    assert!(!samples.is_empty());
    for s in &samples {
        assert!(s.random.is_none_or(|i| usize::from(i) < s.cands.len()));
    }
    assert!(samples.iter().any(|s| s.random == Some(0)), "a mark is read back");
}
