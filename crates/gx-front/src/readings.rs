//! `gx-front::readings`: the selection file (`readings.toml`) and the refusal
//! list (`refusals.tsv`).
//!
//! A face whose oracle-grammar parse keeps more than one reading is refused
//! unless `crates/gx-front/readings.toml` carries a reviewed entry with a CR
//! or dated ruling citation. Every refused card becomes one tab-separated row
//! in `refusals.tsv` (Oracle id and kind names only, never card text).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::lower::Verdicts;
use std::collections::BTreeMap;
use std::fmt;
use std::sync::OnceLock;

/// Why a `readings.toml` file failed to parse or validate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// An entry is missing `cite` or its `cite` is neither `CR <number>` nor
    /// `ruling <YYYY-MM-DD> <text>`.
    NoCite {
        /// The entry's Oracle id.
        oracle_id: String,
    },
    /// Two `[[select]]` entries name the same `(oracle_id, face)`.
    Duplicate {
        /// The duplicated Oracle id.
        oracle_id: String,
        /// The duplicated face index.
        face: i64,
    },
    /// Any other syntax or schema violation (1-based line number).
    Syntax {
        /// 1-based line number where the problem begins.
        line: usize,
        /// Short description of what failed.
        detail: &'static str,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoCite { oracle_id } => {
                write!(f, "entry for {oracle_id} has missing or invalid cite")
            }
            Self::Duplicate { oracle_id, face } => {
                write!(
                    f,
                    "duplicate selection entry for ({oracle_id}, face {face})"
                )
            }
            Self::Syntax { line, detail } => {
                write!(f, "readings.toml line {line}: {detail}")
            }
        }
    }
}

impl std::error::Error for Error {}

/// Reviewed reading selections keyed by `(oracle_id, face)`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    entries: BTreeMap<String, BTreeMap<i64, usize>>,
}

impl Selection {
    /// Parses a `readings.toml` document.
    ///
    /// Accepts only comment lines (`# ...`), blank lines, and `[[select]]`
    /// blocks containing `oracle_id`, `face`, `reading`, and a valid `cite`.
    pub fn parse(text: &str) -> Result<Self, Error> {
        let mut entries: BTreeMap<String, BTreeMap<i64, usize>> = BTreeMap::new();
        let mut pending: Option<Pending> = None;

        for (idx, raw_line) in text.lines().enumerate() {
            let line = idx + 1;
            let trimmed = raw_line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if trimmed == "[[select]]" {
                if let Some(p) = pending.take() {
                    p.finish(&mut entries)?;
                }
                pending = Some(Pending::new(line));
                continue;
            }
            if trimmed.starts_with('[') {
                return Err(Error::Syntax {
                    line,
                    detail: "expected [[select]]",
                });
            }
            let Some(p) = pending.as_mut() else {
                return Err(Error::Syntax {
                    line,
                    detail: "field before [[select]]",
                });
            };
            let Some((raw_key, raw_val)) = trimmed.split_once('=') else {
                return Err(Error::Syntax {
                    line,
                    detail: "expected key = value",
                });
            };
            p.apply(line, raw_key.trim(), raw_val.trim())?;
        }

        if let Some(p) = pending.take() {
            p.finish(&mut entries)?;
        }

        Ok(Self { entries })
    }

    /// The selected zero-based reading index for `(oracle_id, face)`, if any.
    pub fn reading(&self, oracle_id: &str, face: i64) -> Option<usize> {
        self.entries
            .get(oracle_id)
            .and_then(|faces| faces.get(&face).copied())
    }

    /// Whether the selection holds no entries.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Number of `(oracle_id, face)` entries in this selection.
    pub fn len(&self) -> usize {
        self.entries.values().map(BTreeMap::len).sum()
    }
}

/// The committed `crates/gx-front/readings.toml`, parsed once.
///
/// On a parse error this holds the empty selection; the integration test
/// parsing the committed file directly catches any malformed entry.
pub fn committed() -> &'static Selection {
    static COMMITTED: OnceLock<Selection> = OnceLock::new();
    COMMITTED.get_or_init(|| Selection::parse(include_str!("../readings.toml")).unwrap_or_default())
}

/// Formats `v` as `refusals.tsv`: one line per refused card,
/// `oracle_id<TAB>kind1,kind2\n`, kinds in stored order, lines in Oracle-id
/// order, cards with no refusal kinds omitted, no header.
pub fn refusals_tsv(v: &Verdicts) -> String {
    let mut out = String::new();
    for (oracle_id, kinds) in v {
        if kinds.is_empty() {
            continue;
        }
        out.push_str(oracle_id);
        out.push('\t');
        for (i, kind) in kinds.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(kind);
        }
        out.push('\n');
    }
    out
}

struct Pending {
    start_line: usize,
    oracle_id: Option<String>,
    face: Option<i64>,
    reading: Option<usize>,
    cite: Option<String>,
}

impl Pending {
    fn new(start_line: usize) -> Self {
        Self {
            start_line,
            oracle_id: None,
            face: None,
            reading: None,
            cite: None,
        }
    }

