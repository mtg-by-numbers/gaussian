use super::*;
use crate::eval::Signal;

/// No key is listed twice in one section, and every key at its default
/// leaves the settings and the label as they were.
#[test]
fn keys_are_unique_and_defaults_change_nothing() {
    for (i, k) in KEYS.iter().enumerate() {
        let first = KEYS
            .iter()
            .position(|f| (f.section, f.name) == (k.section, k.name));
        assert_eq!(first, Some(i), "{} is listed twice", k.name);
    }
    let mut s = Settings::DEFAULT;
    for (name, v) in [
        ("sims", Value::Int(100)),
        ("leaf_weights", Value::Row(vec![1, 2, 3, 1, -2])),
        ("fpu", Value::Int(0)),
        ("discount", Value::Decimal(1.0)),
    ] {
        set(&mut s, Search, name, &v).unwrap();
    }
    for (name, w) in [("base", "engine"), ("fallback", "walk"), ("lists", "exact")] {
        set(&mut s, Seat, name, &Value::Word(w.into())).unwrap();
    }
    assert_eq!(label("search", &s), "search");
    assert_eq!(s.config.leaf.weights(), Weights::PLAYED);
    let e = set(&mut s, Seat, "lists", &Value::Word("inferred".into())).unwrap_err();
    assert!(e.contains("not built yet"), "{e}");
    set(&mut s, Seat, "preset", &Value::Word("fast".into())).unwrap();
    assert_eq!(label("search", &s), "search[sims=25]");
    assert!(set(&mut s, Seat, "preset", &Value::Word("slow".into())).is_err());
}

/// C07: `leaf_settle = "turns:N"` is the turn horizon under its own cap,
/// `settle_cap` (160 a boundary, ignored by the other modes), and the
/// earlier modes read and label as before.
#[test]
fn turn_horizon_keys() {
    let w = |t: &str| Value::Word(t.into());
    let mut s = Settings::DEFAULT;
    for (t, mode, l) in [
        ("none", Settle::None, "search[leaf_settle=none]"),
        ("turn", Settle::Turn, "search[leaf_settle=turn]"),
        ("stack", Settle::Stack, "search"),
        ("turns:1", Settle::Turns(1), "search[leaf_settle=turns:1]"),
        ("turns:8", Settle::Turns(8), "search[leaf_settle=turns:8]"),
    ] {
        set(&mut s, Search, "leaf_settle", &w(t)).unwrap();
        assert_eq!(
            (s.config.leaf_settle, label("search", &s).as_str()),
            (mode, l)
        );
    }
    for t in [
        "turns:0", "turns:9", "turns:", "turns:02", "turns", "turnss",
    ] {
        assert!(set(&mut s, Search, "leaf_settle", &w(t)).is_err(), "{t}");
    }
    set(&mut s, Search, "leaf_settle", &w("turns:2")).unwrap();
    set(&mut s, Search, "settle_cap", &Value::Int(160)).unwrap();
    assert_eq!(
        s.config,
        Config {
            leaf_settle: Settle::Turns(2),
            ..D
        }
    );
    assert_eq!(
        s.config.settle_budget(250),
        320,
        "its own cap, not the walk's"
    );
    set(&mut s, Search, "settle_cap", &Value::Int(40)).unwrap();
    assert_eq!(
        label("search", &s),
        "search[leaf_settle=turns:2;settle_cap=40]"
    );
    assert!(set(&mut s, Search, "settle_cap", &Value::Int(0)).is_err());
    for mode in [Settle::None, Settle::Stack, Settle::Turn] {
        let c = Config {
            leaf_settle: mode,
            settle_cap: 1,
            ..D
        };
        assert_eq!(c.settle_budget(250), D.walk_cap - 250, "{mode:?}");
        assert_eq!(c.settle_budget(300), 0, "{mode:?}");
    }
}

fn word(w: &str) -> Value {
    Value::Word(w.into())
}

