//! `mlp/1` through the one loader: a seeded test net passes the model kit
//! at every level the host has (and every level capped by `GX_SIMD`'s
//! rule), and its golden digests ride in its `GOLD` section and are pinned
//! here.

gx_alloc::install!();

use gx_encode::Registry;
use gx_encode::rows::ROWS_2;
use gx_infer::Loaded;
use gx_infer::file::{Archs, LoadError, load};
use gx_infer::kit::{Check, check, gold};
use gx_infer::mlp::{MlpArch, test_net};
use gx_simd::{Level, Tier};

/// `test_net(7, 4)`'s golden digests: a change is a contract change of
/// `mlp/1`, its front end or the kernels, and says so.
const GOLD_7: [u64; 2] = [0xf47d_c703_7623_a32e, 0xf4b3_e771_e5f1_75f5];

fn archs(level: Level) -> Archs {
    let mut a = Archs::builtin();
    assert!(a.register(Box::new(MlpArch { level })).is_ok());
    a
}

fn loaded(b: &[u8], level: Level) -> Result<Loaded, LoadError> {
    load(b, &Registry::builtin(), &archs(level))
}

#[test]
fn the_test_net_passes_the_kit_with_pinned_goldens_at_every_level() {
    let top = Level::detect();
    let levels: Vec<Level> = top.available().collect();
    println!(
        "levels: {:?}",
        levels.iter().map(|l| l.name()).collect::<Vec<_>>()
    );
    for &t in &Tier::ALL {
        assert!(top.cap(t) <= top, "a cap never raises");
    }
    for l in levels {
        let m = loaded(&test_net(7, 4, None), l).expect("loads");
        let g = gold(m.as_ref(), &ROWS_2).expect("digests");
        assert_eq!(g, GOLD_7, "{}: {g:#x?}", l.name());
        let m = loaded(&test_net(7, 4, Some(g)), l).expect("loads with GOLD");
        assert_eq!(m.info().gold, Some(GOLD_7));
        let r = check(m.as_ref(), &ROWS_2, &[]).expect("passes the kit");
        assert!(r.gold && r.rotations > 0 && r.batches == 2, "{r:?}");
    }
    let m = loaded(&test_net(7, 3, None), Level::SCALAR).expect("three seats");
    assert!(check(m.as_ref(), &ROWS_2, &[]).is_ok());
    assert_ne!(test_net(8, 4, None), test_net(7, 4, None));
}

#[test]
fn a_wrong_golden_digest_fails_the_kit() {
    let m = loaded(&test_net(7, 4, Some([GOLD_7[0], 1])), Level::SCALAR).expect("loads");
    let e = check(m.as_ref(), &ROWS_2, &[]).expect_err("fails");
    assert_eq!(e.check, Check::Gold);
}
