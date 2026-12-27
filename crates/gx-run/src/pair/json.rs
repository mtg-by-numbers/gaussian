//! The result document: one JSON object, written by hand so the harness adds
//! no dependency and the field order is a property of this file.
//!
//! No wall time and no host name anywhere: a result is compared by its
//! `commit`, its `command` and its `seats`, and a clock or a machine name
//! would make two runs of the same commit look different.

use gx_bench::real_cmdr::stamp::Stamp;

use crate::pair::seq::rule::Source;
use crate::pair::seq::{Bounds, Seq, Shape, Verdict};
use crate::pair::stats::{self, Estimate};

/// The document's schema version. A field's meaning changing bumps it.
pub const SCHEMA: u32 = 2;

/// Metadata for a `--deck-pool` run, recorded in the result document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PoolMeta {
    /// Directory scanned for `*.ids.tsv` deck lists.
    pub dir: String,
    /// Number of valid single-commander decks in the pool (after split).
    pub count: usize,
    /// Number of candidate files in the split skipped as invalid/multi-commander/un-standin-able.
    pub skipped: usize,
    /// Pod schedule (`"random"` or `"round-robin"`).
    pub schedule: &'static str,
    /// Pool split (`"all"`, `"train"`, or `"eval"`).
    pub split: &'static str,
}

/// Where a run's decks came from, as the document prints it, with the
/// run's stand-in stamp (always written; zeros when nothing was stood in) and,
/// for fixed decks and lists, the digest of the cards played
/// ([`super::cards_digest`]).
#[derive(Clone, Copy, Debug)]
pub enum Decks<'a> {
    /// `gx-bench`'s fixed decks.
    Fixed(&'a Stamp, u64),
    /// Deck lists by file stem.
    Lists(&'a [String], &'a Stamp, u64),
    /// A pool of `.ids.tsv` decks sampled into 4-deck pods per seed.
    Pool(&'a PoolMeta),
}

/// One seat's share of the candidate's games (rotation `seat`).
#[derive(Clone, Debug)]
pub struct SeatRow {
    /// The seat the candidate sat in.
    pub seat: usize,
    /// Games played by the candidate at that seat (stalled ones excluded).
    pub games: u64,
    /// Its mean win share there.
    pub win_share: Option<f64>,
}

/// Everything the document says.
#[derive(Clone, Debug)]
pub struct Report<'a> {
    /// The commit the run measured; the harness runs no git, so it is given.
    pub commit: &'a str,
    /// The argument list, as invoked.
    pub command: &'a [String],
    /// The `[rule]` table that gave settings (`--rule FILE`); without one
    /// the document has no `rule` field.
    pub rule: Option<&'a Source>,
    /// Decks per game.
    pub seats: usize,
    /// Where the decks came from.
    pub decks: Decks<'a>,
    /// The arm the scores are about.
    pub candidate: &'a str,
    /// The arm filling the other seats.
    pub field: &'a str,
    /// The seed range, both ends inclusive.
    pub seeds: (u64, u64),
    /// Decisions a game may pose before it counts as capped.
    pub cap: u64,
    /// Games played, stalled ones included.
    pub games: u64,
    /// Games still posing decisions at the cap.
    pub capped: u64,
    /// Games excluded for a stall.
    pub stalled: u64,
    /// `stall_policy = "drop-seed"`: the seeds whose block was dropped.
    pub dropped: Option<&'a [u64]>,
    /// Decisions answered across the games that finished or capped.
    pub decisions: u64,
    /// The candidate's win share over the seed blocks.
    pub win_share: Estimate,
    /// The candidate's place over the seed blocks.
    pub place: Estimate,
    /// The candidate's win share at each seat.
    pub by_seat: &'a [SeatRow],
    /// The sequential read of the win share, when `--seq` asked for one.
    pub seq: Option<Seq>,
    /// The win-share block of every seed played, in seed order.
    pub win_blocks: &'a [f64],
    /// The place block of every seed played, in seed order.
    pub place_blocks: &'a [f64],
}

/// `s` as a JSON string literal: quotes, backslashes and control characters
/// escaped, every other character (UTF-8 included) as it stands.
pub fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A number, or `null` when there is none (or it is not finite).
pub fn num(v: Option<f64>) -> String {
    match v {
        Some(x) if x.is_finite() => format!("{x:?}"),
        _ => "null".to_owned(),
    }
}

