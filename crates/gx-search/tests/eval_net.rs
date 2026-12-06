//! `[seat.eval] net` and `"net:<head>"` signals (N1, `gx_search::eval::net`):
//! `net = "none"` is today's seat; a net file loads once and labels by its
//! digest, never its path; a listed head binds a net slot at weight 0; every
//! refusal names what it refuses. No card data.

gx_alloc::install!();

use gx_encode::rows::ROWS_2;
use gx_infer::mlp::test_net;
use gx_infer::{Model, Uniform};
use gx_search::eval::{Evaluator, Net, Signal, Spec};
use gx_search::seat::keys::{self, Section, Settings, Value};
use gx_simd::Level;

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
    assert_eq!(Spec::DEFAULT.resolve().hash(), 0xeff5_d0c0_f92a_a25d);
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
    assert_eq!(Spec::DEFAULT.resolve().hash(), 0x0a4b_615a_fc66_d99f);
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
