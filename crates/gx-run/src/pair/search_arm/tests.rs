//! Tests of the search arm names.

use super::*;
use gx_search::sim::leaf::Weights;
use gx_search::sim::{Leaf, Settle};

#[test]
fn names_resolve() {
    assert_eq!(
        config("search-flat"),
        Some(Ok((Kind::Flat, Config::DEFAULT)))
    );
    assert_eq!(
        config("search-tree"),
        Some(Ok((Kind::Tree, Config::DEFAULT)))
    );
    let (k, c) = config("search-flat-16").unwrap().unwrap();
    assert_eq!((k, c.sims, c.walk_cap), (Kind::Flat, 16, 48));
    assert_eq!(c.candidates, Config::DEFAULT.candidates);
    let (k, c) = config("search-tree-400").unwrap().unwrap();
    assert_eq!((k, c.sims, c.walk_cap), (Kind::Tree, 400, 48));
    assert!(!c.tt);
    let (k, c) = config("search-tree-tt").unwrap().unwrap();
    assert_eq!(
        (k, c),
        (
            Kind::Tree,
            Config {
                tt: true,
                ..Config::DEFAULT
            }
        )
    );
    let (k, c) = config("search-tree-tt-80").unwrap().unwrap();
    assert_eq!((k, c.sims, c.walk_cap, c.tt), (Kind::Tree, 80, 48, true));
    assert_eq!(c.candidates, Config::DEFAULT.candidates);
    assert!(config("heuristic").is_none());
    for bad in [
        "search-",
        "search-trees",
        "search-flat-",
        "search-flat-0",
        "search-flat-x",
        "search-flatx",
        "search-flat-tt",
        "search-tree-",
        "search-tree-0",
        "search-tree-+5",
        "search-tree-tt-",
        "search-tree-tt-0",
        "search-tree-tt-+5",
        "search-tree-ttx",
    ] {
        let e = config(bad).unwrap().unwrap_err();
        assert!(e.contains(FORMS), "{bad}: {e}");
    }
}

