//! `gx-scenario::ledger::checked`: the real cards a wrong engine has checked
//! (#6229). A compiled card is only known to lower; it is checked when a
//! scenario that plays it as the real card (`def "N" oracle ID`) passes and a
//! mutation of the engine or the lowering makes that scenario fail on an
//! `[expect]` fact (a `Pass` after [`crate::run::prove`]). `gx-ledger
//! --checked FILE` writes the ids; the evidence row counts those that compile
//! (`tools/analytics/evidence.py`).

use crate::dsl;
use crate::run::{Outcome, RunResult};
use std::collections::BTreeSet;
use std::path::Path;

/// The Oracle ids the real-card defs of `text` name; none when it does not parse.
pub fn oracle_ids(text: &str) -> Vec<String> {
    dsl::parse(text)
        .map(|s| s.defs.into_iter().filter_map(|d| d.item.oracle).collect())
        .unwrap_or_default()
}

/// The Oracle ids named by every scenario `proved` holds as a `Pass` (paths
/// relative to `root`), sorted and once each. A file that cannot be read adds none.
pub fn ids(root: &Path, proved: &[RunResult]) -> BTreeSet<String> {
    ids_with(proved, |p| std::fs::read_to_string(root.join(p)).ok())
}

/// [`ids`], with each scenario's text from `read`.
pub fn ids_with(proved: &[RunResult], read: impl Fn(&str) -> Option<String>) -> BTreeSet<String> {
    let paths: BTreeSet<&str> = proved
        .iter()
        .filter(|r| r.outcome == Outcome::Pass)
        .map(|r| r.path.as_str())
        .collect();
    paths
        .into_iter()
        .filter_map(read)
        .flat_map(|t| oracle_ids(&t))
        .collect()
}

/// The file `--checked` writes: one id per line.
pub fn text(ids: &BTreeSet<String>) -> String {
    ids.iter().map(|i| format!("{i}\n")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const REAL: &str = "scenario a-real-card\ncites 310.4b\nsource cr-rule 310.4b\nseats 2\n\
        format duel\ndef \"Real Siege\" oracle 1e5a5a7d-2c34-4e56-96e9-ebcf7745a03c\n\n[setup]\n\
        turn p1 main1\npriority p1\n\n[expect]\ndecision p1 priority main1\n";

    #[test]
    fn a_real_card_def_names_its_id_and_a_stand_in_none() {
        assert_eq!(oracle_ids(REAL), ["1e5a5a7d-2c34-4e56-96e9-ebcf7745a03c"]);
        let stand_in = REAL.replace(
            "def \"Real Siege\" oracle 1e5a5a7d-2c34-4e56-96e9-ebcf7745a03c",
            "def \"Siege\" battle cost {2} defense 5",
        );
        assert!(oracle_ids(&stand_in).is_empty());
        assert!(oracle_ids("not a scenario").is_empty());
    }

    #[test]
    fn only_a_proved_pass_checks_its_cards() {
        let result = |outcome| RunResult {
            path: "a.scn".into(),
            name: "a-real-card".into(),
            cites: vec!["310.4b".into()],
            seats: 2,
            outcome,
            credit: Default::default(),
        };
        let read = |p: &str| (p == "a.scn").then(|| REAL.to_owned());
        let got = ids_with(&[result(Outcome::Pass), result(Outcome::Pass)], read);
        assert_eq!(text(&got), "1e5a5a7d-2c34-4e56-96e9-ebcf7745a03c\n");
        assert!(ids_with(&[result(Outcome::Dry)], read).is_empty());
    }
}
