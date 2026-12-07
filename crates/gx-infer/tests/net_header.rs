//! A net header resolves against a handed registry (22 "Net header"): the
//! reference encoder at its hash, and a refusal for each way it can fail.

gx_alloc::install!();

use gx_encode::rows::ROWS_1;
use gx_encode::schema::{Block, Col, Elem, Rows, Schema};
use gx_encode::view::{Board, Pending};
use gx_encode::{EncodeError, HiddenEncoder, Out, Registry, ResolveError, Resolved};
use gx_infer::net::{HeaderError, NET_FORMAT, NetHeader};

/// A hidden encoder: may label training data, never feed a seat.
struct Labels;

const X_COLS: [Col; 1] = [Col::new("v", Elem::Num)];
const O_COLS: [Col; 1] = [Col::new("c", Elem::Id)];

const BLOCKS: [Block; 1] = [Block {
    name: "x",
    cols: &X_COLS,
    rows: Rows::Fixed(1),
}];

const LABELS: Schema = Schema {
    name: "test/labels",
    version: 1,
    blocks: &BLOCKS,
    options: Block {
        name: "o",
        cols: &O_COLS,
        rows: Rows::Max(8),
    },
    hidden: true,
};

impl HiddenEncoder for Labels {
    fn schema(&self) -> &Schema {
        &LABELS
    }
    fn encode(&self, _b: &Board<'_>, _seat: u8, out: &mut Out<'_>) -> Result<(), EncodeError> {
        out.check(&LABELS)
    }
    fn encode_options(
        &self,
        _b: &Board<'_>,
        p: &Pending<'_>,
        _out: &mut [i32],
    ) -> Result<usize, EncodeError> {
        Ok(p.codes.len())
    }
}

fn registry() -> Registry {
    let mut r = Registry::builtin();
    r.register_hidden(Box::new(Labels)).expect("registers");
    r
}

#[test]
fn the_reference_encoder_resolves_for_a_seat() {
    let r = registry();
    let h = NetHeader::new("rows/1", ROWS_1.hash());
    assert_eq!(h.format, NET_FORMAT);
    let e = h.resolve_seat(&r).expect("resolves");
    assert_eq!(e.schema().name, "rows/1");
}

#[test]
fn an_unknown_encoder_is_refused() {
    let h = NetHeader::new("rows/9", ROWS_1.hash());
    assert_eq!(
        h.resolve_seat(&registry()).err(),
        Some(HeaderError::Encoder(ResolveError::Unknown))
    );
}

#[test]
fn a_hash_mismatch_is_refused() {
    let h = NetHeader::new("rows/1", ROWS_1.hash().wrapping_add(1));
    assert!(matches!(
        h.resolve_seat(&registry()),
        Err(HeaderError::Encoder(ResolveError::HashMismatch { .. }))
    ));
}

#[test]
fn a_hidden_encoder_is_refused_for_a_seat_only() {
    let r = registry();
    let h = NetHeader::new("test/labels", LABELS.hash());
    assert_eq!(
        h.resolve_seat(&r).err(),
        Some(HeaderError::Encoder(ResolveError::HiddenForSeat))
    );
    assert!(matches!(h.resolve(&r, false), Ok(Resolved::Hidden(_))));
}

#[test]
fn another_header_format_is_refused() {
    let h = NetHeader {
        format: NET_FORMAT + 1,
        ..NetHeader::new("rows/1", ROWS_1.hash())
    };
    assert_eq!(
        h.resolve_seat(&registry()).err(),
        Some(HeaderError::Format(NET_FORMAT + 1))
    );
}

#[test]
fn the_loader_refuses_a_hidden_encoder_for_a_seat() {
    use gx_infer::file::{Archs, LoadError, Spec, load, write};
    use gx_infer::model::{Model, Uniform};
    let mut info = Uniform::new(4, &ROWS_1).info().clone();
    info.encoder = "test/labels".to_owned();
    info.encoder_hash = LABELS.hash();
    let b = write(&Spec {
        info: &info,
        layers: &[],
        extra: &[],
    });
    assert_eq!(
        load(&b, &registry(), &Archs::builtin()).err(),
        Some(LoadError::Encoder(ResolveError::HiddenForSeat))
    );
}

/// `rows/1`'s hash under `gxenc/2`, before a row column named its block.
const ROWS_1_GXENC2: u64 = 0x36c6_c0e0_8873_293c;

/// `rows/1` version 3 under `gxenc/3`: only `attached`, `subject` and
/// `target` were row references, its relative seats were plain ids.
const ROWS_1_V3: u64 = 0x9567_b81c_a9dc_aef7;

/// A net written against today's `rows/1` hash loads; one written under the
/// old hash format, or against version 3 (seats as plain ids), is refused by
/// name, never read with the new references.
#[test]
fn a_net_for_an_old_rows_1_hash_is_refused() {
    use gx_infer::file::{Archs, LoadError, Spec, load, write};
    use gx_infer::model::{Model, Uniform};
    let r = registry();
    let file = |hash| {
        let mut info = Uniform::new(4, &ROWS_1).info().clone();
        info.encoder_hash = hash;
        write(&Spec {
            info: &info,
            layers: &[],
            extra: &[],
        })
    };
    let m = load(&file(ROWS_1.hash()), &r, &Archs::builtin()).expect("loads");
    assert_eq!(m.info().encoder_hash, ROWS_1.hash());
    for old in [ROWS_1_GXENC2, ROWS_1_V3] {
        assert_ne!(old, ROWS_1.hash());
        let stale = ResolveError::HashMismatch {
            want: old,
            have: ROWS_1.hash(),
        };
        assert_eq!(
            load(&file(old), &r, &Archs::builtin()).err(),
            Some(LoadError::Encoder(stale.clone())),
            "{old:#x}"
        );
        assert_eq!(
            NetHeader::new("rows/1", old).resolve_seat(&r).err(),
            Some(HeaderError::Encoder(stale)),
            "{old:#x}"
        );
    }
}