#[test]
fn knob_suffixes() {
    let (k, c) = config("search-tree-100-skip-opp2-pay3").unwrap().unwrap();
    assert_eq!(k, Kind::Tree);
    assert_eq!(
        c,
        Config {
            sims: 100,
            walk_cap: 48,
            skip_pass: true,
            opponent_limit: 2,
            payment_plans: 3,
            ..Config::DEFAULT
        }
    );
    let (_, c) = config("search-tree-100-opp0").unwrap().unwrap();
    assert_eq!(
        c,
        Config {
            sims: 100,
            walk_cap: 48,
            opponent_nodes: false,
            ..Config::DEFAULT
        }
    );
    let (_, c) = config("search-tree-tt-100").unwrap().unwrap();
    assert_eq!(config("search-tree-100-tt").unwrap().unwrap().1, c);
    let (_, c) = config("search-tree-skip").unwrap().unwrap();
    assert_eq!(
        c,
        Config {
            skip_pass: true,
            ..Config::DEFAULT
        }
    );
    let (_, c) = config("search-tree-100-leaf1-settle").unwrap().unwrap();
    assert_eq!(
        c,
        Config {
            sims: 100,
            walk_cap: 48,
            leaf: Leaf::Played,
            leaf_settle: Settle::Stack,
            ..Config::DEFAULT
        }
    );
    let hb = |n: &str| spec(n).unwrap().map(|(_, c, w)| (c, w));
    let (c, w) = hb("search-tree-100-leaf1-settle-hbot").unwrap();
    assert_eq!(
        (c.sims, c.leaf, c.leaf_settle),
        (100, Leaf::Played, Settle::Stack)
    );
    assert_eq!(w, Walk::Hbot);
    let (c, w) = hb("search-tree-hbot").unwrap();
    assert_eq!((c, w), (Config::DEFAULT, Walk::Hbot));
    let (c, w) = hb("search-tree-tt-100-hbot").unwrap();
    assert!(c.tt && c.sims == 100 && w == Walk::Hbot);
    // SRCH-FLIP2: the default tree arm settles its leaves and walks with hbot;
    // the flat strategy keeps the heuristic walk; the earlier arms have names.
    assert_eq!(Config::DEFAULT.leaf_settle, Settle::Stack);
    assert_eq!(hb("search-tree-100").unwrap().1, Walk::Hbot);
    assert_eq!(hb("search-tree").unwrap(), (Config::DEFAULT, Walk::Hbot));
    assert_eq!(hb("search-flat-100").unwrap().1, Walk::Heuristic);
    assert_eq!(hb("search-tree-100-settle-hbot"), hb("search-tree-100"));
    let (c, w) = hb("search-tree-100-nosettle-heuristic").unwrap();
    assert_eq!((c.leaf_settle, w), (Settle::None, Walk::Heuristic));
    assert_eq!(hb("search-tree-100-heuristic").unwrap().1, Walk::Heuristic);
    assert_eq!(
        hb("search-tree-100-nosettle").unwrap().0.leaf_settle,
        Settle::None
    );
    assert_eq!(config("search-tree-100-hbot").unwrap().unwrap().1.sims, 100);
    // S2: held worlds, world seeds and resume, after the walk.
    let (c, w) = hb("search-tree-100-settle-hbot-held8-wseed-resume256").unwrap();
    assert_eq!(
        (c.worlds, c.world_seeds, c.node_cache, w),
        (8, true, 256, Walk::Hbot)
    );
    assert_eq!(
        hb("search-tree-25-held4").unwrap().0,
        Config {
            sims: 25,
            walk_cap: 48,
            worlds: 4,
            ..Config::DEFAULT
        }
    );
    assert!(hb("search-tree-25-wseed").unwrap().0.world_seeds);
    let (c, _) = hb("search-tree-25-held4-wseed").unwrap();
    assert_eq!((c.worlds, c.world_seeds, c.node_cache), (4, true, 256));
    let (c, _) = hb("search-tree-25-held4-wseed[node_cache=0]").unwrap();
    assert_eq!((c.worlds, c.world_seeds, c.node_cache), (4, true, 0));
    for bad in [
        "search-tree-25-resume8",
        "search-tree-25-held4-resume8",
        "search-tree-25-wseed-resume8",
        "search-tree-25-wseed-held4",
        "search-tree-25-held0",
        "search-tree-25-held65",
        "search-tree-25-held4-wseed-resume0",
        "search-tree-25-held4-wseed-resume257",
        "search-tree-25-held4-held4",
    ] {
        assert!(config(bad).unwrap().is_err(), "{bad}");
    }
    let (_, c) = config("search-tree-100-pay2-settle").unwrap().unwrap();
    assert!(c.payment_plans == 2 && c.leaf_settle == Settle::Stack && c.leaf == Leaf::Played);
    let (_, c) = config("search-tree-100-tt-skip-opp6-pay1")
        .unwrap()
        .unwrap();
    assert!(c.tt && c.skip_pass && c.opponent_limit == 6 && c.payment_plans == 1);
    // A weight row is an arm (LEAF-1): the plain row and the played one
    // before mana sources were weighed by their numbers, and a row no named
    // leaf has. A `-w` row is a whole row: mana sources 0 unless a block
    // writes `leaf_mana` (C38a).
    let row = |n: &str| config(n).unwrap().unwrap().1.leaf.weights();
    let material = Weights {
        mana: 0,
        ..Weights::PLAYED
    };
    assert_eq!(row("search-tree-100-w1.2.1.1.2"), Weights::PLAIN);
    assert_eq!(row("search-tree-100-w1.2.3.1.2-settle"), material);
    assert_eq!(row("search-tree-100-leaf1"), Weights::PLAYED);
    assert_eq!(
        row("search-tree-100-w1.2.3.1.2[leaf_mana=3]"),
        Weights::PLAYED
    );
    assert_eq!(row("search-tree-100[leaf_mana=0]"), material);
    // A sixth entry weighs a spell on the stack (LEAF-3); left out, it is 0.
    assert_eq!(row("search-tree-100-w1.2.3.1.2.2"), Weights::COUNTED);
    assert_eq!(row("search-tree-100-w1.2.3.1.2.0"), material);
    let (_, c) = config("search-tree-100-w1.0.3.1.2-settle")
        .unwrap()
        .unwrap();
    assert_eq!(
        (c.leaf, c.leaf_settle),
        (
            Leaf::Weighted(Weights {
                hand: 0,
                ..material
            }),
            Settle::Stack
        )
    );
    for bad in [
        "search-tree-100-w",
        "search-tree-100-w1.2.3.1",
        "search-tree-100-w1.2.3.1.-2",
        "search-tree-100-w1.2.100.1.2",
        "search-tree-100-w1.2.3.1.2.2.0",
        "search-tree-100-w1.2.3.1.2.100",
        "search-tree-100-w1.2.3.1.2.",
        "search-tree-100-leaf1-w1.2.3.1.2",
        "search-tree-100-settle-w1.2.3.1.2",
        "search-flat-100-w1.2.3.1.2",
        "search-tree-100-opp2-skip",
        "search-tree-100-skip-tt",
        "search-tree-100-opp7",
        "search-tree-100-opp",
        "search-tree-100-opp+2",
        "search-tree-100-pay0",
        "search-tree-100-pay4",
        "search-tree-100-pay2-opp2",
        "search-tree-100-skip-skip",
        "search-tree-100-settle-leaf1",
        "search-tree-100-leaf1-leaf1",
        "search-tree-100-settle-settle",
        "search-tree-100-leaf2",
        "search-tree-100-hbot-settle",
        "search-tree-100-hbot-hbot",
        "search-tree-100-heuristic-nosettle",
        "search-tree-100-hbot-heuristic",
        "search-tree-100-settle-nosettle",
        "search-flat-100-nosettle",
        "search-flat-100-heuristic",
        "search-tree-100-hbot-leaf1",
        "search-tree-100-hbots",
        "search-flat-100-hbot",
        "search-flat-hbot",
        "search-flat-100-leaf1",
        "search-flat-100-settle",
        "search-flat-100-skip",
        "search-flat-100-opp2",
        "search-flat-100-pay2",
    ] {
        let e = config(bad).unwrap().unwrap_err();
        assert!(e.contains(FORMS), "{bad}: {e}");
    }
}

