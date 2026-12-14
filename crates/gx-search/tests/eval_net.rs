//! `[seat.eval] net` and `"net:<head>"` signals (N1, `gx_search::eval::net`):
//! `net = "none"` is today's seat; a net file loads once and labels by its
//! digest, never its path; a listed head binds a net slot at weight 0; every
//! refusal names what it refuses. No card data.

gx_alloc::install!();

use core::mem::offset_of;

use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, StoreRng, Topic};
use gx_core::legal::operand::OBJECT_BASE;
use gx_core::legal::{self, class};
use gx_encode::rows::ROWS_2;
use gx_infer::mlp::test_net;
use gx_infer::{Model, Uniform};
use gx_search::eval::{Ask, Evaluator, Net, Prior, Signal, Spec};
use gx_search::seat::keys::{self, Section, Settings, Value};
use gx_search::sim::leaf::POT;
use gx_simd::Level;
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::store::n4 as lay;
use gx_view::ce::part::NoProgram;

/// `b` written to a file of the test's own, its path.
fn file(name: &str, b: &[u8]) -> String {
    let dir = std::env::var("TEST_TMPDIR").map_or_else(|_| std::env::temp_dir(), Into::into);
    let p = dir.join(format!("gx-search-eval-net-{}-{name}", std::process::id()));
    std::fs::write(&p, b).expect("writes");
    p.to_string_lossy().into_owned()
}

fn word(w: &str) -> Value {
    Value::Word(w.into())
}

fn set(s: &mut Settings, k: &str, v: Value) -> Result<(), String> {
    keys::set(s, Section::Eval, k, &v)
}

const SEVEN: &str = "life,hand,permanents,stats,commander,stack,mana";

#[test]
fn net_none_is_the_default() {
    let mut s = Settings::DEFAULT;
    set(&mut s, "net", word("none")).unwrap();
    keys::check(&s).unwrap();
    assert_eq!(s, Settings::DEFAULT);
    assert_eq!(keys::label("search", &s), "search");
    let k = keys::key(Section::Eval, "net").expect("a row");
    assert_eq!((k.default, k.state), ("\"none\"", keys::State::Built));
    // The default list is the seven by name; its hash is main's default
    // (the leaf-mana flip), unmoved by the net slots.
    assert_eq!(Spec::DEFAULT.signals(), &Signal::ALL[..]);
    assert_eq!(Spec::DEFAULT.resolve().hash(), 0x68fd_0ad0_ba8b_4f04);
    assert_eq!(Evaluator::default().net_weights(), [0; 4]);
}

#[test]
fn a_net_loads_once_and_labels_by_digest() {
    let b = test_net(3, 4, None);
    let path = file("test3", &b);
    let mut s = Settings::DEFAULT;
    set(&mut s, "leaf", word("mix")).unwrap();
    set(&mut s, "net", word(&path)).unwrap();
    set(&mut s, "signals", word(&format!("{SEVEN},net:value"))).unwrap();
    keys::check(&s).unwrap();
    let net = s.eval.net().copied().expect("a net");
    let again = Net::load(&path).expect("loads");
    assert_eq!(net, again);
    let level = Level::from_env().expect("GX_SIMD names a tier or is unset");
    assert_eq!(net.level(), level);
    let l = keys::label("search", &s);
    assert!(l.contains(&format!("net={:016x}", net.digest())), "{l}");
    assert!(
        !l.contains("gx-search-eval-net"),
        "a path in the label: {l}"
    );
    assert!(l.starts_with("search[leaf=mix;eval="), "{l}");
    let e = s.eval.resolve();
    assert_eq!(e.weights(), [1, 2, 3, 1, -2, 0, 3]);
    assert_eq!(
        e.net_weights(),
        [0; 4],
        "a net head is weight 0 unless written"
    );
    assert_ne!(e.hash(), Evaluator::default().hash());
    // Another net, another hash; the same spec, the same hash.
    let mut t = s;
    set(&mut t, "net", word(&file("test4", &test_net(4, 4, None)))).unwrap();
    assert_ne!(t.eval.resolve().hash(), e.hash());
    assert_eq!(s.eval.resolve().hash(), e.hash());
    set(&mut t, "weights", Value::Row(vec![1, 2, 3, 1, -2, 0, 3, 5])).unwrap();
    keys::check(&t).unwrap();
    assert_eq!(t.eval.resolve().net_weights(), [5, 0, 0, 0]);
    // A uniform net loads too (the built-in architecture).
    let u = file("uniform", &Uniform::file(4, &ROWS_2));
    set(&mut t, "net", word(&u)).unwrap();
    keys::check(&t).unwrap();
}

