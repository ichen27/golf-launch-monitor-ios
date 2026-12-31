//! Offline iOS model checks, blind saved-shot exports and validation.
fn main() -> dimple_ios_tools::Result<()> {
    dimple_ios_tools::run(&std::env::args().skip(1).collect::<Vec<_>>())
}