/// C03: a block of keys reads through the one key table to what the suffixes
/// name; `search-fast` is `search-tree-25`; `--defaults` go first in a block.
#[test]
fn key_blocks_and_defaults() {
    let same = |a: &str, b: &str| assert_eq!(spec(a), spec(b), "{a} against {b}");
    for n in [
        "search-flat",
        "search-flat-16",
        "search-tree",
        "search-tree-400",
        "search-tree-tt-80",
        "search-tree-100-skip-opp2-pay3",
        "search-tree-100-opp0",
        "search-tree-100-leaf1-settle-hbot",
        "search-tree-100-nosettle-heuristic",
        "search-tree-100-w1.0.3.1.2-settle",
        "search-tree-100-w1.2.3.1.2.2",
    ] {
        same(n, &format!("{n}[]"));
        same(n, &with_defaults(n, Some("lists=exact;base=engine")));
    }
    same(
        "search-tree-100[skip_pass=true;opponent_limit=2;payment_plans=3]",
        "search-tree-100-skip-opp2-pay3",
    );
    same(
        "search-tree-100[opponent_nodes=false]",
        "search-tree-100-opp0",
    );
    same("search-tree-100[tt=true]", "search-tree-100-tt");
    // A `-w` row is whole (mana sources 0); `leaf_weights` keeps `leaf_mana`.
    same(
        "search-tree-100[leaf_weights=1.2.1.1.-2;leaf_mana=0]",
        "search-tree-100-w1.2.1.1.2",
    );
    same(
        "search-tree-100[leaf_weights=1.2.1.1.-2]",
        "search-tree-100-w1.2.1.1.2[leaf_mana=3]",
    );
    same(
        "search-tree-100[walk=heuristic;leaf_settle=none]",
        "search-tree-100-nosettle-heuristic",
    );
    same("search-fast", "search-tree-25");
    same("search-fast-tt-skip", "search-tree-25-tt-skip");
    let (_, c, _) = spec("search-tree[preset=fast]").unwrap().unwrap();
    assert_eq!((c.sims, c.walk_cap), (25, Config::DEFAULT.walk_cap));
    let d = with_defaults("search-tree-25[sims=40]", Some("sims=30;tt=true"));
    assert_eq!(d, "search-tree-25[sims=30;tt=true;sims=40]");
    let (_, c, _) = spec(&d).unwrap().unwrap();
    assert!(
        c.sims == 40 && c.tt,
        "the arm's own block overrides the defaults"
    );
    assert_eq!(with_defaults("hbot", Some("sims=30")), "hbot");
    for bad in [
        "search-tree[strategy=flat]",
        "search-flat[walk=hbot]",
        "search-tree[simz=1]",
        "search-tree[sims=0]",
        "search-tree[lists=inferred]",
        "search-tree[fpu=1.5]",
        "search-tree[sims=8",
        "search-fast-25",
    ] {
        assert!(spec(bad).unwrap().is_err(), "{bad}");
    }
    let e = spec("search-tree[lists=inferred]").unwrap().unwrap_err();
    assert!(e.contains("not built yet"), "{e}");
}