/// C21: `[seat.eval]` at its defaults is today's seat; `leaf = "mix"`
/// with the default spec is labelled `leaf=mix` and resolves to the
/// default evaluator; a written spec adds its hash; the keys refuse
/// what the README refuses.
#[test]
fn eval_keys_resolve_and_refuse() {
    let all = Signal::ALL.map(|g| g.name().to_owned()).to_vec();
    let mut s = Settings::DEFAULT;
    for (k, v) in [
        ("leaf", word("played")),
        ("mixer", word("fixed")),
        ("normalise", word("shares")),
        ("signals", Value::Words(all)),
        ("weights", Value::Row(vec![1, 2, 3, 1, -2, 0, 3])),
    ] {
        set(&mut s, Eval, k, &v).unwrap();
    }
    check(&s).unwrap();
    assert_eq!(s, Settings::DEFAULT);
    assert_eq!(label("search", &s), "search");
    set(&mut s, Eval, "leaf", &word("mix")).unwrap();
    assert_eq!(s.config.leaf, Leaf::Mix);
    assert_eq!(s.eval.resolve(), crate::eval::Evaluator::default());
    assert_eq!(label("search", &s), "search[leaf=mix]");
    set(&mut s, Eval, "signals", &word("life,hand")).unwrap();
    assert_eq!(check(&s).unwrap_err().0, "weights");
    set(&mut s, Eval, "weights", &Value::Row(vec![1, 2])).unwrap();
    check(&s).unwrap();
    let l = label("search", &s);
    assert!(
        l.starts_with("search[leaf=mix;eval=") && l.len() == 38,
        "{l}"
    );
    assert!(set(&mut s, Eval, "signals", &word("life,clock")).is_err());
    assert!(set(&mut s, Eval, "signals", &word("life,life")).is_err());
    assert!(set(&mut s, Eval, "weights", &Value::Row(vec![1000])).is_err());
    let e = set(&mut s, Eval, "mixer", &word("phase")).unwrap_err();
    assert!(e.contains("not built yet"), "{e}");
    // The spec is read under `mix` only.
    set(&mut s, Eval, "leaf", &word("played")).unwrap();
    assert_eq!(check(&s).unwrap_err().0, "leaf");
    // `leaf_weights` is the played leaf's row: refused beside `mix`.
    let mut s = Settings::DEFAULT;
    set(
        &mut s,
        Search,
        "leaf_weights",
        &Value::Row(vec![1, 2, 1, 1, -2]),
    )
    .unwrap();
    assert!(set(&mut s, Eval, "leaf", &word("mix")).is_err());
    let mut s = Settings::DEFAULT;
    set(&mut s, Eval, "leaf", &word("mix")).unwrap();
    set(
        &mut s,
        Search,
        "leaf_weights",
        &Value::Row(vec![1, 2, 3, 1, -2]),
    )
    .unwrap();
    assert!(
        set(
            &mut s,
            Search,
            "leaf_weights",
            &Value::Row(vec![1, 2, 1, 1, -2])
        )
        .is_err()
    );
    assert_eq!(s.config.leaf, Leaf::Mix);
}

/// C38a and the leaf-mana flip: the default evaluator reads `mana` at 3
/// (a spec of the first six signals keeps the hash the default had
/// before), `leaf_mana` is the played row's mana weight (3 by default),
/// labelled through the row when it is not 3, kept by `leaf_weights` and,
/// beside `leaf = "mix"`, refused off its default, where `[seat.eval]`
/// weighs `mana` instead.
#[test]
fn mana_is_the_default_and_an_arm() {
    assert_eq!(Spec::DEFAULT.resolve().hash(), 0x68fd_0ad0_ba8b_4f04);
    let mut six = Spec::DEFAULT;
    six.set_signals(&Signal::ALL[..6]).unwrap();
    assert_eq!(six.resolve().hash(), 0x25c4_9f92_0915_434e);
    let mut two = Spec::DEFAULT;
    two.set_signals(&[Signal::Life, Signal::Hand]).unwrap();
    assert_eq!(two.resolve().hash(), 0x6969_2e21_fee0_7309);
    assert_eq!(Weights::PLAYED.mana, 3);
    let mut s = Settings::DEFAULT;
    set(&mut s, Search, "leaf_mana", &Value::Int(3)).unwrap();
    assert_eq!(
        (s, label("search", &s).as_str()),
        (Settings::DEFAULT, "search")
    );
    set(&mut s, Search, "leaf_mana", &Value::Int(0)).unwrap();
    assert_eq!(s.config.leaf.weights().mana, 0);
    assert_eq!(label("search", &s), "search[leaf_weights=1.2.3.1.-2.0.0]");
    set(&mut s, Search, "leaf_mana", &Value::Int(2)).unwrap();
    assert_eq!(label("search", &s), "search[leaf_weights=1.2.3.1.-2.0.2]");
    let plain = Value::Row(vec![1, 2, 1, 1, -2]);
    set(&mut s, Search, "leaf_weights", &plain).unwrap();
    let w = s.config.leaf.weights();
    assert!(w.mana == 2 && w.permanents == 1);
    assert!(set(&mut s, Search, "leaf_mana", &Value::Int(100)).is_err());
    assert!(set(&mut s, Eval, "leaf", &word("mix")).is_err());
    let mut m = Settings::DEFAULT;
    set(&mut m, Eval, "leaf", &word("mix")).unwrap();
    set(&mut m, Search, "leaf_mana", &Value::Int(3)).unwrap();
    assert!(set(&mut m, Search, "leaf_mana", &Value::Int(2)).is_err());
    assert_eq!(m.eval.resolve().weights()[Signal::Mana as usize], 3);
    assert_eq!(label("search", &m), "search[leaf=mix]");
    let six = word("life,hand,permanents,stats,commander,stack");
    set(&mut m, Eval, "signals", &six).unwrap();
    let l = label("search", &m);
    assert_eq!(l, "search[leaf=mix;eval=25c49f920915434e]");
}

