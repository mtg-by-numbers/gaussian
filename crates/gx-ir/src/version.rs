//! `gx-ir::version`: the hash behind [`crate::IR_VERSION`] (D-IR-HASH).
//!
//! Design: [The IR version](../../../docs/hld/02-ir-program-filters.md#ir-version).

/// FNV-1a (64-bit) over each `(name, text)` in the given order: the name, a
/// `0` byte, the text with every `\r` dropped (so a CRLF checkout hashes as LF),
/// a `0` byte; folded to 32 bits (high half XOR low half).
///
/// The loop calls nothing: the compiler refuses a constant after 2 million loop rounds and calls, in each crate that
/// reads it, and the sources are over 400 kB.
#[must_use]
pub const fn schema_hash(sources: &[(&str, &str)]) -> u32 {
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    // `h * PRIME`, wrapped: the product fits 128 bits.
    macro_rules! times_prime {
        ($h:expr) => {
            ($h as u128 * PRIME as u128) as u64
        };
    }
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut i = 0;
    while i < sources.len() {
        let mut part = 0;
        while part < 2 {
            let bytes = if part == 0 {
                sources[i].0
            } else {
                sources[i].1
            }
            .as_bytes();
            let (mut j, len) = (0, bytes.len());
            while j < len {
                if bytes[j] != b'\r' {
                    h = times_prime!(h ^ bytes[j] as u64);
                }
                j += 1;
            }
            h = times_prime!(h); // the 0 separator: h ^ 0 == h
            part += 1;
        }
        i += 1;
    }
    (h ^ (h >> 32)) as u32
}

#[cfg(test)]
mod tests {
    use super::schema_hash;
    use crate::{IR_SOURCES, IR_VERSION};

    #[test]
    fn the_version_is_the_hash_of_every_source_file() {
        println!(
            "IR_VERSION {IR_VERSION:08x} over {} files",
            IR_SOURCES.len()
        );
        assert_eq!(IR_VERSION, schema_hash(IR_SOURCES));
        let names: Vec<&str> = IR_SOURCES.iter().map(|(n, _)| *n).collect();
        assert!(
            names.contains(&"lib.rs") && names.contains(&"flow.rs"),
            "{names:?}"
        );
        assert!(
            names.windows(2).all(|w| w[0] < w[1]),
            "sorted, no repeats: {names:?}"
        );
    }

    #[test]
    fn any_edit_changes_the_version() {
        let base = schema_hash(&[("a.rs", "enum E { A }\n")]);
        assert_ne!(base, schema_hash(&[("a.rs", "enum E { A, B }\n")]));
        assert_ne!(base, schema_hash(&[("b.rs", "enum E { A }\n")]));
        assert_ne!(
            schema_hash(&[("a.rs", "x"), ("b.rs", "y")]),
            schema_hash(&[("a.rsx", ""), ("b.rs", "y")]),
            "the separator keeps name and text apart"
        );
    }

    #[test]
    fn line_endings_do_not_change_the_version() {
        assert_eq!(
            schema_hash(&[("a.rs", "enum E {\r\n    A,\r\n}\r\n")]),
            schema_hash(&[("a.rs", "enum E {\n    A,\n}\n")])
        );
    }
}
