use gtd_core::{Access, Library};
fn main() -> Result<(), gtd_core::Error> {
    let path = std::env::args_os().nth(1).expect("provide a library path");
    assert!(std::path::Path::new(&path).is_file(), "library missing");
    let library = Library::open(path)?;
    for list in [
        gtd_core::List::All,
        gtd_core::List::History,
        gtd_core::List::MaybeLater,
        gtd_core::List::Dropped,
    ] {
        for task in library.rows(Access::Owner, list)? {
            println!("{task:?}");
        }
    }
    for note in library.search_notes(Access::Owner, "")? {
        println!("{note:?}");
    }
    Ok(())
}