#[test]
fn refusals_name_what_they_refuse() {
    let path = file("refusals", &test_net(5, 4, None));
    let mut s = Settings::DEFAULT;
    set(&mut s, "leaf", word("mix")).unwrap();
    // A head with no net.
    set(&mut s, "signals", word(&format!("{SEVEN},net:value"))).unwrap();
    let (k, m) = keys::check(&s).unwrap_err();
    assert!(k == "signals" && m.contains("net = PATH"), "{m}");
    set(&mut s, "net", word(&path)).unwrap();
    keys::check(&s).unwrap();
    // A head the net lacks, and one that is not per seat.
    set(&mut s, "signals", word("life,net:clock")).unwrap();
    let (_, m) = keys::check(&s).unwrap_err();
    assert!(
        m.contains("net:clock") && m.contains("value, policy"),
        "{m}"
    );
    set(&mut s, "signals", word("life,net:policy")).unwrap();
    let (_, m) = keys::check(&s).unwrap_err();
    assert!(m.contains("not a per-seat head"), "{m}");
    // Twice, too many, too long, unknown.
    for bad in [
        "net:value,net:value",
        "net:a,net:b,net:c,net:d,net:e",
        "net:abcdefghijklmnopqrstuvwxyz",
        "life,clock",
    ] {
        assert!(set(&mut s, "signals", word(bad)).is_err(), "{bad}");
    }
    // A file that is no net, and one that is absent.
    let junk = file("junk", b"not a net");
    let e = set(&mut s, "net", word(&junk)).unwrap_err();
    assert!(e.contains("refused: Format"), "{e}");
    assert!(set(&mut s, "net", word("/nonexistent/net.gxnet")).is_err());
    // A net under the played leaf.
    let mut p = Settings::DEFAULT;
    set(&mut p, "net", word(&path)).unwrap();
    assert_eq!(keys::check(&p).unwrap_err().0, "leaf");
}

/// N2: `prior = "uniform"` is the default seat; `prior = "net"` reads the
/// net's policy head, under any leaf, labels and hashes as its own, and each
/// refusal names what it refuses.
#[test]
fn the_prior_key_and_its_refusals() {
    let mut s = Settings::DEFAULT;
    set(&mut s, "prior", word("uniform")).unwrap();
    keys::check(&s).unwrap();
    assert_eq!(s, Settings::DEFAULT);
    assert_eq!(keys::label("search", &s), "search");
    let k = keys::key(Section::Eval, "prior").expect("a row");
    assert_eq!((k.default, k.state), ("\"uniform\"", keys::State::Built));
    assert_eq!(Spec::DEFAULT.resolve().hash(), 0x68fd_0ad0_ba8b_4f04);
    assert!(!Evaluator::default().prior_on());
    assert!(set(&mut s, "prior", word("learned")).is_err());
    // No net.
    set(&mut s, "prior", word("net")).unwrap();
    let (k, m) = keys::check(&s).unwrap_err();
    assert!(k == "prior" && m.contains("net = PATH"), "{m}");
    // A net with no policy head: a uniform model of `value` alone.
    let mut info = Uniform::new(4, &ROWS_2).info().clone();
    info.heads.truncate(1);
    let bytes = gx_infer::file::write(&gx_infer::file::Spec {
        info: &info,
        layers: &[],
        extra: &[],
    });
    set(&mut s, "net", word(&file("value-only", &bytes))).unwrap();
    let (k, m) = keys::check(&s).unwrap_err();
    assert!(
        k == "prior" && m.contains("no `policy` head") && m.contains("value"),
        "{m}"
    );
    // The test net: under the played leaf, labelled by its own part.
    let path = file("prior", &test_net(9, 4, None));
    set(&mut s, "net", word(&path)).unwrap();
    keys::check(&s).unwrap();
    let net = s.eval.net().copied().expect("a net");
    let l = keys::label("search", &s);
    assert!(
        l.contains("prior=net") && l.contains(&format!("net={:016x}", net.digest())),
        "{l}"
    );
    let e = s.eval.resolve();
    assert!(e.prior_on() && !e.reads_net());
    assert_ne!(e.hash(), Evaluator::default().hash());
    // Under the mix leaf the evaluator's hash folds it.
    let mut m = s;
    set(&mut m, "leaf", word("mix")).unwrap();
    keys::check(&m).unwrap();
    let mut u = m;
    set(&mut u, "prior", word("uniform")).unwrap();
    assert_ne!(m.eval.resolve().hash(), u.eval.resolve().hash());
    // The flat strategy has no prior.
    let mut f = s;
    keys::set(&mut f, Section::Search, "strategy", &word("flat")).unwrap();
    let (k, m) = keys::check(&f).unwrap_err();
    assert!(k == "prior" && m.contains("flat"), "{m}");
}

