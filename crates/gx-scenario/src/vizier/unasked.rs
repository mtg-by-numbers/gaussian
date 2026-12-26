//! `gx-scenario::vizier::unasked`: answers to questions the engine does not
//! ask, because only one answer is possible
//! ([docs/compliance.md](../../../../docs/compliance.md#driving)).

use super::Driver;
use crate::dsl::Zone;
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::Act;

impl Driver<'_> {
    /// The land `by` played last and the subtypes of the cards it may be shown,
    /// when it is one that enters tapped unless a card is revealed (CR 614.12).
    fn reveal_land(&mut self, by: usize) -> Option<(String, Vec<String>)> {
        let before = self.case.actions[..self.at]
            .iter()
            .rfind(|a| !matches!(a, Act::Checkpoint | Act::AssertReplay));
        let Some(Act::Play { by: p, card, .. }) = before else {
            return None;
        };
        let handle = self.handles.get(card)?.clone();
        let shown = self.eng.shown_to_enter(&handle);
        (*p == by && !shown.is_empty()).then_some((handle, shown))
    }

    /// Whether answer 1, "none", to the "you may reveal a card" of a land just
    /// played is what happened: the hand holds no card it may be shown, so the
    /// engine asks nothing, and the land came in tapped (CR 614.12).
    pub(super) fn showed_no_card(&mut self, by: usize, n: i64) -> Result<bool, Refusal> {
        if n != 1 || !self.at_priority()? {
            return Ok(false);
        }
        let Some((land, shown)) = self.reveal_land(by) else {
            return Ok(false);
        };
        let read = self.read()?;
        let none_to_show = (read.zones.iter())
            .filter(|z| z.0 == Zone::Hand && z.1.map(usize::from) == Some(by))
            .flat_map(|z| &z.2)
            .all(|o| !o.all_creature_types && !o.subtypes.iter().any(|s| shown.contains(s)));
        let tapped = (read.zones.iter())
            .filter(|z| z.0 == Zone::Battlefield)
            .flat_map(|z| &z.2)
            .any(|o| o.handles.contains(&land) && o.tapped());
        Ok(none_to_show && tapped)
    }
}
