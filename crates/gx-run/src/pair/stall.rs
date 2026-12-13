//! A stall named by its buffer, and the count of stalls by that name
//! (D6; #4865). The reason text is `apply refused at decision N: stall
//! <buffer> need X free Y`; a `View` stall names its view, `view:<name>`.

use std::collections::BTreeMap;

use gx_core::control::StepError;
use gx_state::journal::Capacity;
use gx_view::derive::ViewId;

/// The text of an `apply` refusal at `decision`.
pub fn refusal(decision: u64, e: &StepError) -> String {
    match e {
        StepError::Stall(c) => {
            let name = match c.what {
                Capacity::View => match ViewId::ALL.get(c.need as usize) {
                    Some(v) => format!("view:{}", v.spec().name),
                    None => "view:unknown".to_owned(),
                },
                other => other.name().to_owned(),
            };
            format!(
                "apply refused at decision {decision}: stall {name} need {} free {}",
                c.need, c.free
            )
        }
        StepError::NoSlot => format!("apply refused at decision {decision}: stall slots"),
        other => format!("apply refused at decision {decision}: {other:?}"),
    }
}

/// The buffer a stall reason names: the word after `stall `, `halt` for a
/// halt, `other` for anything else.
pub fn name_of(reason: &str) -> &str {
    if let Some((_, rest)) = reason.split_once(": stall ") {
        return rest.split(' ').next().unwrap_or("other");
    }
    if reason.starts_with("halted at ") {
        return "halt";
    }
    "other"
}

/// Stalls by buffer name, in name order.
pub fn count<'a>(reasons: impl Iterator<Item = &'a str>) -> BTreeMap<&'a str, u64> {
    let mut by = BTreeMap::new();
    for r in reasons {
        *by.entry(name_of(r)).or_insert(0) += 1;
    }
    by
}

/// The report line: `stalls by buffer: name n, name n`.
pub fn line(by: &BTreeMap<&str, u64>) -> String {
    let parts: Vec<String> = by.iter().map(|(k, n)| format!("{k} {n}")).collect();
    format!("stalls by buffer: {}", parts.join(", "))
}

/// Prints the count line when any game stalled.
pub fn print<'a>(reasons: impl Iterator<Item = &'a str>) {
    let by = count(reasons);
    if !by.is_empty() {
        println!("{}", line(&by));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gx_state::journal::CapacityExceeded;

    fn stall(what: Capacity, need: u32, free: u32) -> StepError {
        StepError::Stall(CapacityExceeded { what, need, free })
    }

    #[test]
    fn a_stall_names_its_buffer() {
        let r = refusal(7, &stall(Capacity::Matches, 161, 160));
        assert_eq!(
            r,
            "apply refused at decision 7: stall matches need 161 free 160"
        );
        assert_eq!(name_of(&r), "matches");
    }

    #[test]
    fn a_view_stall_names_its_view() {
        for v in ViewId::ALL {
            let r = refusal(1, &stall(Capacity::View, v as u32, 0));
            assert_eq!(name_of(&r), format!("view:{}", v.spec().name));
        }
    }

    #[test]
    fn other_refusals_are_counted_apart() {
        let r = refusal(2, &StepError::Exec(5));
        assert_eq!(name_of(&r), "other");
        assert_eq!(name_of("halted at X after 3 decisions"), "halt");
        let by = count([r.as_str(), "x", "halted at Y"].into_iter());
        assert_eq!(line(&by), "stalls by buffer: halt 1, other 2");
    }

    #[test]
    fn every_buffer_has_its_own_name() {
        use Capacity::*;
        let all = [
            Undo,
            Marks,
            Record,
            KeepOut,
            Counters,
            Frames,
            TurnPlan,
            Slots,
            Pool,
            Incarnation,
            View,
            Patch,
            Pile,
            Staging,
            KeepRecord,
            Links,
            CopyRefs,
            CombatRows,
            TrigRecords,
            Pending,
            Delayed,
            Lki,
            GroupHold,
            FreeWords,
            Matches,
            TrigSlot,
            ListSize,
            StagedRows,
            LeaveRows,
            SbaRows,
            TypedMana,
            Listing,
            ManaRun,
            ReplStaging,
            ExecStaging,
        ];
        let mut names: Vec<&str> = all.iter().map(|c| c.name()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), all.len());
    }
}