/// CR 104.2a: a two-seat game scored by a net leaf gives absent seats zero and
/// sums to one pot over the two live seats; four-seat results stay identical.
#[test]
fn two_seat_net_leaf_scores_only_in_game_seats() {
    let path = file("two-seat-net", &test_net(7, 4, None));
    let mut s = Settings::DEFAULT;
    set(&mut s, "leaf", word("mix")).unwrap();
    set(&mut s, "net", word(&path)).unwrap();
    set(&mut s, "signals", word("net:value")).unwrap();
    set(&mut s, "weights", Value::Row(vec![64])).unwrap();
    keys::check(&s).unwrap();
    let mut eval = s.eval.resolve();

    let mut g = Box::new(lay::Store::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(19));
    let mut d = Box::new(lay::Derived::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let deck = [1u16; 10];
    let decks: [&[u16]; 2] = [&deck, &deck];
    let setup = Setup {
        decks: &decks,
        life: 20,
        format: 0,
    };
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &NoProgram, &mut *x);
        let mut log = ();
        let mut cx =
            Ctx::<NoJournal, (), lay::Store, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        game::start(&mut cx, &setup).expect("two-seat start");
    }
    for seat in 0..2u8 {
        let v = eval.value(&mut g, &mut d, &NoProgram, &mut x, seat);
        assert_eq!((v[2], v[3]), (0, 0), "seat {seat}: absent seats: {v:?}");
        assert!(v[0] > 0 && v[1] > 0, "seat {seat}: {v:?}");
        assert!((POT - 1..=POT).contains(&(v[0] + v[1])), "seat {seat}: {v:?}");
    }

    // Four-seat store: `n_seats = 4` matches `n_seats = 0` bit for bit.
    let mut g4 = Box::new(lay::Store::EMPTY);
    for (i, life) in [10, 20, 30, 40].into_iter().enumerate() {
        g4.seats[i].life = life;
    }
    let z = eval.value(&mut g4, &mut d, &NoProgram, &mut x, 0);
    g4.header.seat_fields[offset_of!(SeatHeader, n_seats)] = 4;
    let four = eval.value(&mut g4, &mut d, &NoProgram, &mut x, 0);
    assert_eq!(z, four, "four-seat net leaf must stay byte-identical");
}

/// A net that reads card keys is refused at set-up by a searcher given no
/// keys, rather than playing with every card unknown; one that reads none is
/// taken.
#[test]
fn a_net_that_reads_card_keys_needs_them() {
    use gx_encode::facts::CardFacts;
    use gx_infer::mlp::{Dims, test_net_dims};
    use gx_search::sim::flat::Searcher;
    let keyed = Dims {
        cards: 64,
        opts: 16,
        ..Dims::V1
    };
    let set_up = |dims: Dims, facts: Option<CardFacts>| {
        let net = Net::from_bytes(&test_net_dims(3, 4, dims, None), Level::SCALAR).expect("loads");
        assert_eq!(net.reads_keys(), dims.keyed());
        let mut s = Settings::DEFAULT;
        s.eval.set_net(Some(net));
        set(&mut s, "signals", word("net:value")).expect("a head");
        std::panic::catch_unwind(core::panic::AssertUnwindSafe(|| {
            let mut e = s.eval.resolve();
            if let Some(f) = facts {
                e = e.with_facts(f.into());
            }
            let _ = Searcher::new(&NoProgram).with_eval(e);
        }))
        .is_ok()
    };
    let facts = || CardFacts::build(&NoProgram, 2);
    assert!(set_up(Dims::V1, None));
    assert!(!set_up(keyed, None));
    assert!(!set_up(keyed, Some(facts())), "facts without keys");
    let keys = facts().with_keys(&[7, 8]).expect("keys");
    assert!(set_up(keyed, Some(keys)));
}