#[test]
fn prior_temp_and_mix_keys() {
    let mut s = Settings::DEFAULT;
    set(&mut s, Eval, "prior_temp", &Value::Decimal(1.0)).unwrap();
    set(&mut s, Eval, "prior_mix", &Value::Decimal(0.0)).unwrap();
    assert_eq!(s, Settings::DEFAULT);
    assert_eq!(label("search", &s), "search");

    assert!(set(&mut s, Eval, "prior_temp", &Value::Decimal(0.05)).is_err());
    assert!(set(&mut s, Eval, "prior_temp", &Value::Decimal(101.0)).is_err());
    assert!(set(&mut s, Eval, "prior_mix", &Value::Decimal(-0.1)).is_err());
    assert!(set(&mut s, Eval, "prior_mix", &Value::Decimal(1.1)).is_err());

    set(&mut s, Eval, "prior_temp", &Value::Decimal(2.5)).unwrap();
    set(&mut s, Eval, "prior_mix", &Value::Decimal(0.25)).unwrap();
    assert_eq!(s.eval.prior_temp(), 163_840);
    assert_eq!(s.eval.prior_mix(), 16_384);
    assert_eq!(
        label("search", &s),
        "search[prior_temp_q16=163840;prior_mix_q16=16384]"
    );
}

