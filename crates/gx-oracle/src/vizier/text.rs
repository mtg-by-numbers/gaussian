//! `gx-oracle::vizier::text`: the words of a corpus case file, before any
//! meaning ([docs/compliance.md](../../../../docs/compliance.md#reading-a-case)).
//!
//! A case is a run of statements. A statement is a list of atoms ended by `;`,
//! or by a brace group that may be followed by one `;`. Brace, bracket and
//! parenthesis groups nest and are kept as one token each, so a reader decides
//! later whether a brace group holds statements or `key: value` pairs.

use super::Refusal;

/// One token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tok {
    /// A bare identifier: a keyword, a player label or an enum value.
    Word(String),
    /// `$name`: an object alias.
    Alias(String),
    /// `@name`: a local definition (never served).
    Def(String),
    /// A quoted string, unescaped.
    Str(String),
    Int(i64),
    /// `=`, `+=`, `==`, `!=`, `->`, `:`, `.` or `,`.
    Sym(&'static str),
    /// A group: `{`, `[` or `(` and the tokens inside it.
    Group(char, Vec<Tok>),
}

/// One statement: its atoms and the brace group that ended it, if any.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stmt {
    pub atoms: Vec<Tok>,
    pub block: Option<Vec<Tok>>,
}

impl Stmt {
    /// The word at position `i`, if that atom is a word.
    pub fn word(&self, i: usize) -> Option<&str> {
        match self.atoms.get(i) {
            Some(Tok::Word(w)) => Some(w),
            _ => None,
        }
    }
}

/// The bound on a case's size: the batch transport refuses bigger frames too.
pub const MAX_CASE_BYTES: usize = 1 << 20;

const SYMS: [&str; 8] = ["+=", "==", "!=", "->", "=", ":", ".", ","];

/// Splits a case into tokens.
pub fn lex(src: &str) -> Result<Vec<Tok>, Refusal> {
    if src.len() > MAX_CASE_BYTES {
        return Err(Refusal::invalid(format!("case of {} bytes", src.len())));
    }
    let mut stack: Vec<(char, Vec<Tok>)> = vec![(' ', Vec::new())];
    let b = src.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = b[i] as char;
        let start = i;
        i += 1;
        let tok = match c {
            ' ' | '\t' | '\r' | '\n' => continue,
            // A comment runs from `#` to the end of its line; a string's `#`
            // is lexed by `string` and never reaches here.
            '#' => {
                i = b[i..]
                    .iter()
                    .position(|&x| x == b'\n')
                    .map_or(b.len(), |k| i + k);
                continue;
            }
            '{' | '[' | '(' => {
                stack.push((c, Vec::new()));
                continue;
            }
            '}' | ']' | ')' => {
                let open = match c {
                    '}' => '{',
                    ']' => '[',
                    _ => '(',
                };
                let (o, inner) = stack
                    .pop()
                    .filter(|(o, _)| *o == open)
                    .ok_or_else(|| Refusal::invalid(format!("unbalanced {c:?} at byte {start}")))?;
                Tok::Group(o, inner)
            }
            ';' => Tok::Sym(";"),
            '"' => {
                let (s, end) = string(src, start)?;
                i = end;
                Tok::Str(s)
            }
            '$' | '@' => {
                let end = alias_end(b, i);
                if end == i {
                    return Err(Refusal::invalid(format!("empty name at byte {start}")));
                }
                let name = src[i..end].to_string();
                i = end;
                if c == '$' {
                    Tok::Alias(name)
                } else {
                    Tok::Def(name)
                }
            }
            '-' | '0'..='9' if c != '-' || b.get(i).is_some_and(u8::is_ascii_digit) => {
                let end = (i..b.len())
                    .find(|&k| !b[k].is_ascii_digit())
                    .unwrap_or(b.len());
                let v = src[start..end]
                    .parse()
                    .map_err(|_| Refusal::invalid(format!("integer at byte {start}")))?;
                i = end;
                Tok::Int(v)
            }
            c if c.is_ascii_alphabetic() || c == '_' => {
                let end = ident_end(b, start);
                i = end;
                Tok::Word(src[start..end].to_string())
            }
            '%' => return Err(Refusal::unsupported("lang:template", "a placeholder")),
            _ => {
                let s = SYMS
                    .iter()
                    .find(|s| src[start..].starts_with(**s))
                    .ok_or_else(|| Refusal::invalid(format!("byte {c:?} at {start}")))?;
                i = start + s.len();
                Tok::Sym(s)
            }
        };
        if let Some((_, top)) = stack.last_mut() {
            top.push(tok);
        }
    }
    match stack.pop() {
        Some((' ', all)) if stack.is_empty() => Ok(all),
        _ => Err(Refusal::invalid("an unclosed group")),
    }
}