/// C07: `-turns<N>` is the turn horizon in `-settle`'s place, under the
/// default `settle_cap`; every other field is the arm without it.
#[test]
fn turns_suffix_is_the_turn_horizon() {
    let hb = |n: &str| spec(n).unwrap().map(|(_, c, w)| (c, w));
    let (base, walk) = hb("search-tree-25").unwrap();
    for n in 1..=8u8 {
        let (c, w) = hb(&format!("search-tree-25-turns{n}")).unwrap();
        let want = Config {
            leaf_settle: Settle::Turns(n),
            ..base
        };
        assert_eq!((c, w), (want, walk));
        assert_eq!(c.settle_budget(48), 160 * u32::from(n));
    }
    // `drop_in_force` (#4870) is a block key only, off unless written.
    assert!(!hb("search-tree-100").unwrap().0.drop_in_force);
    assert!(
        hb("search-tree-100[drop_in_force=true]")
            .unwrap()
            .0
            .drop_in_force
    );
    let (c, w) = hb("search-tree-100-skip-turns2-heuristic-held4").unwrap();
    assert_eq!(
        (c.leaf_settle, c.skip_pass, c.worlds, w),
        (Settle::Turns(2), true, 4, Walk::Heuristic)
    );
    for bad in [
        "search-tree-25-turns0",
        "search-tree-25-turns9",
        "search-tree-25-turns",
        "search-tree-25-turns+1",
        "search-tree-25-settle-turns1",
        "search-tree-25-turns1-nosettle",
        "search-tree-25-hbot-turns1",
        "search-flat-25-turns1",
    ] {
        let e = config(bad).unwrap().unwrap_err();
        assert!(e.contains(FORMS), "{bad}: {e}");
    }
    let same = |a: &str, b: &str| assert_eq!(spec(a), spec(b), "{a} against {b}");
    same("search-fast-turns2", "search-tree-25[leaf_settle=turns:2]");
    let (_, c, _) = spec("search-fast-turns1[settle_cap=40]").unwrap().unwrap();
    assert_eq!((c.leaf_settle, c.settle_budget(0)), (Settle::Turns(1), 40));
}

/// `b` written to a file of the test's own, its path.
fn net_file(name: &str, b: &[u8]) -> String {
    let dir = std::env::var("TEST_TMPDIR").map_or_else(|_| std::env::temp_dir(), Into::into);
    let p = dir.join(format!("gx-run-arm-net-{}-{name}", std::process::id()));
    std::fs::write(&p, b).expect("writes");
    p.to_string_lossy().into_owned()
}

