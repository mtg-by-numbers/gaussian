//! The evidence directory: one bundle per bad game, deduped by signature,
//! with `index.jsonl` counting every bad game (see `docs/bench/methods.md`,
//! "Continuous soak").

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};

use super::rows::quote;
use super::trace::Trace;

/// Bundles kept per signature and commit; later ones are only counted.
pub const KEEP: u32 = 5;

/// What a bundle says about its game.
pub struct Bad<'a> {
    pub sig: String,
    pub commit: &'a str,
    pub table: &'a str,
    pub order: &'a str,
    pub seed: u64,
    pub meta: String,
    pub repro: String,
    pub trace: &'a Trace,
    /// Loops keep the whole decision trace, the others its last 2,000 lines.
    pub whole_trace: bool,
}

/// The evidence directory.
pub struct Evidence {
    root: PathBuf,
    max_bytes: u64,
    used: u64,
    full_said: bool,
    kept: BTreeMap<(String, String), u32>,
    seen: BTreeSet<String>,
}

fn field(line: &str, key: &str) -> Option<String> {
    let at = line.find(&format!("\"{key}\":\""))? + key.len() + 4;
    let rest = &line[at..];
    Some(rest[..rest.find('"')?].to_owned())
}

fn dir_bytes(p: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(p) else {
        return 0;
    };
    rd.flatten()
        .map(|e| match e.metadata() {
            Ok(m) if m.is_dir() => dir_bytes(&e.path()),
            Ok(m) => m.len(),
            Err(_) => 0,
        })
        .sum()
}

/// A signature as a directory name.
fn dir_name(sig: &str) -> String {
    sig.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// A signature made of safe characters only.
pub fn clean(s: &str) -> String {
    s.chars()
        .take(80)
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':' | '/' | '@') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// The error's variant alone, no payload: an engine error that names its `at` and `what` is
/// `at:what` (the leading word of `what`), a halt keeps its kind (`halt:Kind`), any other message its leading identifier.
pub fn error_variant(message: &str) -> String {
    let quoted = |key: &str| {
        let rest = &message[message.find(&format!("{key}: \""))? + key.len() + 3..];
        Some(rest[..rest.find('"')?].to_owned())
    };
    if let (Some(at), Some(what)) = (quoted("at"), quoted("what")) {
        let what: String = what
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect();
        return clean(&format!("{at}:{what}"));
    }
    let (head, rest) = message
        .strip_prefix("halt: ")
        .map_or(("", message), |r| ("halt:", r));
    let id: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    clean(&format!("{head}{id}"))
}

impl Evidence {
    /// Opens (and makes) `root`, reading its index.
    pub fn open(root: &Path, max_mb: u64) -> std::io::Result<Self> {
        std::fs::create_dir_all(root)?;
        let mut kept = BTreeMap::new();
        let mut seen = BTreeSet::new();
        if let Ok(text) = std::fs::read_to_string(root.join("index.jsonl")) {
            for l in text.lines() {
                if let (Some(sig), Some(commit)) = (field(l, "sig"), field(l, "commit")) {
                    *kept.entry((sig.clone(), commit)).or_insert(0) += 1;
                    seen.insert(sig);
                }
            }
        }
        Ok(Self {
            root: root.to_path_buf(),
            max_bytes: max_mb.saturating_mul(1 << 20),
            used: dir_bytes(root),
            full_said: false,
            kept,
            seen,
        })
    }

    /// Records one bad game: a bundle while the signature has room for one
    /// on this commit and the directory has room, else a count. Prints
    /// `NEW-SIGNATURE` for a signature never seen and `EVIDENCE-FULL` once.
    pub fn record(&mut self, b: &Bad) -> std::io::Result<Option<PathBuf>> {
        let n = self
            .kept
            .entry((b.sig.clone(), b.commit.to_owned()))
            .or_insert(0);
        let room = *n < KEEP;
        *n += 1;
        let full = self.used >= self.max_bytes;
        if full && !self.full_said {
            self.full_said = true;
            println!("EVIDENCE-FULL {} bytes", self.used);
        }
        let dir = self
            .root
            .join(dir_name(&b.sig))
            .join(format!("{}-{}-{}-{}", b.commit, b.table, b.order, b.seed));
        let bundle = room && !full;
        let shown = if bundle {
            dir.display().to_string()
        } else {
            "counted".to_owned()
        };
        if self.seen.insert(b.sig.clone()) {
            println!("NEW-SIGNATURE {} {shown}", b.sig);
        }
        if bundle {
            self.write(&dir, b)?;
        }
        let mut index = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.root.join("index.jsonl"))?;
        let rel = if bundle {
            dir.strip_prefix(&self.root)
                .unwrap_or(&dir)
                .display()
                .to_string()
        } else {
            "counted".to_owned()
        };
        let line = format!(
            "{{\"sig\":{},\"commit\":{},\"table\":{},\"order\":{},\"seed\":{},\"path\":{}}}\n",
            quote(&b.sig),
            quote(b.commit),
            quote(b.table),
            quote(b.order),
            b.seed,
            quote(&rel)
        );
        index.write_all(line.as_bytes())?;
        self.used += line.len() as u64;
        Ok(bundle.then_some(dir))
    }

    fn write(&mut self, dir: &Path, b: &Bad) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let mut put = |name: &str, bytes: &[u8]| -> std::io::Result<()> {
            std::fs::write(dir.join(name), bytes)?;
            self.used += bytes.len() as u64;
            Ok(())
        };
        put("repro.toml", b.repro.as_bytes())?;
        put("meta.json", b.meta.as_bytes())?;
        put("events.log", &b.trace.events_log())?;
        if !b.trace.blob.is_empty() {
            put("state.blob", &b.trace.blob)?;
        }
        let mut note = match super::trace::refold(&b.trace.events_log()) {
            Ok(m) => m,
            Err(e) => format!("unchecked {e}\n"),
        };
        if let Some(r) = &b.trace.reapplied {
            note += match r {
                Ok(m) | Err(m) => m,
            };
        }
        put("replay.txt", note.as_bytes())?;
        let last = (!b.whole_trace).then_some(2000);
        put("decisions.tsv", b.trace.tsv(last).as_bytes())?;
        if let Some(p) = &b.trace.panic {
            put("panic.txt", p.text.as_bytes())?;
        }
        if b.whole_trace {
            let text = match b.trace.cycle() {
                Some((start, len)) => format!("start {start}\nlength {len}\n"),
                None => "none\n".to_owned(),
            };
            put("cycle.txt", text.as_bytes())?;
        }
        Ok(())
    }
}
