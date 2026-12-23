//! `pair --batch FILE`: many jobs in one process (issue #5025, part 1).
//!
//! A training round starts hundreds of `pair` runs, and each one loaded the
//! card data for itself. A batch file has one job a line, each line what the
//! command line of one `pair` run says (seats, decks, seeds, output and
//! record paths); one process plays them and loads the card pool once
//! ([`share::share_pool`]). Each job's document, record and training file are
//! what the same job gives alone, except for the command line it names and
//! the timings. The jobs' games play side by side (issue #5025, part 2): see
//! [`slots`].
//!
//! ```sh
//! pair --batch jobs.txt [--jobs N]
//! printf '%s\n' "$line_a" "$line_b" | pair --batch - --jobs 8
//! ```
//!
//! A line is split at white space; `'...'` or `"..."` hold one word that has
//! some (an arm's `[K=V;...]` block does). A blank line and a line starting
//! with `#` are skipped. `--jobs N` beside `--batch` is the number of games
//! at once for the whole process, and the cap of a line with no `--jobs` of its
//! own; a line's own `--jobs` stays a cap on that job. Without it, the widest
//! line's `--jobs` is the number. A job that fails ends its own document with
//! the error (`"kind": "error"`) and the others still run; the exit status is
//! 1 when any did.

use std::collections::VecDeque;
use std::io::Read;
use std::path::Path;
use std::process::ExitCode;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::Receiver;

use gx_policy::Policies;

use super::{cli, execute_live, json, share, slots};

/// The batch source and the default `--jobs` of `argv`, or `None` when `argv`
/// is not a batch run. `--batch` stands alone, with at most `--jobs N`.
pub(super) fn request(argv: &[String]) -> Result<Option<(String, Option<String>)>, String> {
    if !argv.iter().any(|a| a == "--batch") {
        return Ok(None);
    }
    let (mut source, mut jobs) = (None, None);
    let mut it = argv.iter();
    while let Some(flag) = it.next() {
        let slot = match flag.as_str() {
            "--batch" => &mut source,
            "--jobs" => &mut jobs,
            other => {
                return Err(format!(
                    "{other}: --batch FILE takes only --jobs N beside it; each line of the \
                     file is a job's own command line"
                ));
            }
        };
        let value = it
            .next()
            .ok_or_else(|| format!("{flag}: a value follows"))?;
        if slot.replace(value.clone()).is_some() {
            return Err(format!("{flag} is given twice"));
        }
    }
    let source = source.ok_or("--batch: a file follows (`-` is standard input)")?;
    if let Some(n) = &jobs
        && n.parse::<usize>().ok().filter(|&n| n >= 1).is_none()
    {
        return Err(format!("--jobs {n}: positive integer expected"));
    }
    Ok(Some((source, jobs)))
}