/// `normalise = "direct"` on a net leaf: the two live seats sum to the pot,
/// absent seats read 0, it moves the value off the `shares` read, a material
/// signal is refused, and a finished game is still the rule.
#[test]
fn direct_net_leaf() {
    let path = file("direct-net", &test_net(7, 4, None));
    let mut s = Settings::DEFAULT;
    set(&mut s, "leaf", word("mix")).unwrap();
    set(&mut s, "net", word(&path)).unwrap();
    set(&mut s, "signals", word("net:value")).unwrap();
    set(&mut s, "weights", Value::Row(vec![64])).unwrap();
    let shares = s.eval.resolve();
    set(&mut s, "normalise", word("direct")).unwrap();
    keys::check(&s).unwrap();
    assert_ne!(s.eval.resolve().hash(), shares.hash());
    let mut eval = s.eval.resolve();
    let mut shares = shares;

    let mut g = Box::new(lay::Store::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(19));
    let mut d = Box::new(lay::Derived::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let deck = [1u16; 10];
    let decks: [&[u16]; 2] = [&deck, &deck];
    let setup = Setup { decks: &decks, life: 20, format: 0 };
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &NoProgram, &mut *x);
        let mut log = ();
        let mut cx =
            Ctx::<NoJournal, (), lay::Store, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        game::start(&mut cx, &setup).expect("two-seat start");
    }
    let v = eval.value(&mut g, &mut d, &NoProgram, &mut x, 0);
    assert_eq!((v[2], v[3]), (0, 0), "{v:?}");
    assert!(v[0] > 0 && v[1] > 0, "{v:?}");
    assert!((POT - 2..=POT).contains(&(v[0] + v[1])), "{v:?}");
    let w = shares.value(&mut g, &mut d, &NoProgram, &mut x, 0);
    assert_ne!(v, w, "direct is not the rounded softmax");

    // A finished game (seat 1 left) is the rule, not the net.
    g.header.seat_fields[offset_of!(SeatHeader, left)] = 0b10;
    let f = eval.value(&mut g, &mut d, &NoProgram, &mut x, 0);
    assert_eq!(f, [POT, 0, 0, 0]);
    assert_eq!(f, shares.value(&mut g, &mut d, &NoProgram, &mut x, 0));

    // A material signal at weight is refused by name.
    let mut m = Settings::DEFAULT;
    set(&mut m, "leaf", word("mix")).unwrap();
    set(&mut m, "net", word(&path)).unwrap();
    set(&mut m, "normalise", word("direct")).unwrap();
    set(&mut m, "signals", word("life,net:value")).unwrap();
    set(&mut m, "weights", Value::Row(vec![1, 64])).unwrap();
    let (_, e) = keys::check(&m).unwrap_err();
    assert!(e.contains("life"), "{e}");
    assert!(set(&mut m, "normalise", word("soft")).is_err());
}

#[test]
fn a_net_with_fewer_value_seats_than_the_game_is_refused_by_name() {
    let mut s = Settings::DEFAULT;
    set(&mut s, "leaf", word("mix")).unwrap();
    set(&mut s, "net", word(&file("seats2", &test_net(6, 2, None)))).unwrap();
    set(&mut s, "signals", word("net:value")).unwrap();
    keys::check(&s).unwrap();
    s.eval.check_seats(2).expect("the game's seats");
    let e = s.eval.check_seats(4).unwrap_err();
    assert!(e.contains("net:value") && e.contains("2 value seats") && e.contains("game has 4"), "{e}");
    // A net head not listed is not read, and a longer head is read over the game's seats.
    set(&mut s, "signals", word("life")).unwrap();
    s.eval.check_seats(4).expect("no net head listed");
    set(&mut s, "net", word(&file("seats4", &test_net(6, 4, None)))).unwrap();
    set(&mut s, "signals", word("net:value")).unwrap();
    s.eval.check_seats(2).expect("a longer head");
}

/// A started two-seat game, and a target decision over twelve listed codes.
fn wide_point() -> (Box<lay::Store>, Box<lay::Derived>, Box<Scratch>, Decision, Vec<u32>) {
    let mut g = Box::new(lay::Store::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(19));
    let mut d = Box::new(lay::Derived::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let deck = [1u16; 10];
    let decks: [&[u16]; 2] = [&deck, &deck];
    let setup = Setup { decks: &decks, life: 20, format: 0 };
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &NoProgram, &mut *x);
    let mut log = ();
    let mut cx =
        Ctx::<NoJournal, (), lay::Store, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
    game::start(&mut cx, &setup).expect("two-seat start");
    let dec = Decision {
        seat: 0,
        answerer: 0,
        kind: DecisionKind::Choose,
        topic: Topic::Target,
        frame: 0,
        count: 1,
        tag: 0,
    };
    let codes = (0..12).map(|i| legal::code(class::CHOOSE, OBJECT_BASE + i)).collect();
    (g, d, x, dec, codes)
}

