//! `Subtypes::lookup` reads an assigned subtype id without minting a new one
//! (CR 205.3, #482).

gx_alloc::install!();

use gx_compile::filter::Subtypes;

#[test]
fn lookup_never_mints() -> Result<(), String> {
    let st = Subtypes::default();
    let forest = st.id("Forest")?;
    assert_eq!(st.lookup("Swamp"), 0);
    assert_eq!(st.len(), 1);
    assert_eq!(st.names(), vec![("Forest".to_owned(), forest)]);
    let island = st.id("Island")?;
    assert_eq!(island, forest + 1);
    assert_eq!(st.lookup("Swamp"), 0);
    assert_eq!(st.len(), 2);
    Ok(())
}

#[test]
fn lookup_returns_the_given_id() -> Result<(), String> {
    let st = Subtypes::default();
    let forest = st.id("Forest")?;
    let elf = st.id("Elf")?;
    assert_ne!(forest, 0);
    assert_ne!(elf, 0);
    assert_ne!(forest, elf);
    assert_eq!(st.lookup("Forest"), forest);
    assert_eq!(st.lookup("Elf"), elf);
    assert_eq!(st.len(), 2);
    Ok(())
}
