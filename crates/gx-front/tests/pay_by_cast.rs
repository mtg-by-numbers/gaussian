//! "You may cast it; if you do (or don't), ..." (`gx_front::lower::lanes::pay_by_cast`, CR 608.2g,
//! 608.2c, 608.2d): the release's optional `PayCost` of one cast and the `If` on it lower to one
//! `Effect::MayCast`, the cast first. Real faces, and the refused shapes.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};

const CASTS: [&str; 4] = [
    "4eec6838-3565-407f-8941-ce9421402f0b",
    "12cc800c-c7be-4811-8207-fd01a99cc892",
    "e19e1e83-75e5-4cfa-8d50-8ed0b027a202",
    "ba13cbdb-8043-4c1b-8a85-084c86886ac8",
];

fn faces(ids: &[&str]) -> Option<Vec<FaceRec>> {
    let Some(dir) = ogram::default_dir() else {
        println!("pay_by_cast: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let mut out = Vec::new();
    rel.faces(|f, _| {
        if ids.contains(&f.oracle_id.as_str()) {
            out.push(f.clone());
        }
    })
    .expect("faces");
    Some(out)
}

fn judged(f: &FaceRec) -> Result<lower::Lowered, Vec<String>> {
    let dir = ogram::default_dir().expect("release");
    let rel = ogram::Release::open(&dir).expect("release");
    lower::judge(&Schema::new(&rel.schema).expect("schema"), f)
}

/// Four real faces lower to a `MayCast`.
#[test]
fn real_faces_lower() {
    let ids = CASTS;
    let Some(fs) = faces(&ids) else { return };
    for f in &fs {
        let id = f.oracle_id.as_str();
        let l = judged(f).unwrap_or_else(|e| panic!("{id}: {e:?}"));
        assert!(format!("{l:?}").contains("MayCast"), "{id}");
    }
    assert!(ids.iter().all(|id| fs.iter().any(|f| f.oracle_id == *id)), "the release has them");
}