#[test]
fn selfplay_knobs_temp_noise_and_sims_pool_keys() {
    let mut s = Settings::DEFAULT;
    // Defaults leave settings and label unchanged.
    set(&mut s, Search, "temp", &Value::Decimal(0.0)).unwrap();
    set(&mut s, Search, "noise", &Value::Decimal(0.0)).unwrap();
    set(&mut s, Search, "sims_pool", &Value::Word(String::new())).unwrap();
    assert_eq!(s, Settings::DEFAULT);
    assert_eq!(label("search", &s), "search");

    // Out-of-range values are rejected.
    assert!(set(&mut s, Search, "temp", &Value::Decimal(-0.1)).is_err());
    assert!(set(&mut s, Search, "temp", &Value::Decimal(10.5)).is_err());
    assert!(set(&mut s, Search, "noise", &Value::Decimal(-0.1)).is_err());
    assert!(set(&mut s, Search, "noise", &Value::Decimal(1.1)).is_err());
    assert!(set(&mut s, Search, "sims_pool", &Value::Word("0/10".into())).is_err());
    assert!(
        set(
            &mut s,
            Search,
            "sims_pool",
            &Value::Word("1/2/3/4/5/6/7/8/9".into())
        )
        .is_err()
    );
    assert!(set(&mut s, Search, "sims_pool", &Value::Word("abc".into())).is_err());
    assert!(set(&mut s, Search, "sims_pool", &Value::Int(0)).is_err());

    // Valid values parse via Value::of_text (as in search[...]) and label cleanly.
    set(&mut s, Search, "temp", &Value::of_text("0.75")).unwrap();
    set(&mut s, Search, "noise", &Value::of_text("0.25")).unwrap();
    set(
        &mut s,
        Search,
        "sims_pool",
        &Value::of_text("25/50/100/250"),
    )
    .unwrap();
    assert_eq!(s.config.temp, 49_152);
    assert_eq!(s.config.noise, 16_384);
    assert_eq!(s.config.sims_pool_len, 4);
    assert_eq!(&s.config.sims_pool[..4], &[25, 50, 100, 250]);
    assert_eq!(
        label("search", &s),
        "search[sims_pool=25/50/100/250;noise_q16=16384;temp_q16=49152]"
    );

    // The noise's concentration and the first-play reduction.
    let mut a = Settings::DEFAULT;
    set(&mut a, Search, "noise_alpha", &Value::of_text("1.0")).unwrap();
    set(&mut a, Search, "fpu", &Value::of_text("0.0")).unwrap();
    assert_eq!(a, Settings::DEFAULT);
    for (k, bad) in [
        ("noise_alpha", 0.0),
        ("noise_alpha", 101.0),
        ("fpu", -0.1),
        ("fpu", 1.1),
    ] {
        assert!(
            set(&mut a, Search, k, &Value::Decimal(bad)).is_err(),
            "{k} {bad}"
        );
    }
    set(&mut a, Search, "noise_alpha", &Value::of_text("0.5")).unwrap();
    set(&mut a, Search, "fpu", &Value::of_text("0.1")).unwrap();
    assert_eq!((a.config.noise_alpha, a.config.fpu), (32_768, 6_554));
    assert_eq!(
        label("search", &a),
        "search[fpu_q16=6554;noise_alpha_q16=32768]"
    );

    // Single-entry sims_pool parses through Value::Int.
    let mut one = Settings::DEFAULT;
    set(&mut one, Search, "sims_pool", &Value::of_text("40")).unwrap();
    assert_eq!(one.config.sims_pool_len, 1);
    assert_eq!(one.config.sims_pool[0], 40);
    assert_eq!(label("search", &one), "search[sims_pool=40]");

    // Urgency key validation and Q16 labeling.
    let mut urg = Settings::DEFAULT;
    set(&mut urg, Search, "urgency", &Value::Decimal(0.0)).unwrap();
    assert_eq!(urg, Settings::DEFAULT);
    assert!(set(&mut urg, Search, "urgency", &Value::Decimal(-0.01)).is_err());
    assert!(set(&mut urg, Search, "urgency", &Value::Decimal(0.51)).is_err());
    set(&mut urg, Search, "urgency", &Value::of_text("0.05")).unwrap();
    assert_eq!(urg.config.urgency, 3_277);
    assert_eq!(label("search", &urg), "search[urgency_q16=3277]");

    // Adaptive confidence-gated budget keys.
    let mut ad = Settings::DEFAULT;
    set(&mut ad, Search, "adapt_fast_sims", &Value::Int(0)).unwrap();
    set(&mut ad, Search, "adapt_top1", &Value::Decimal(0.0)).unwrap();
    assert_eq!(ad, Settings::DEFAULT);
    assert!(set(&mut ad, Search, "adapt_fast_sims", &Value::Int(-1)).is_err());
    assert!(set(&mut ad, Search, "adapt_top1", &Value::Decimal(1.1)).is_err());
    set(&mut ad, Search, "adapt_fast_sims", &Value::of_text("25")).unwrap();
    set(&mut ad, Search, "adapt_top1", &Value::of_text("0.80")).unwrap();
    assert_eq!(ad.config.adapt_fast_sims, 25);
    assert_eq!(ad.config.adapt_top1, 52_429);
    assert_eq!(
        label("search", &ad),
        "search[adapt_fast_sims=25;adapt_top1_q16=52429]"
    );
}

#[test]
fn node_cache_defaults_to_256_and_zero_disables_it() {
    assert_eq!(Config::DEFAULT.node_cache, 256);
    assert_eq!(key(Search, "node_cache").unwrap().default, "256");
    let mut s = Settings::DEFAULT;
    set(&mut s, Search, "node_cache", &Value::Int(256)).unwrap();
    assert_eq!(s.config.node_cache, 256);
    assert!(s.config.world_seeds);
    assert_eq!(label("search", &s), "search");
    set(&mut s, Search, "node_cache", &Value::Int(0)).unwrap();
    assert_eq!(s.config.node_cache, 0);
    assert_eq!(label("search", &s), "search[node_cache=0]");
    set(&mut s, Search, "node_cache", &Value::Int(64)).unwrap();
    assert_eq!(s.config.node_cache, 64);
    assert_eq!(label("search", &s), "search[node_cache=64]");
}

#[test]
fn worlds_arms_the_node_cache_and_keeps_one_label() {
    let mut a = Settings::DEFAULT;
    set(&mut a, Search, "worlds", &Value::Int(4)).unwrap();
    assert!(a.config.world_seeds);
    let mut b = Settings::DEFAULT;
    set(&mut b, Search, "worlds", &Value::Int(4)).unwrap();
    set(&mut b, Search, "node_cache", &Value::Int(256)).unwrap();
    assert_eq!(a, b);
    assert_eq!(label("search", &a), label("search", &b));
    let mut c = Settings::DEFAULT;
    set(&mut c, Search, "worlds", &Value::Int(0)).unwrap();
    assert!(!c.config.world_seeds);
    set(&mut b, Search, "node_cache", &Value::Int(0)).unwrap();
    assert_ne!(label("search", &a), label("search", &b));
    assert_eq!(b.config.node_cache, 0);
}

