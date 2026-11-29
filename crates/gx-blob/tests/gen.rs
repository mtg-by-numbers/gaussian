//! The generated state blob records match their specs (tools/gen, docs/hld/layouts/12-*.toml).

gx_alloc::install!();

use gx_blob::schema::d12_state_blob::BlobHeader;

#[test]
fn blob_header_is_thirty_two_bytes() {
    assert_eq!(core::mem::size_of::<BlobHeader>(), 32);
    assert_eq!(BlobHeader::SIZE, 32);
}
