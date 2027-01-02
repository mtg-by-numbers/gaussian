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
        let Some(h) = self.handles.get(alias.as_str()).cloned() else {
            return Ok(false);
        };
        // Melded by the action just made, and named once.
        if !self.eng.names_meld(&h) {
            return Ok(false);
        }
        if self.auto_choice.melded.contains(&h) {
            return Ok(false);
        }
        self.auto_choice.melded.push(h);
        Ok(true)
    }
}
