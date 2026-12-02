//! `gx-scenario::ledger::unobservable`: ids that read `n/a` with a stated reason.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md) (LLD, Algorithms:
//! ledger derivation).

use super::Pin;
use std::collections::BTreeMap;

/// Ids that read `n/a` with a stated reason, whatever cites them:
/// `scenarios/unobservable.txt` (#807, rules no engine can be seen to break)
/// and `scenarios/variant-only.txt` (D-LG1, casual variants gaussian does not
/// play). A pass of such an id proves nothing.
#[derive(Clone, Debug, Default)]
pub struct Unobservable {
    reasons: BTreeMap<String, String>,
    locations: BTreeMap<String, String>,
}

impl Unobservable {
    /// One `ID REASON` per line, `#` comments. An id not at the pin, an id
    /// with no reason and an id listed twice are problems naming `file:N`.
    pub fn parse(text: &str, pin: &Pin, file: &str) -> (Unobservable, Vec<String>) {
        let mut u = Unobservable::default();
        let mut problems = Vec::new();
        for (n, l) in text.lines().enumerate() {
            let l = l.trim();
            if l.is_empty() || l.starts_with('#') {
                continue;
            }
            let (id, reason) = l.split_once(char::is_whitespace).unwrap_or((l, ""));
            let reason = reason.trim();
            let at = format!("{file}:{}", n + 1);
            if !pin.has(id) {
                problems.push(format!("{at}: not a CR id at the pin: {id:?}"));
            } else if reason.is_empty() {
                problems.push(format!("{at}: {id} needs a reason"));
            } else if u.reasons.insert(id.into(), reason.into()).is_some() {
                problems.push(format!("{at}: {id} listed twice"));
            } else {
                u.locations.insert(id.into(), at);
            }
        }
        (u, problems)
    }

    /// Merges `other` (e.g. `scenarios/variant-only.txt`) into `self`. An id
    /// present in both lists is recorded as a problem.
    pub fn merge(&mut self, other: Unobservable, problems: &mut Vec<String>) {
        let Unobservable {
            reasons,
            mut locations,
        } = other;
        for (id, reason) in reasons {
            let at = locations.remove(&id);
            if self.reasons.contains_key(&id) {
                match at {
                    Some(at) => problems.push(format!(
                        "{at}: {id} is in unobservable.txt and variant-only.txt"
                    )),
                    None => {
                        problems.push(format!("{id} is in unobservable.txt and variant-only.txt"))
                    }
                }
            } else {
                self.reasons.insert(id.clone(), reason);
                if let Some(at) = at {
                    self.locations.insert(id, at);
                }
            }
        }
    }

    /// Why `id` reads `n/a`, when it is listed.
    pub fn reason(&self, id: &str) -> Option<&str> {
        self.reasons.get(id).map(String::as_str)
    }
}