/// A list of strings.
fn strings(v: &[String]) -> String {
    let parts: Vec<String> = v.iter().map(|s| quote(s)).collect();
    format!("[{}]", parts.join(", "))
}

/// An [`Estimate`] as its object, one line: `mean`, `lo`, `hi`, `null` (the
/// 1.96 interval every earlier document printed), then `blocks`, `block_sd`,
/// the t interval `t_lo`, `t_hi`, and `detectable` (LEAF-5).
fn estimate(e: &Estimate) -> String {
    format!(
        "{{\"mean\": {}, \"lo\": {}, \"hi\": {}, \"null\": {}, \"blocks\": {}, \"block_sd\": {}, \
         \"t_lo\": {}, \"t_hi\": {}, \"detectable\": {}}}",
        num(e.mean),
        num(e.lo),
        num(e.hi),
        num(Some(e.null)),
        e.n,
        num(Some(e.sd)),
        num(e.t_lo),
        num(e.t_hi),
        num(stats::detectable(e.sd, e.n, e.null))
    )
}

/// A list of numbers, one line.
fn numbers(v: &[f64]) -> String {
    let parts: Vec<String> = v.iter().map(|&x| num(Some(x))).collect();
    format!("[{}]", parts.join(", "))
}

/// A verdict as the document writes it.
fn verdict_word(v: Verdict) -> &'static str {
    match v {
        Verdict::Accept => "accept",
        Verdict::Reject => "reject",
        Verdict::Undecided => "undecided",
    }
}

/// The sequential read as its object, or `null` without one.
fn seq(s: Option<&Seq>) -> String {
    let Some(s) = s else {
        return "null".to_owned();
    };
    let verdict = verdict_word(s.verdict);
    let b = &s.bounds;
    let win = s.win.map_or_else(String::new, |h| {
        let v = quote(verdict_word(h.verdict));
        format!(
            ", \"win_half\": {{\"verdict\": {v}, \"blocks\": {}, \"llr\": {}}}",
            h.blocks,
            num(h.llr)
        )
    });
    format!(
        "{{\"delta\": {}, \"tried\": {}, \"verdict\": {}, \"blocks\": {}, \"llr\": {}{}{win}}}",
        num(Some(s.delta)),
        b.tried,
        quote(verdict),
        s.blocks,
        num(s.llr),
        settings(b)
    )
}

/// The read's settings after its verdict, only when a `--seq-*` setting was
/// given: without one the object is as it always was.
fn settings(b: &Bounds) -> String {
    if !b.stated {
        return String::new();
    }
    let shape = match b.shape {
        Shape::Wald => "wald",
        Shape::Trunc { .. } => "trunc",
    };
    format!(
        ", \"alpha\": {}, \"beta\": {}, \"start\": {}, \"cap\": {}, \"bounds\": {}, \
         \"accept_at\": {}, \"reject_at\": {}, \"cut_at\": {}",
        num(Some(b.alpha.unwrap_or(0.05))),
        num(Some(b.beta.unwrap_or(0.05))),
        b.start,
        b.cap.map_or_else(|| "null".to_owned(), |c| c.to_string()),
        quote(shape),
        num(Some(b.accept_at())),
        num(Some(b.reject_at())),
        num(b.cut_at())
    ) + &settings_b(b)
}

/// The R1b settings, only when one was given.
fn settings_b(b: &Bounds) -> String {
    if !b.stated_b() {
        return String::new();
    }
    let margin = num(b.margin);
    format!(
        ", \"statistic\": {}, \"null\": {}, \"place_win_margin\": {margin}, \"stall_worst_fill\": {}",
        quote(if b.place { "place" } else { "win" }),
        num(Some(b.null())),
        b.worst_fill
    )
}

/// The digest of the cards played and the card release, as two keys.
fn cards_keys(cards: u64) -> String {
    format!(
        "\"cards\": \"{cards:016x}\", \"release\": \"{}\"",
        super::record::cards()
    )
}

/// Where the decks came from, as its object.
fn decks(d: Decks<'_>) -> String {
    match d {
        Decks::Fixed(st, cards) => format!(
            "{{\"source\": \"fixed\", \"standins\": {}, {}}}",
            st.json(),
            cards_keys(cards)
        ),
        Decks::Lists(stems, st, cards) => format!(
            "{{\"source\": \"lists\", \"stems\": {}, \"standins\": {}, {}}}",
            strings(stems),
            st.json(),
            cards_keys(cards)
        ),
        Decks::Pool(p) => format!(
            "{{\"source\": \"pool\", \"dir\": {}, \"count\": {}, \"skipped\": {}, \"schedule\": {}, \"split\": {}}}",
            quote(&p.dir),
            p.count,
            p.skipped,
            quote(p.schedule),
            quote(p.split)
        ),
    }
}

