mod capture;
mod generate;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [op, collection, output, cap] if op == "capture" => {
            capture::run(collection.as_ref(), output.as_ref(), cap.parse()?)
        }
        [op, shots, folds, fit, pilot, package, output]
            if matches!(op.as_str(), "generate" | "generate-raised") =>
        {
            generate::run(
                shots.as_ref(),
                folds.as_ref(),
                fit.as_ref(),
                pilot.as_ref(),
                package.as_ref(),
                output.as_ref(),
                op == "generate-raised",
            )
        }
        _ => Err(concat!(
            "expected generate[-raised] SHOTS FOLDS FIT_DIR PILOT PACKAGE NEW_OUTPUT",
            " or capture COLLECTION NEW_OUTPUT PER_GROUP"
        )
        .into()),
    }
}