/// N1b: a block takes the `[seat.eval]` keys through the key table, checked
/// together; the arm is labelled by its evaluator's parts, a net by its
/// digest, never its path; a name without them is its own label.
#[test]
fn eval_blocks_label_by_hash_and_digest() {
    use gx_search::eval::Spec;
    let n = |s: &str| named(s).unwrap().unwrap();
    for plain in [
        "search-tree-25",
        "search-fast",
        "search-tree-25[leaf_mana=3]",
        "search-tree-100-tt[sims=40;lists=exact]",
    ] {
        let a = n(plain);
        assert_eq!((a.label.as_str(), a.eval), (plain, Spec::DEFAULT));
    }
    // The default spec written out is the default: `leaf=mix` alone.
    let all = "signals=life,hand,permanents,stats,commander,stack,mana;weights=1.2.3.1.-2.0.3";
    let a = n(&format!("search-tree-25[leaf=mix;{all}]"));
    assert_eq!(
        (a.label.as_str(), a.eval),
        ("search-tree-25[leaf=mix]", Spec::DEFAULT)
    );
    assert_eq!(a.cfg.leaf, Leaf::Mix);
    assert_eq!(n("search-tree-25[leaf=played]").label, "search-tree-25");
    // Another spec: the other parts as written, then its hash.
    let a = n("search-tree-25[leaf=mix;sims=40;signals=life,hand,stack;weights=1.2.5]");
    let h = a.eval.resolve().hash();
    assert_eq!(
        a.label,
        format!("search-tree-25[sims=40;leaf=mix;eval={h:016x}]")
    );
    assert_eq!(a.cfg.sims, 40);
    assert_eq!(a.eval.resolve().weights(), [1, 2, 0, 0, 0, 5, 0]);
    // A net by its digest; a lone weight is a row of one.
    let path = net_file("t7", &gx_infer::mlp::test_net(7, 4, None));
    let a = n(&format!(
        "search-tree-25[leaf=mix;net={path};signals=net:value,stack,commander;weights=64.0.0]"
    ));
    let d = a.eval.net().expect("a net").digest();
    let h = a.eval.resolve().hash();
    assert_eq!(
        a.label,
        format!("search-tree-25[leaf=mix;eval={h:016x};net={d:016x}]")
    );
    assert!(!a.label.contains("gx-run-arm-net"), "a path in the label");
    assert_eq!(a.eval.resolve().net_weights(), [64, 0, 0, 0]);
    let one = n(&format!(
        "search-tree-25[leaf=mix;net={path};signals=net:value;weights=64]"
    ));
    assert_eq!(one.eval.resolve().net_weights(), [64, 0, 0, 0]);
    // A net listed at weight 0 is not the default spec: its own label.
    let z = n(&format!(
        "search-tree-25[leaf=mix;net={path};signals=life,hand,permanents,stats,commander,stack,mana,net:value]"
    ));
    assert_ne!(z.label, "search-tree-25[leaf=mix]");
    // Refusals, each by the key it blames.
    for (bad, says) in [
        ("search-tree-25[signals=life,hand,stack]", "`leaf`"),
        ("search-tree-25[leaf=mix;weights=1.2.3]", "`weights`"),
        (
            "search-tree-25[leaf=mix;signals=life,net:value]",
            "net = PATH",
        ),
        ("search-tree-25[leaf=mix;signals=life,clock]", "clock"),
        ("search-tree-25[leaf=mix;belief=exact]", "not built yet"),
        ("search-tree-25[leaf=mix;net=/nonexistent/net.gxnet]", "net"),
        ("search-tree-25[leaf=mix;weights=1000.0.0]", "-999..=999"),
    ] {
        let e = named(bad).unwrap().unwrap_err();
        assert!(e.contains(says), "{bad}: {e}");
    }
    let e = named(&format!(
        "search-tree-25[leaf=mix;net={path};signals=life,net:clock]"
    ))
    .unwrap()
    .unwrap_err();
    assert!(e.contains("net:clock"), "{e}");
    let e = named(&format!("search-flat-10[net={path};prior=net]"))
        .unwrap()
        .unwrap_err();
    assert!(e.contains("flat strategy has none"), "{e}");
}

#[test]
fn attack_focus_is_a_key_and_off_by_default() {
    let on = spec("search-tree-100[attack_focus=true]")
        .unwrap()
        .unwrap()
        .1;
    let off = spec("search-tree-100").unwrap().unwrap().1;
    assert!(on.attack_focus && !off.attack_focus);
    assert_eq!(
        spec("search-tree-100[attack_focus=false]"),
        spec("search-tree-100")
    );
}
