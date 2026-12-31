//! Archived 0.5× camera only. Inputs come from the audited Swift extraction.
fn main() -> dimple_vision::Result<()> {
    dimple_vision::ultrawide::run(&std::env::args().skip(1).collect::<Vec<_>>())
}