/// A net prior, with the net's value listed at weight 1 when `value`.
fn prior_eval(value: bool) -> Evaluator {
    let mut s = Settings::DEFAULT;
    set(&mut s, "leaf", word("mix")).unwrap();
    set(&mut s, "net", word(&file(if value { "held-value" } else { "held-prior" }, &test_net(7, 4, None)))).unwrap();
    if value {
        set(&mut s, "signals", word("net:value")).unwrap();
        set(&mut s, "weights", Value::Row(vec![64])).unwrap();
    }
    s.eval.set_prior(Prior::Net);
    keys::check(&s).unwrap();
    s.eval.resolve()
}

/// The candidates' shares from the logits one read held are the shares of a
/// second read, bit for bit, and the second read is not made: one `eval` at
/// a wide decision where the read for the order and the read for the prior
/// were two.
#[test]
fn held_logits_give_the_prior_of_a_second_read() {
    let (mut g, mut d, mut x, dec, codes) = wide_point();
    // Two candidates play code 3: its share is split between them.
    let cands: [u16; 6] = [0, 3, 3, 7, 9, 11];
    let mut twice = prior_eval(false);
    let mut want = [0u32; 6];
    let ask = Ask { dec: &dec, codes: &codes, cands: &cands, out: &mut want };
    twice.prior(&mut g, &mut d, &NoProgram, &mut x, ask).expect("a prior");
    assert_eq!(twice.evals(), 1);

    let mut once = prior_eval(false);
    let at = (&mut *g, &mut *d, &mut *x);
    let logits = once.logits(at, &NoProgram, &dec, &codes, None).expect("logits").to_vec();
    assert_eq!(logits.len(), codes.len());
    let score: Vec<i32> = cands.iter().map(|&c| logits[usize::from(c)]).collect();
    let mut got = [0u32; 6];
    once.prior_scored(&cands, &score, &mut got).expect("shares");
    assert_eq!(got, want);
    assert!(got.iter().all(|&p| p > 0));
    assert_eq!(once.evals(), 1, "the shares cost no read");
}

/// The value heads of the read that scored the codes are the leaf's value,
/// bit for bit, and `value_prior` is the same one `eval` as before.
#[test]
fn held_heads_give_the_leaf_value_of_a_second_read() {
    let (mut g, mut d, mut x, dec, codes) = wide_point();
    let cands: [u16; 4] = [0, 2, 5, 11];
    let mut shared = prior_eval(true);
    let mut want = [0u32; 4];
    let ask = Ask { dec: &dec, codes: &codes, cands: &cands, out: &mut want };
    let (v, r) = shared.value_prior(&mut g, &mut d, &NoProgram, &mut x, 0, ask);
    r.expect("a prior");
    assert_eq!(shared.evals(), 1);

    let mut once = prior_eval(true);
    let mut heads = [[0i64; 4]; 4];
    let at = (&mut *g, &mut *d, &mut *x);
    let logits = once.logits(at, &NoProgram, &dec, &codes, Some(&mut heads)).expect("read").to_vec();
    let at = (&mut *g, &mut *d, &mut *x);
    assert_eq!(once.value_held(at, &NoProgram, 0, &heads), v);
    let score: Vec<i32> = cands.iter().map(|&c| logits[usize::from(c)]).collect();
    let mut got = [0u32; 4];
    once.prior_scored(&cands, &score, &mut got).expect("shares");
    assert_eq!(got, want);
    assert_eq!(once.evals(), 1, "value and prior from the one read");
}

/// A file named again is the net already read, and a file that changed under
/// its name is read again (`Net::load` keeps nets by path, size and time).
#[test]
fn a_net_file_named_twice_is_one_net_and_a_changed_file_is_another() {
    let path = file("by-file", &test_net(5, 4, None));
    let (a, b) = (Net::load(&path).expect("loads"), Net::load(&path).expect("loads"));
    assert_eq!(a.digest(), b.digest());
    std::fs::write(&path, test_net(6, 2, None)).expect("writes");
    let c = Net::load(&path).expect("loads the new file");
    assert_ne!(a.digest(), c.digest());
}