/// The end of an object's name: its grammar has letters, digits and `_`, and the suite's own runner
/// also takes a `-` between two of them. `$a->$b` stays a name and an arrow.
fn alias_end(b: &[u8], from: usize) -> usize {
    let mut end = ident_end(b, from);
    while end > from && b.get(end) == Some(&b'-') && ident_end(b, end + 1) > end + 1 {
        end = ident_end(b, end + 1);
    }
    end
}

fn ident_end(b: &[u8], from: usize) -> usize {
    (from..b.len())
        .find(|&k| !(b[k].is_ascii_alphanumeric() || b[k] == b'_'))
        .unwrap_or(b.len())
}

/// A JSON string starting at byte `at` (the quote): its text and the byte after it.
fn string(src: &str, at: usize) -> Result<(String, usize), Refusal> {
    let mut out = String::new();
    let mut it = src[at + 1..].char_indices();
    while let Some((k, c)) = it.next() {
        match c {
            '"' => return Ok((out, at + 1 + k + 1)),
            '\\' => {
                let e = it.next().map(|(_, e)| e);
                out.push(match e {
                    Some('"') => '"',
                    Some('\\') => '\\',
                    Some('/') => '/',
                    Some('n') => '\n',
                    Some('t') => '\t',
                    Some('r') => '\r',
                    Some('u') => {
                        let hex: String =
                            (0..4).filter_map(|_| it.next().map(|(_, h)| h)).collect();
                        u32::from_str_radix(&hex, 16)
                            .ok()
                            .and_then(char::from_u32)
                            .ok_or_else(|| Refusal::invalid("a \\u escape"))?
                    }
                    _ => return Err(Refusal::invalid(format!("an escape at byte {at}"))),
                });
            }
            c if (c as u32) < 0x20 => return Err(Refusal::invalid("a control byte in a string")),
            c => out.push(c),
        }
    }
    Err(Refusal::invalid(format!("an unclosed string at byte {at}")))
}

/// Splits tokens into statements.
pub fn statements(toks: &[Tok]) -> Result<Vec<Stmt>, Refusal> {
    let mut out = Vec::new();
    let mut atoms = Vec::new();
    let mut it = toks.iter().peekable();
    while let Some(t) = it.next() {
        match t {
            Tok::Sym(";") => out.push(Stmt {
                atoms: std::mem::take(&mut atoms),
                block: None,
            }),
            Tok::Group('{', inner) => {
                if it.peek() == Some(&&Tok::Sym(";")) {
                    it.next();
                }
                out.push(Stmt {
                    atoms: std::mem::take(&mut atoms),
                    block: Some(inner.clone()),
                });
            }
            t => atoms.push(t.clone()),
        }
    }
    if atoms.is_empty() {
        Ok(out)
    } else {
        Err(Refusal::invalid("a statement without its `;`"))
    }
}

/// Splits a group's tokens on commas: the items of a list or a map.
pub fn items(toks: &[Tok]) -> Vec<&[Tok]> {
    if toks.is_empty() {
        return Vec::new();
    }
    toks.split(|t| *t == Tok::Sym(",")).collect()
}

#[cfg(test)]
mod tests {
    use super::{Tok, lex};

    #[test]
    fn a_name_may_have_a_hyphen_and_an_arrow_ends_it() {
        let toks = lex("$ms-m2 -> $b_1->$c - 1;");
        assert!(toks.is_err(), "a lone hyphen is no token");
        let toks = lex("$ms-m2->$b_1 -3;").expect("lexes");
        let want = [
            Tok::Alias("ms-m2".into()),
            Tok::Sym("->"),
            Tok::Alias("b_1".into()),
            Tok::Int(-3),
            Tok::Sym(";"),
        ];
        assert_eq!(toks, want);
    }

    #[test]
    fn comments_run_to_the_end_of_their_line() {
        let plain = lex("id = \"x\";\nrules = \"r\";").expect("lexes");
        assert_eq!(
            lex("# note\nid = \"x\";\nrules = \"r\";").expect("lexes"),
            plain
        );
        assert_eq!(
            lex("id = \"x\"; # trailing\nrules = \"r\"; #").expect("lexes"),
            plain
        );
        assert_eq!(
            lex("id = \"a # b\";").expect("lexes"),
            lex("id = \"a # b\"; # c").expect("lexes"),
            "a `#` inside a string is text"
        );
    }
}
