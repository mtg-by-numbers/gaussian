//! `gx-core::control::pay::losing::twin`: debug builds ask the payment judge also where the cheap test
//! ([`super::plenty`]) says that it need not be asked, and require that it refuses nothing.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Who asks the judge".

use super::*;

/// Whether the check runs: a wrong engine breaks what it reads on purpose.
pub(in crate::control) fn runs() -> bool {
    !gx_state::mutant::any()
}

/// Panics if the judge says that the payment of frame `f` is surely lost with one of the answers `of`
/// that `loses` looks at.
#[inline(never)]
pub(super) fn holds<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    of: Of<'_>,
    loses: &dyn Fn(&After) -> bool,
) -> Result<(), StepError> {
    if runs() {
        // The judge itself, whatever the tests before it say that it need not be asked.
        let lost = after(cx, f, seat, of)?;
        assert!(
            !lost.is_some_and(|l| loses(&l)),
            "a payment said to stand is lost"
        );
    }
    Ok(())
}
