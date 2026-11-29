//! The generated program records match their specs (tools/gen, docs/hld/layouts/02-*.toml).

gx_alloc::install!();

use gx_prog::op::d02_ir_program_filters::Op;

#[test]
fn op_is_eight_bytes() {
    assert_eq!(core::mem::size_of::<Op>(), 8);
    assert_eq!(Op::SIZE, 8);
    assert_eq!(Op::ZERO, Op::ZERO);
}
