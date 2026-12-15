//! ASCII diacritic- and ligature-folding fallback for
//! `gx-front::lower::index::Index::id_by_name`: exact UTF-8 matches win first,
//! unambiguous folded lookups resolve accented/ligature names on exact miss,
//! ambiguous folded collisions are refused (`None`), and absent names return
//! `None`.

gx_alloc::install!();

use gx_front::lower::Lowered;
use gx_front::lower::index::Index;
use std::sync::Arc;

fn card(oracle_id: &str, name: &str) -> Lowered {
    Lowered {
        oracle_id: oracle_id.to_owned(),
        name: name.to_owned(),
        ..Lowered::default()
    }
}

#[test]
fn exact_utf8_match_succeeds() {
    let idx = Index::from_cards(Arc::new(vec![
        card("id-1", "Fixture Plain"),
        card("id-2", "Fixture Élan"),
        card("id-3", "Fixture Æon"),
        card("id-4", "Fixture Cafe"),
        card("id-5", "Fixture Café"),
    ]));

    assert_eq!(idx.id_by_name("Fixture Plain"), Some("id-1"));
    assert_eq!(idx.id_by_name("Fixture Élan"), Some("id-2"));
    assert_eq!(idx.id_by_name("Fixture Æon"), Some("id-3"));
    // Exact UTF-8 match takes precedence even when another card folds to it.
    assert_eq!(idx.id_by_name("Fixture Cafe"), Some("id-4"));
    assert_eq!(idx.id_by_name("Fixture Café"), Some("id-5"));
}

#[test]
fn ascii_folded_lookup_finds_diacritic_and_ligature_cards() {
    let idx = Index::from_cards(Arc::new(vec![
        card("id-plain", "Fixture Plain"),
        card("id-a-upper", "Fixture ÀÁÂÄÃÅĀ"),
        card("id-e-upper", "Fixture ÈÉÊËĒ"),
        card("id-i-upper", "Fixture ÌÍÎÏĪ"),
        card("id-o-upper", "Fixture ÒÓÔÖÕØŌ"),
        card("id-u-upper", "Fixture ÙÚÛÜŪ"),
        card("id-y-upper", "Fixture ÝŸ"),
        card("id-nc-upper", "Fixture ÑÇ"),
        card(
            "id-lower",
            "Fixture àáâäãåā èéêëē ìíîïī òóôöõøō ùúûüū ýÿ ñ ç",
        ),
        card("id-ae", "Fixture Æon Pæan"),
        card("id-oe", "Fixture Œuvre Cœur"),
        card("id-ss", "Fixture Groß ẞtone"),
    ]));

    assert_eq!(idx.id_by_name("Fixture AAAAAAA"), Some("id-a-upper"));
    assert_eq!(idx.id_by_name("Fixture EEEEE"), Some("id-e-upper"));
    assert_eq!(idx.id_by_name("Fixture IIIII"), Some("id-i-upper"));
    assert_eq!(idx.id_by_name("Fixture OOOOOOO"), Some("id-o-upper"));
    assert_eq!(idx.id_by_name("Fixture UUUUU"), Some("id-u-upper"));
    assert_eq!(idx.id_by_name("Fixture YY"), Some("id-y-upper"));
    assert_eq!(idx.id_by_name("Fixture NC"), Some("id-nc-upper"));
    assert_eq!(
        idx.id_by_name("Fixture aaaaaaa eeeee iiiii ooooooo uuuuu yy n c"),
        Some("id-lower")
    );
    assert_eq!(idx.id_by_name("Fixture Aeon Paean"), Some("id-ae"));
    assert_eq!(idx.id_by_name("Fixture Oeuvre Coeur"), Some("id-oe"));
    assert_eq!(idx.id_by_name("Fixture Gross Sstone"), Some("id-ss"));

    // An accented query also resolves to a unique pure-ASCII card.
    assert_eq!(idx.id_by_name("Fixture Pláin"), Some("id-plain"));

    // `position_by_name` stays exact-match only.
    assert_eq!(idx.position_by_name("Fixture Aeon Paean"), None);
    assert_eq!(idx.position_by_name("Fixture Æon Pæan"), Some(9));
}

#[test]
fn ambiguous_folded_collision_returns_none() {
    let idx = Index::from_cards(Arc::new(vec![
        card("id-a", "Fixture Sorél"),
        card("id-b", "Fixture Sorèl"),
        card("id-c", "Fixture Talen"),
        card("id-d", "Fixture Talén"),
        card("id-e", "Fixture Zûr"),
        card("id-f", "Fixture Zûr"),
        card("id-g", "Fixture Bae"),
        card("id-h", "Fixture Bæ"),
    ]));

    // Two distinct accented cards folding to the same ASCII string.
    assert_eq!(idx.id_by_name("Fixture Sorél"), Some("id-a"));
    assert_eq!(idx.id_by_name("Fixture Sorèl"), Some("id-b"));
    assert_eq!(idx.id_by_name("Fixture Sorel"), None);
    assert_eq!(idx.id_by_name("Fixture Sorël"), None);

    // Pure-ASCII card colliding with an accented card.
    assert_eq!(idx.id_by_name("Fixture Talen"), Some("id-c"));
    assert_eq!(idx.id_by_name("Fixture Talén"), Some("id-d"));
    assert_eq!(idx.id_by_name("Fixture Talèn"), None);

    // Two distinct cards sharing an accented name: exact hit keeps first
    // Oracle-id order, while folded fallback refuses the collision.
    assert_eq!(idx.id_by_name("Fixture Zûr"), Some("id-e"));
    assert_eq!(idx.id_by_name("Fixture Zur"), None);

    // Ligature colliding with an exact ASCII spelling.
    assert_eq!(idx.id_by_name("Fixture Bae"), Some("id-g"));
    assert_eq!(idx.id_by_name("Fixture Bæ"), Some("id-h"));
    assert_eq!(idx.id_by_name("Fixture Báe"), None);
}

#[test]
fn non_existent_name_returns_none() {
    let idx = Index::from_cards(Arc::new(vec![
        card("id-1", "Fixture Plain"),
        card("id-2", "Fixture Élan"),
    ]));

    assert_eq!(idx.id_by_name(""), None);
    assert_eq!(idx.id_by_name("Fixture Missing"), None);
    assert_eq!(idx.id_by_name("Fixture Míssing"), None);
    assert_eq!(idx.id_by_name("Fixture 漢字"), None);
    assert_eq!(idx.id_by_name("fixture plain"), None);
    assert_eq!(idx.id_by_name("fixture elan"), None);
}
