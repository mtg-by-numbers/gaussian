//! `gx-scenario::vizier::meld`: the alias of a melded permanent
//! ([docs/compliance.md](../../../../docs/compliance.md#driving)).

use super::Driver;
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::Target;

impl Driver<'_> {
    /// `choose for $x choice 0 = $partner` when no choice is asked and the card
    /// has melded (CR 701.42a): it was the only one that could.
    pub(super) fn melded_already(&mut self, value: &Target) -> Result<bool, Refusal> {
        if self.pending_choice()?.is_some() {
            return Ok(false);
        }
        let Target::Object(alias) = value else {
            return Ok(false);
        };
        let named = self.handles.get(alias.as_str());
        Ok(named.is_some_and(|h| self.eng.names_meld(h)))
    }
}