/// The schema version of the four-arm document (`"kind": "seats"`).
pub const SEATS_SCHEMA: u32 = 1;

/// One listed arm of a four-arm run.
#[derive(Clone, Debug)]
pub struct ArmRow {
    /// Its place in `--seats`, from 0.
    pub listed: usize,
    /// The arm's own name.
    pub arm: String,
    /// Its win share over the seed blocks.
    pub win_share: Estimate,
    /// Its place over the seed blocks.
    pub place: Estimate,
    /// Its mean win share at each seat, `None` where it played no game.
    pub by_seat: Vec<Option<f64>>,
    /// Its sequential read, when `--seq` asked for one.
    pub seq: Option<Seq>,
    /// Its win-share block of every seed played, in seed order.
    pub win_blocks: Vec<f64>,
    /// Its place block of every seed played, in seed order.
    pub place_blocks: Vec<f64>,
}

/// Everything the four-arm document says: [`Report`]'s run fields, then one
/// [`ArmRow`] per listed arm.
#[derive(Clone, Debug)]
pub struct SeatsReport<'a> {
    /// The commit the run measured.
    pub commit: &'a str,
    /// The argument list, as invoked.
    pub command: &'a [String],
    /// The `[rule]` table that gave settings (`--rule FILE`); without one
    /// the document has no `rule` field.
    pub rule: Option<&'a Source>,
    /// Decks per game.
    pub seats: usize,
    /// Where the decks came from.
    pub decks: Decks<'a>,
    /// The seed range, both ends inclusive.
    pub seeds: (u64, u64),
    /// Decisions a game may pose before it counts as capped.
    pub cap: u64,
    /// Games played, stalled ones included.
    pub games: u64,
    /// Games still posing decisions at the cap.
    pub capped: u64,
    /// Games excluded for a stall.
    pub stalled: u64,
    /// `stall_policy = "drop-seed"`: the seeds whose block was dropped.
    pub dropped: Option<&'a [u64]>,
    /// Decisions answered across the games that finished or capped.
    pub decisions: u64,
    /// The arms, in `--seats` order.
    pub arms: &'a [ArmRow],
}

/// One arm's object, pretty-printed at the depth of the `arms` list.
fn arm_row(a: &ArmRow) -> String {
    let by_seat: Vec<String> = a.by_seat.iter().map(|&v| num(v)).collect();
    format!(
        "    {{\n      \"listed\": {},\n      \"arm\": {},\n      \"win_share\": {},\n      \
         \"place\": {},\n      \"by_seat\": [{}],\n      \"seq\": {},\n      \
         \"blocks\": {{\"win_share\": {}, \"place\": {}}}\n    }}",
        a.listed,
        quote(&a.arm),
        estimate(&a.win_share),
        estimate(&a.place),
        by_seat.join(", "),
        seq(a.seq.as_ref()),
        numbers(&a.win_blocks),
        numbers(&a.place_blocks)
    )
}

/// The four-arm document, pretty-printed, in the field order this file lists.
pub fn render_seats(r: &SeatsReport<'_>) -> String {
    let mut o = String::with_capacity(2048);
    o.push_str("{\n");
    o.push_str(&format!("  \"schema\": {SEATS_SCHEMA},\n"));
    o.push_str("  \"kind\": \"seats\",\n");
    o.push_str(&format!("  \"commit\": {},\n", quote(r.commit)));
    o.push_str(&format!("  \"command\": {},\n", strings(r.command)));
    if let Some(rule) = r.rule {
        o.push_str(&format!("  \"rule\": {},\n", rule.json()));
    }
    o.push_str(&format!("  \"seats\": {},\n", r.seats));
    o.push_str(&format!("  \"decks\": {},\n", decks(r.decks)));
    o.push_str(&format!("  \"seeds\": [{}, {}],\n", r.seeds.0, r.seeds.1));
    o.push_str(&format!("  \"cap\": {},\n", r.cap));
    o.push_str(&format!("  \"games\": {},\n", r.games));
    o.push_str(&format!("  \"capped\": {},\n", r.capped));
    o.push_str(&format!("  \"stalled\": {},\n", r.stalled));
    if let Some(seeds) = r.dropped {
        o.push_str(&format!("  \"dropped_seeds\": {seeds:?},\n"));
    }
    o.push_str(&format!("  \"decisions\": {},\n", r.decisions));
    let arms: Vec<String> = r.arms.iter().map(arm_row).collect();
    o.push_str(&format!("  \"arms\": [\n{}\n  ]\n}}\n", arms.join(",\n")));
    o
}