/// A line's words: split at white space, a `'...'` or `"..."` run is part of
/// one word with its quotes dropped.
pub(super) fn words(line: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let (mut open, mut quote) = (false, ' ');
    for ch in line.chars() {
        match ch {
            c if open && c == quote => open = false,
            _ if open => cur.push(ch),
            '\'' | '"' => (open, quote) = (true, ch),
            c if c.is_whitespace() => {
                if !cur.is_empty() {
                    out.push(core::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if open {
        return Err(format!("an unclosed {quote} in `{line}`"));
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    Ok(out)
}

/// The jobs of a batch text: each line's number (from 1) and its words, with
/// `jobs` appended to a line that has none of its own.
pub(super) fn jobs_of(text: &str, jobs: Option<&str>) -> Vec<(usize, Result<Vec<String>, String>)> {
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let job = words(line).map(|mut w| {
            if let Some(n) = jobs
                && !w.iter().any(|a| a == "--jobs")
            {
                w.extend(["--jobs".to_owned(), n.to_owned()]);
            }
            w
        });
        out.push((i + 1, job));
    }
    out
}

/// The text of the batch source: a file, or standard input for `-`.
fn read_source(source: &str) -> Result<String, String> {
    let mut text = String::new();
    if source == "-" {
        std::io::stdin()
            .read_to_string(&mut text)
            .map_err(|e| format!("standard input: {e}"))?;
    } else {
        text = std::fs::read_to_string(source).map_err(|e| format!("{source}: {e}"))?;
    }
    Ok(text)
}

/// The document a failed job leaves at its result path.
pub(super) fn error_doc(argv: &[String], commit: &str, error: &str) -> String {
    let command: Vec<String> = argv.iter().map(|a| json::quote(a)).collect();
    format!(
        "{{\"kind\": \"error\", \"commit\": {}, \"command\": [{}], \"error\": {}}}\n",
        json::quote(commit),
        command.join(", "),
        json::quote(error)
    )
}

/// Ends the document of a job that failed: written at its result path when
/// the line parsed far enough to name one.
fn fail(argv: &[String], error: &str) {
    let Ok(args) = cli::parse(argv) else { return };
    let Ok(path) = args.out_path() else { return };
    let doc = error_doc(argv, &args.commit, error);
    if let Some(parent) = path.parent().filter(|p| *p != Path::new("")) {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Err(e) = std::fs::write(&path, doc) {
        eprintln!("pair: batch: {}: {e}", path.display());
    }
}

/// The games the batch plays at once: the batch's `--jobs`, else the widest
/// `--jobs` a line names, else one.
fn width(list: &[(usize, Result<Vec<String>, String>)], jobs: Option<&str>) -> usize {
    let own = |w: &Vec<String>| {
        let at = w.iter().position(|a| a == "--jobs")?;
        w.get(at + 1)?.parse::<usize>().ok()
    };
    jobs.and_then(|n| n.parse().ok())
        .or_else(|| list.iter().filter_map(|(_, j)| own(j.as_ref().ok()?)).max())
        .unwrap_or(1)
}

/// One job, run here: its error, if it failed or panicked.
fn run_job(policies: &Policies, argv: &[String]) -> Result<(), String> {
    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        cli::parse(argv).and_then(|args| execute_live(policies, &args, argv))
    }));
    run.unwrap_or_else(|p| {
        let why = p.downcast_ref::<String>().map(String::as_str);
        let why = why.or_else(|| p.downcast_ref::<&str>().copied());
        Err(format!("panicked: {}", why.unwrap_or("no message")))
    })
}

/// Plays every job of the batch `text` in this process; the number of jobs
/// that failed.
///
/// The jobs start in file order, each one when the one `OPEN` places before it
/// has claimed its last seed ([`slots`]), and `--jobs` games play at once across them.
pub fn run_text(policies: &Policies, text: &str, jobs: Option<&str>) -> usize {
    share::share_pool();
    let list = jobs_of(text, jobs);
    let total = list.len();
    slots::limit(Some(width(&list, jobs)));
    println!(
        "pair: batch: {total} jobs; the search cost row, --cpu-limit and --report qgap count \
         the process, not a job, and are left out"
    );
    let failed = AtomicUsize::new(0);
    std::thread::scope(|sc| {
        let mut open: VecDeque<Receiver<()>> = VecDeque::new();
        for (n, (line, job)) in list.into_iter().enumerate() {
            // Ends when the oldest open job gives its signal, or is gone.
            if open.len() >= OPEN
                && let Some(rx) = open.pop_front()
            {
                let _ = rx.recv();
            }
            let n = n + 1;
            let argv = match job {
                Ok(w) => w,
                Err(e) => {
                    eprintln!("pair: batch job {n}/{total} (line {line}): {e}");
                    failed.fetch_add(1, Ordering::Relaxed);
                    continue;
                }
            };
            let (admit, next) = slots::pair();
            open.push_back(next);
            let failed = &failed;
            let play = move || {
                let _end = admit.enter();
                if let Err(e) = run_job(policies, &argv) {
                    eprintln!("pair: batch job {n}/{total} (line {line}): {e}");
                    fail(&argv, &e);
                    failed.fetch_add(1, Ordering::Relaxed);
                }
            };
            std::thread::Builder::new()
                .stack_size(JOB_STACK)
                .spawn_scoped(sc, play)
                .expect("a thread for the job");
        }
    });
    slots::limit(None);
    let failed = failed.into_inner();
    println!("{}", super::tally::watched_line());
    println!(
        "pair: batch: {total} jobs, {} done, {failed} failed",
        total - failed
    );
    failed
}

/// The jobs open at once: each one prepares (its decks, its record files)
/// while the ones before it play, and no more, however long the batch is.
const OPEN: usize = 3;

/// The stack of a job's thread: the main thread's, which ran one job before.
const JOB_STACK: usize = 8 << 20;

/// Plays the batch `source` (a file, or `-`) and returns the exit status.
pub(super) fn main_with(policies: &Policies, source: &str, jobs: Option<&str>) -> ExitCode {
    match read_source(source) {
        Ok(text) if run_text(policies, &text, jobs) == 0 => ExitCode::SUCCESS,
        Ok(_) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("pair: --batch {e}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn a_batch_stands_alone_with_an_optional_jobs() {
        assert_eq!(request(&v(&["--seeds", "1..2"])), Ok(None));
        assert_eq!(
            request(&v(&["--batch", "f", "--jobs", "4"])),
            Ok(Some(("f".to_owned(), Some("4".to_owned()))))
        );
        for bad in [
            &["--batch", "f", "--seeds", "1..2"][..],
            &["--batch"],
            &["--batch", "f", "--jobs", "0"],
            &["--batch", "f", "--batch", "g"],
            &["--jobs", "2", "--batch", "f", "--jobs", "3"],
        ] {
            assert!(request(&v(bad)).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_line_splits_at_white_space_and_quotes_hold_a_word() {
        assert_eq!(
            words("  --a  x  '--b y' \"c [k=1;j=2]\"d ").unwrap(),
            v(&["--a", "x", "--b y", "c [k=1;j=2]d"])
        );
        assert!(words("--a 'x").is_err());
    }

    #[test]
    fn blank_and_comment_lines_are_skipped_and_jobs_defaults() {
        let text = "# a comment\n\n--seeds 1..2\n  --seeds 3..4 --jobs 2\n";
        let jobs = jobs_of(text, Some("8"));
        assert_eq!(jobs.len(), 2);
        assert_eq!(jobs[0].0, 3);
        assert_eq!(
            jobs[0].1.as_ref().unwrap(),
            &v(&["--seeds", "1..2", "--jobs", "8"])
        );
        assert_eq!(
            jobs[1].1.as_ref().unwrap(),
            &v(&["--seeds", "3..4", "--jobs", "2"])
        );
        assert_eq!(
            jobs_of(text, None)[0].1.as_ref().unwrap(),
            &v(&["--seeds", "1..2"])
        );
    }

    #[test]
    fn the_error_document_is_one_escaped_object() {
        let d = error_doc(&v(&["--a", "b\"c"]), "sha", "no \"deck\"");
        assert_eq!(
            d,
            "{\"kind\": \"error\", \"commit\": \"sha\", \"command\": [\"--a\", \"b\\\"c\"], \"error\": \"no \\\"deck\\\"\"}\n"
        );
    }
}
