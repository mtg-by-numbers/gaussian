//! The `GET` of `prop::COLOR_COUNT` (CR 105.2, 202.2): how many colours an
//! object is, read from its characteristics' signature.

use gx_prog::filter as pf;
use gx_state::store::d06_layers::ChEntry;

/// How many of the five colours `e` is (CR 105.2, 202.2): the WUBRG bits of
/// its signature's colour field, so a colourless object is 0 (CR 105.2c).
pub(in crate::exec) fn of(e: &ChEntry) -> u32 {
    let n = ((u128::from_le_bytes(e.signature) >> pf::sig::COLOURS) & 0x1f).count_ones();
    // Engine point: every coloured object counts as one colour (wrong, CR 105.2).
    if gx_state::mutant::on("colour-count-one") {
        return n.min(1);
    }
    n
}