/// The document, pretty-printed, in the field order this file lists.
pub fn render(r: &Report<'_>) -> String {
    let mut o = String::with_capacity(1024);
    o.push_str("{\n");
    o.push_str(&format!("  \"schema\": {SCHEMA},\n"));
    o.push_str(&format!("  \"commit\": {},\n", quote(r.commit)));
    o.push_str(&format!("  \"command\": {},\n", strings(r.command)));
    if let Some(rule) = r.rule {
        o.push_str(&format!("  \"rule\": {},\n", rule.json()));
    }
    o.push_str(&format!("  \"seats\": {},\n", r.seats));
    o.push_str(&format!("  \"decks\": {},\n", decks(r.decks)));
    o.push_str(&format!("  \"candidate\": {},\n", quote(r.candidate)));
    o.push_str(&format!("  \"field\": {},\n", quote(r.field)));
    o.push_str(&format!("  \"seeds\": [{}, {}],\n", r.seeds.0, r.seeds.1));
    o.push_str(&format!("  \"cap\": {},\n", r.cap));
    o.push_str(&format!("  \"games\": {},\n", r.games));
    o.push_str(&format!("  \"capped\": {},\n", r.capped));
    o.push_str(&format!("  \"stalled\": {},\n", r.stalled));
    if let Some(seeds) = r.dropped {
        o.push_str(&format!("  \"dropped_seeds\": {seeds:?},\n"));
    }
    o.push_str(&format!("  \"decisions\": {},\n", r.decisions));
    o.push_str(&format!("  \"win_share\": {},\n", estimate(&r.win_share)));
    o.push_str(&format!("  \"place\": {},\n", estimate(&r.place)));
    o.push_str("  \"by_seat\": [");
    for (i, row) in r.by_seat.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        o.push_str(&format!(
            "\n    {{\"seat\": {}, \"games\": {}, \"win_share\": {}}}",
            row.seat,
            row.games,
            num(row.win_share)
        ));
    }
    if !r.by_seat.is_empty() {
        o.push_str("\n  ");
    }
    o.push_str("],\n");
    o.push_str(&format!("  \"seq\": {},\n", seq(r.seq.as_ref())));
    o.push_str(&format!(
        "  \"blocks\": {{\"win_share\": {}, \"place\": {}}}\n}}\n",
        numbers(r.win_blocks),
        numbers(r.place_blocks)
    ));
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pair::stats::estimate as interval;

    fn sample() -> String {
        let command = vec![
            "pair".to_owned(),
            "--candidate".to_owned(),
            "heu\"ristic".to_owned(),
            "a\\b\nc".to_owned(),
        ];
        let by_seat = vec![
            SeatRow {
                seat: 0,
                games: 50,
                win_share: Some(0.24),
            },
            SeatRow {
                seat: 1,
                games: 49,
                win_share: None,
            },
        ];
        render(&Report {
            commit: "c45df1eae9",
            command: &command,
            rule: None,
            seats: 4,
            decks: Decks::Fixed(&Stamp::none(4), 0),
            candidate: "heuristic",
            field: "random",
            seeds: (1, 50),
            cap: 20_000,
            games: 200,
            capped: 3,
            stalled: 1,
            dropped: None,
            decisions: 12_345,
            win_share: interval(&[0.0, 0.5], 0.25),
            place: interval(&[2.0, 3.0], 2.5),
            by_seat: &by_seat,
            seq: Some(crate::pair::seq::walk(
                &[0.0, 0.5],
                0.25,
                0.05,
                &Bounds::today(2),
            )),
            win_blocks: &[0.0, 0.5],
            place_blocks: &[2.0, 3.0],
        })
    }

    #[test]
    fn the_fields_print_in_the_documents_order() {
        let text = sample();
        let keys: Vec<&str> = text
            .lines()
            .filter(|l| l.starts_with("  \""))
            .filter_map(|l| l.trim().split('"').nth(1))
            .collect();
        assert_eq!(
            keys,
            [
                "schema",
                "commit",
                "command",
                "seats",
                "decks",
                "candidate",
                "field",
                "seeds",
                "cap",
                "games",
                "capped",
                "stalled",
                "decisions",
                "win_share",
                "place",
                "by_seat",
                "seq",
                "blocks",
            ]
        );
    }

    /// The `seq` object: as it always was without a `--seq-*` setting, and
    /// with the settings after the verdict when one was given.
    #[test]
    fn the_seq_object_names_its_settings_only_when_stated() {
        let blocks = [0.0, 0.5, 0.25, 0.25];
        let text = |b: Bounds| seq(Some(&crate::pair::seq::walk(&blocks, 0.25, 0.05, &b)));
        let head = "{\"delta\": 0.05, \"tried\": 1, \"verdict\": ";
        let llr = "\"blocks\": 4, \"llr\": -0.12000000000000002";
        let today = text(Bounds::today(1));
        assert_eq!(today, format!("{head}\"undecided\", {llr}}}"));
        let trunc = text(Bounds {
            start: 2,
            cap: Some(4),
            shape: Shape::Trunc {
                accept: 2.879,
                cut: 0.5,
            },
            beta: Some(0.03),
            stated: true,
            ..Bounds::today(1)
        });
        let settings = ", \"alpha\": 0.05, \"beta\": 0.03, \"start\": 2, \"cap\": 4, \
                        \"bounds\": \"trunc\", \"accept_at\": 2.879, \"reject_at\": -3.45";
        assert!(
            trunc.starts_with(&format!("{head}\"reject\", {llr}{settings}")),
            "{trunc}"
        );
        assert!(trunc.ends_with(", \"cut_at\": 0.5}"), "{trunc}");
        let wald = text(Bounds {
            start: 30,
            stated: true,
            ..Bounds::today(1)
        });
        assert!(
            wald.contains("\"cap\": null, \"bounds\": \"wald\""),
            "{wald}"
        );
        assert!(wald.ends_with("\"cut_at\": null}"), "{wald}");
    }

    #[test]
    fn quotes_backslashes_and_controls_are_escaped() {
        assert_eq!(quote("a\"b"), "\"a\\\"b\"");
        assert_eq!(quote("a\\b"), "\"a\\\\b\"");
        assert_eq!(quote("a\nb\tc\rd"), "\"a\\nb\\tc\\rd\"");
        assert_eq!(quote("\u{1}"), "\"\\u0001\"");
        assert_eq!(quote("é — ok"), "\"é — ok\"");
    }

    #[test]
    fn the_command_is_escaped_where_it_appears() {
        let text = sample();
        assert!(
            text.contains(r#""heu\"ristic""#),
            "the quote in an argument is escaped: {text}"
        );
        assert!(
            text.contains(r#""a\\b\nc""#),
            "a backslash and a newline too"
        );
    }

    #[test]
    fn a_number_is_json_and_a_missing_one_is_null() {
        assert_eq!(num(Some(0.25)), "0.25");
        assert_eq!(num(Some(2.5)), "2.5");
        assert_eq!(num(Some(2.0)), "2.0");
        assert_eq!(num(None), "null");
        assert_eq!(num(Some(f64::NAN)), "null");
    }

    #[test]
    fn the_estimate_object_keeps_its_four_keys() {
        let text = sample();
        let line = text
            .lines()
            .find(|l| l.trim_start().starts_with("\"win_share\""))
            .expect("a win_share line");
        for key in ["mean", "lo", "hi", "null"] {
            assert!(line.contains(&format!("\"{key}\": ")), "{key} in {line}");
        }
        assert!(line.contains("\"null\": 0.25"), "{line}");
    }

    #[test]
    fn the_estimate_object_adds_the_block_spread_and_the_t_interval() {
        let text = sample();
        let line = text
            .lines()
            .find(|l| l.trim_start().starts_with("\"win_share\""))
            .expect("a win_share line");
        // Two blocks, 0 and 0.5: sd sqrt(0.125), t(1) = 12.706.
        assert!(
            line.contains("\"blocks\": 2, \"block_sd\": 0.35355"),
            "{line}"
        );
        for key in ["t_lo", "t_hi", "detectable"] {
            assert!(line.contains(&format!("\"{key}\": ")), "{key} in {line}");
        }
        assert!(
            text.contains("\"seq\": {\"delta\": 0.05, \"tried\": 2, \"verdict\": \"undecided\", \"blocks\": 2,"),
            "{text}"
        );
        assert!(
            text.contains("\"blocks\": {\"win_share\": [0.0, 0.5], \"place\": [2.0, 3.0]}"),
            "{text}"
        );
    }

    #[test]
    fn a_run_with_no_stand_ins_still_stamps_zeros() {
        let text = sample();
        assert!(
            text.contains(
                &[
                    "\"decks\": {\"source\": \"fixed\", \"standins\": {\"picker\": ",
                    &gx_bench::real_cmdr::stamp::PICKER_VERSION.to_string(),
                    ", \
                 \"per_deck\": [0, 0, 0, 0], \"commander\": [false, false, false, false], \
                 \"digest\": \"0000000000000000\"}, \
                 \"cards\": \"0000000000000000\", \"release\": \"",
                    gx_front::ogram::FACES_SHA256,
                    "\"}",
                ]
                .concat()
            ),
            "{text}"
        );
    }

    #[test]
    fn the_document_is_one_object_with_no_trailing_comma() {
        let text = sample();
        assert!(text.starts_with("{\n"));
        assert!(text.ends_with("]}\n}\n"));
        assert!(!text.contains(",\n}"), "no trailing comma: {text}");
    }

    #[test]
    fn the_seats_document_names_its_kind_and_lists_every_arm() {
        let command = vec!["--seats".to_owned(), "a,b,c,d".to_owned()];
        let arms: Vec<ArmRow> = ["a", "b", "c", "d"]
            .iter()
            .enumerate()
            .map(|(listed, name)| ArmRow {
                listed,
                arm: (*name).to_owned(),
                win_share: interval(&[0.0, 0.5], 0.25),
                place: interval(&[2.0, 3.0], 2.5),
                by_seat: vec![Some(0.5), None, Some(0.0), Some(0.25)],
                seq: None,
                win_blocks: vec![0.0, 0.5],
                place_blocks: vec![2.0, 3.0],
            })
            .collect();
        let stamp = Stamp {
            picker: 1,
            per_deck: vec![2, 0, 0, 0],
            commander: vec![true, false, false, false],
            digest: 0x00ab_cdef_0123_4567,
        };
        let text = render_seats(&SeatsReport {
            commit: "c0ffee",
            command: &command,
            rule: None,
            seats: 4,
            decks: Decks::Lists(&["001".to_owned()], &stamp, 0x1234),
            seeds: (1, 2),
            cap: 20_000,
            games: 8,
            capped: 0,
            stalled: 0,
            dropped: None,
            decisions: 99,
            arms: &arms,
        });
        let keys: Vec<&str> = text
            .lines()
            .filter(|l| l.starts_with("  \""))
            .filter_map(|l| l.trim().split('"').nth(1))
            .collect();
        assert_eq!(
            keys,
            [
                "schema",
                "kind",
                "commit",
                "command",
                "seats",
                "decks",
                "seeds",
                "cap",
                "games",
                "capped",
                "stalled",
                "decisions",
                "arms",
            ]
        );
        assert!(text.contains("  \"kind\": \"seats\",\n"), "{text}");
        assert!(
            text.contains(
                &[
                "\"decks\": {\"source\": \"lists\", \"stems\": [\"001\"], \"standins\": \
                 {\"picker\": 1, \"per_deck\": [2, 0, 0, 0], \"commander\": [true, false, false, false], \
                 \"digest\": \"00abcdef01234567\"}, \
                 \"cards\": \"0000000000001234\", \"release\": \"",
                gx_front::ogram::FACES_SHA256,
                "\"}",
            ]
            .concat()
            ),
            "{text}"
        );
        assert_eq!(text.matches("\"listed\": ").count(), 4, "{text}");
        assert!(
            text.contains("\"by_seat\": [0.5, null, 0.0, 0.25]"),
            "{text}"
        );
        assert!(text.contains("\"arm\": \"d\""), "{text}");
        assert!(text.ends_with("}\n  ]\n}\n"), "{text}");
        assert!(!text.contains(",\n}") && !text.contains(",\n  ]"), "{text}");
    }

    #[test]
    fn pool_decks_object_prints_dir_count_skipped_schedule_and_split() {
        let meta = PoolMeta {
            dir: "/tmp/precons".to_owned(),
            count: 96,
            skipped: 5,
            schedule: "round-robin",
            split: "train",
        };
        let rendered = decks(Decks::Pool(&meta));
        assert_eq!(
            rendered,
            "{\"source\": \"pool\", \"dir\": \"/tmp/precons\", \"count\": 96, \
             \"skipped\": 5, \"schedule\": \"round-robin\", \"split\": \"train\"}"
        );
    }
}