    fn apply(&mut self, line: usize, key: &str, val: &str) -> Result<(), Error> {
        match key {
            "oracle_id" => {
                if self.oracle_id.is_some() {
                    return Err(Error::Syntax {
                        line,
                        detail: "duplicate oracle_id",
                    });
                }
                let s = parse_string(line, val)?;
                if s.is_empty() {
                    return Err(Error::Syntax {
                        line,
                        detail: "empty oracle_id",
                    });
                }
                self.oracle_id = Some(s);
            }
            "face" => {
                if self.face.is_some() {
                    return Err(Error::Syntax {
                        line,
                        detail: "duplicate face",
                    });
                }
                self.face = Some(parse_i64(line, val)?);
            }
            "reading" => {
                if self.reading.is_some() {
                    return Err(Error::Syntax {
                        line,
                        detail: "duplicate reading",
                    });
                }
                self.reading = Some(parse_usize(line, val)?);
            }
            "cite" => {
                if self.cite.is_some() {
                    return Err(Error::Syntax {
                        line,
                        detail: "duplicate cite",
                    });
                }
                self.cite = Some(parse_string(line, val)?);
            }
            _ => {
                return Err(Error::Syntax {
                    line,
                    detail: "unknown field",
                });
            }
        }
        Ok(())
    }

    fn finish(self, entries: &mut BTreeMap<String, BTreeMap<i64, usize>>) -> Result<(), Error> {
        let Some(oracle_id) = self.oracle_id else {
            return Err(Error::Syntax {
                line: self.start_line,
                detail: "missing oracle_id",
            });
        };
        let Some(face) = self.face else {
            return Err(Error::Syntax {
                line: self.start_line,
                detail: "missing face",
            });
        };
        let Some(reading) = self.reading else {
            return Err(Error::Syntax {
                line: self.start_line,
                detail: "missing reading",
            });
        };
        if !self.cite.as_deref().is_some_and(valid_cite) {
            return Err(Error::NoCite { oracle_id });
        }
        let faces = entries.entry(oracle_id.clone()).or_default();
        if faces.contains_key(&face) {
            return Err(Error::Duplicate { oracle_id, face });
        }
        faces.insert(face, reading);
        Ok(())
    }
}

fn parse_string(line: usize, val: &str) -> Result<String, Error> {
    let Some(inner) = val.strip_prefix('"').and_then(|s| s.strip_suffix('"')) else {
        return Err(Error::Syntax {
            line,
            detail: "expected quoted string",
        });
    };
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                _ => {
                    return Err(Error::Syntax {
                        line,
                        detail: "unsupported escape",
                    });
                }
            }
        } else if c == '"' {
            return Err(Error::Syntax {
                line,
                detail: "unescaped quote",
            });
        } else if c.is_control() {
            return Err(Error::Syntax {
                line,
                detail: "control character in string",
            });
        } else {
            out.push(c);
        }
    }
    Ok(out)
}

fn parse_i64(line: usize, val: &str) -> Result<i64, Error> {
    if val.is_empty() || !val.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::Syntax {
            line,
            detail: "expected non-negative integer",
        });
    }
    val.parse().map_err(|_| Error::Syntax {
        line,
        detail: "integer out of range",
    })
}

fn parse_usize(line: usize, val: &str) -> Result<usize, Error> {
    if val.is_empty() || !val.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::Syntax {
            line,
            detail: "expected non-negative integer",
        });
    }
    val.parse().map_err(|_| Error::Syntax {
        line,
        detail: "integer out of range",
    })
}

fn valid_cite(cite: &str) -> bool {
    if let Some(rest) = cite.strip_prefix("CR ") {
        return valid_cr_number(rest);
    }
    if let Some(rest) = cite.strip_prefix("ruling ") {
        return valid_ruling(rest);
    }
    false
}

/// A rule number: exactly three digits, 100 to 999, then optionally `.` and
/// one or more digits, and one or two lowercase letters only directly after
/// that `.N` part (`603`, `603.2`, `603.2c`, `704.5aa`); nothing after.
fn valid_cr_number(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.len() < 3 || !bytes[..3].iter().all(u8::is_ascii_digit) || bytes[0] == b'0' {
        return false;
    }
    let rest = &bytes[3..];
    let Some(sub) = rest.strip_prefix(b".") else {
        return rest.is_empty();
    };
    let digits = sub.iter().take_while(|b| b.is_ascii_digit()).count();
    if digits == 0 {
        return false;
    }
    match &sub[digits..] {
        [] => true,
        [a] => a.is_ascii_lowercase(),
        [a, b] => a.is_ascii_lowercase() && b.is_ascii_lowercase(),
        _ => false,
    }
}

fn valid_ruling(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() < 12 || b[4] != b'-' || b[7] != b'-' || b[10] != b' ' {
        return false;
    }
    let digits_ok = b[0..4].iter().all(u8::is_ascii_digit)
        && b[5..7].iter().all(u8::is_ascii_digit)
        && b[8..10].iter().all(u8::is_ascii_digit);
    if !digits_ok {
        return false;
    }
    let month = (b[5] - b'0') * 10 + (b[6] - b'0');
    let day = (b[8] - b'0') * 10 + (b[9] - b'0');
    (1..=12).contains(&month) && (1..=31).contains(&day) && !s[11..].trim().is_empty()
}
