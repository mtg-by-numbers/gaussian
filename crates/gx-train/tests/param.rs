//! The parameter store: its layout covers every layer once, and a seed
//! gives one set of weights.

gx_alloc::install!();

use gx_train::param::{LAYERS, LEN, Layer, Params};

#[test]
fn layers_tile_the_vector_and_a_seed_fixes_the_weights() {
    let all = [
        Layer::Obj,
        Layer::Seat,
        Layer::Trunk,
        Layer::Value,
        Layer::Option,
        Layer::Policy,
    ];
    let p = Params::init(5);
    let mut at = 0;
    for (l, &(k, n)) in all.iter().zip(&LAYERS) {
        let (w, b) = p.layer(*l);
        assert_eq!((w.len(), b.len()), (n * k, n), "{l:?}");
        let a = (6.0 / (k + n) as f64).sqrt() as f32;
        assert!(
            w.iter().all(|v| v.abs() <= a) && b.iter().all(|v| (0.0..0.1).contains(v)),
            "{l:?}"
        );
        assert_eq!(
            w.as_ptr(),
            p.data[at..].as_ptr(),
            "{l:?} follows the one before"
        );
        at += n * (k + 1);
    }
    assert_eq!(at, LEN);
    assert_eq!(Params::init(5).digest(), p.digest());
    assert_ne!(Params::init(6).digest(), p.digest());
    let mut q = p.clone();
    q.layer_mut(Layer::Policy).1[0] = -0.0;
    assert_ne!(q.digest(), p.digest(), "the digest reads bits");
}
