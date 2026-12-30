mod capture;
mod experiment;
mod generate;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [op,csv,shots,fit,pred,out] if op=="score"=>experiment::score(csv.as_ref(),shots.as_ref(),fit.as_ref(),pred.as_ref(),out.as_ref()),
        [op, root, out] if op == "train" => experiment::train(root.as_ref(), out.as_ref()),
        [op, model, root, out] if op == "replay" => {
            experiment::replay(model.as_ref(), root.as_ref(), out.as_ref())
        }
        [op, root] if op == "pack" => Ok(lead::compact::pack(root.as_ref())?),
        [op, runs, dir] if op == "early" => generate::early(runs.as_ref(), dir.as_ref()),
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
            " or capture COLLECTION NEW_OUTPUT PER_GROUP, early RUNS FIT_DIR, pack CAPTURES, train RUN NEW_MODEL, replay MODEL FIELD NEW_PREDICTIONS, score CSV SHOTS FIT PREDICTIONS NEW_REPORT"
        )
        .into()),
    }
}