#[test]
fn base_prior_keys_validate_label_and_hash() {
    let mut s = Settings::DEFAULT;
    assert_eq!(s.eval.prior_base(), 45_875);
    check(&s).unwrap();
    let default_hash = Spec::DEFAULT.resolve().hash();
    assert_eq!(label("search", &s), "search");
    // Written as the default's own value, it is the default.
    set(&mut s, Eval, "base_prior_own", &Value::Decimal(0.7)).unwrap();
    assert_eq!(
        (s, label("search", &s).as_str()),
        (Settings::DEFAULT, "search")
    );
    // Off is labelled, and its hash is not the default's.
    set(&mut s, Eval, "base_prior_own", &Value::Decimal(0.0)).unwrap();
    set(&mut s, Eval, "base_prior_opp", &Value::Decimal(0.0)).unwrap();
    check(&s).unwrap();
    assert_eq!(label("search", &s), "search[base_prior_own_q16=0]");
    assert_ne!(s.eval.resolve().hash(), default_hash);
    let off_hash = s.eval.resolve().hash();
    for k in ["base_prior_own", "base_prior_opp"] {
        for bad in [
            Value::Decimal(-0.1),
            Value::Decimal(1.1),
            Value::Decimal(f64::NAN),
            word("0.7"),
        ] {
            assert!(set(&mut s, Eval, k, &bad).is_err(), "{k}={bad}");
        }
    }
    set(&mut s, Eval, "base_prior_own", &Value::Decimal(0.5)).unwrap();
    check(&s).unwrap();
    assert_eq!((s.eval.prior_base(), s.eval.prior_base_opp()), (32_768, 0));
    assert_eq!(label("search", &s), "search[base_prior_own_q16=32768]");
    let own_hash = s.eval.resolve().hash();
    assert!(own_hash != default_hash && own_hash != off_hash);
    let mut opp = Settings::DEFAULT;
    set(&mut opp, Eval, "base_prior_opp", &Value::Decimal(0.7)).unwrap();
    check(&opp).unwrap();
    assert_eq!(
        (opp.eval.prior_base(), opp.eval.prior_base_opp()),
        (45_875, 45_875)
    );
    assert_eq!(label("search", &opp), "search[base_prior_opp_q16=45875]");
    let opp_hash = opp.eval.resolve().hash();
    assert!(opp_hash != default_hash && opp_hash != own_hash);
    set(&mut s, Eval, "base_prior_opp", &Value::Decimal(0.25)).unwrap();
    check(&s).unwrap();
    assert_eq!(
        label("search", &s),
        "search[base_prior_own_q16=32768;base_prior_opp_q16=16384]"
    );
    let both_hash = s.eval.resolve().hash();
    assert!(both_hash != own_hash && both_hash != opp_hash);
    set(&mut s, Eval, "leaf", &word("mix")).unwrap();
    check(&s).unwrap();
    assert!(label("search", &s).contains(&format!("eval={both_hash:016x}")));
    set(&mut s, Eval, "base_prior_own", &Value::Int(1)).unwrap();
    assert_eq!(s.eval.prior_base(), ONE as u32);
    set(&mut s, Eval, "base_prior_own", &Value::Int(0)).unwrap();
    set(&mut s, Eval, "base_prior_opp", &Value::Int(0)).unwrap();
    assert_eq!(s.eval.resolve().hash(), off_hash);
    // The played leaf is `mix` at the default evaluator, and no hash of the
    // earlier default (share 0, not folded) is reused for the new one.
    assert_ne!(default_hash, 0xeff5_d0c0_f92a_a25d);
}

/// `cand_order = "net"` sets the order, labels the arm, and `"key"` is the
/// default and leaves the label alone.
#[test]
fn cand_order_net_labels_the_arm() {
    let w = |t: &str| Value::Word(t.into());
    let mut s = Settings::DEFAULT;
    set(&mut s, Search, "cand_order", &w("net")).unwrap();
    assert_eq!(s.config.cand_order, crate::sim::CandOrder::Net);
    assert_eq!(label("search", &s), "search[cand_order=net]");
    set(&mut s, Search, "cand_order", &w("key")).unwrap();
    assert_eq!(label("search", &s), "search");
    assert!(set(&mut s, Search, "cand_order", &w("best")).is_err());
}
