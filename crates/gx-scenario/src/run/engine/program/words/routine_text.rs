//! `gx-scenario::run::engine::program::words::routine_text`: a routine's text as a
//! mutation reads it (docs/hld/16-scenarios.md, "Engine points").

use super::Mutation;

/// A routine's text as the mutation reads it: under `OpponentsAreEveryone`
/// a `FOR_EACH_SEAT` over the opponents (`seats` 1) walks every seat (0);
/// under `AttachedFilterIgnored` a `GET` of `prop::ATTACHED` (`#10`) loads
/// `ctx.self` instead.
pub(in super::super) fn text(t: &str, m: Mutation) -> String {
    if let Some(s) = m.ext_text(t) {
        return s;
    }
    if let Some(s) = crate::run::engine::mutant::cr_702b::text(t, m) {
        return s;
    }
    if let Some(s) = m.life_text(t) {
        return s;
    }
    if let Some(s) = m.regenerate_text(t) {
        return s;
    }
    if m == Mutation::AttachedFilterIgnored {
        let needle = format!(", ctx.self, #{}", gx_prog::filter::prop::ATTACHED);
        return t
            .split(';')
            .map(|s| {
                let trimmed = s.trim_start();
                if let Some(rest) = trimmed.strip_prefix("GET ")
                    && let Some(dst) = rest.trim_end().strip_suffix(&needle)
                {
                    format!("LOAD {dst}, ctx.self")
                } else {
                    s.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join(";");
    }
    if m != Mutation::OpponentsAreEveryone {
        return m.cr61_text(t);
    }
    t.split(';')
        .map(|s| {
            if s.trim_start().starts_with("FOR_EACH_SEAT") {
                s.replacen(", #1,", ", #0,", 1)
            } else {
                s.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(";")
}
