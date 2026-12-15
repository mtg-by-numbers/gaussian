//! `gx-scenario::vizier::source`: which object made the mana in a pool, for the
//! observation's `source` fact ([docs/compliance.md](../../../../docs/compliance.md#observations),
//! CR 106.4, 605.3b). The engine's pool cells carry no source, so the driver
//! keeps a ledger: each mana ability the case activates adds what it made.

use gx_oracle::vizier::Refusal;

use super::Driver;

/// What a seat's mana abilities added: the type (`0..6`, W U B R G C), the
/// units and the case's alias of the source, oldest first.
pub(super) type Made = Vec<(u8, u32, String)>;

impl Driver<'_> {
    /// Enters what the mana ability of `$source` made for `by` (the pool
    /// grew over `before`), and forgets what the pool no longer holds: a
    /// spent or emptied unit leaves its oldest entry first.
    pub(super) fn made_by(
        &mut self,
        by: usize,
        source: &str,
        before: &[u32; 6],
    ) -> Result<(), Refusal> {
        let after = self.pool_of(by)?;
        let Some(ledger) = self.made.get_mut(by) else {
            return Ok(());
        };
        for (ty, (&was, &now)) in before.iter().zip(&after).enumerate() {
            let held: u32 = ledger
                .iter()
                .filter(|m| usize::from(m.0) == ty)
                .map(|m| m.1)
                .sum();
            let mut over = held.saturating_sub(was.min(now));
            for m in ledger.iter_mut().filter(|m| usize::from(m.0) == ty) {
                let cut = m.1.min(over);
                m.1 -= cut;
                over -= cut;
            }
            if now > was {
                ledger.push((ty as u8, now - was, source.to_owned()));
            }
        }
        ledger.retain(|m| m.1 > 0);
        Ok(())
    }

    /// Names what an activation created for `alias`: its stack object, or the
    /// token it made, whichever the case holds the activation for.
    pub(super) fn bind_activated(
        &mut self,
        alias: &str,
        before: &[usize],
        hold: bool,
    ) -> Result<(), Refusal> {
        let new_stack = self.new_stack_slot(before)?;
        let new_token = self.eng.unbound_tokens().into_iter().next();
        let slot = if hold {
            new_stack.or(new_token)
        } else {
            new_token.or(new_stack)
        };
        if let Some(s) = slot {
            self.bind_created(alias, s);
        }
        Ok(())
    }
}
