use lead::impact;
mod capture;
mod experiment;
mod generate;
mod studies;
const USAGE:&str=concat!(
            "expected grid PLAN NEW_REPORT, historical pilot[-check|-render] PACKAGE FIT_DIR COLLECTION [OPTIONS], dataset audit|review-targets|review-score, rtx SCENE --check-only, ",
            "arc saved|paired, grip [--grip FILE --club NAME], spin-study PRIMARY_CSV HELD_DATE [--exclude DATE], charts [EXAMPLES], evaluate CSV NEW_REPORT, preview MODEL NEW_HTML, proposals CLIPS SWIFT_BRIDGE NEW_REPORT, flight MPH ELEVATION HEADING RPM TILT [--model MODEL] [--trace PATH], hybrid|architecture train|score|predict, score-new FIT_DIR NEW_EVIDENCE NEW_REPORT, fit-scenes EVIDENCE PATHS THROUGH CHOICES NEW_DIR, ",
            "evidence PATHS NEW_DIR [SURVEYS], verify-evidence DIR, split SHOTS TRANSFER_FROM NEW_FOLDS, ",
            "pose-study COLLECTION PROJECTED NEW_DIR, impact-study FAMILY SHOTS SOURCES REFERENCE MANIFEST_SHA256 NEW_DIR, ",
            "fit-impact SHOTS FOLDS FAMILY HEAD VARIANT NEW_BUNDLE, predict-impact BUNDLE ROWS NEW_OUTPUT, ",
            "generate-setup SHOTS FOLDS FIT_DIR PILOT PACKAGE STRIKE_DIRECTORY NEW_OUTPUT or generate[-raised|-near] SHOTS FOLDS FIT_DIR PILOT PACKAGE NEW_OUTPUT",
            " or capture[-compact] COLLECTION NEW_OUTPUT PER_GROUP, early RUNS FIT_DIR, pack CAPTURES, train RUN NEW_MODEL, train-calibrated BASE EXTRA nominal|GRID_REPORT NEW_MODEL, burst MODEL STRIKE_DIRECTORY NEW_JSON, replay MODEL FIELD NEW_PREDICTIONS, strike-review REPORT NEW_DIR [NOTES_CSV], strike-frames FIELD REPLAY NEW_DIR, impact-replay FIELD REPLAY FONT NEW_DIR, swing-overlay FIELD TRACKS CONTACT FONT NEW_DIR, contact-predict FIELD TRACKS NEW_JSON, contact-score PREDICTIONS REPORT NEW_JSON, strike-controls NEW_JSON, label-geometry COLLECTION NEW_DIR, observe-scenes MODEL RUN NEW_JSON, score MATCHES BASELINE PREDICTIONS NEW_REPORT, score-archive CSV SHOTS FIT PREDICTIONS NEW_REPORT"
        );
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if let [name, rest @ ..] = args.as_slice() {
        if matches!(name.as_str(), "--help" | "-h" | "help") {
            println!("{USAGE}\n\nStudy commands\n  {}", studies::help());
            return Ok(());
        }
        if let Some(result) = studies::run(name, rest) {
            return result;
        }
    }
    match args.as_slice() {
        [op, rest @ ..] if op == "rtx" => lead::rtx::run(rest),
        [op, ..] if matches!(op.as_str(), "pilot" | "pilot-check" | "pilot-render") => {
            Ok(lead::pilot::run(&args)?)
        }
        [op, rest @ ..] if op == "dataset" => lead::dataset::run(rest),
        [op, source, report] if op == "evaluate" => {
            impact::evaluation::run(source.as_ref(), report.as_ref())
        }
        [op, rest @ ..] if op == "grid" => Ok(lead::grid::run(rest)?),
        [op, rest @ ..] if op == "arc" => lead::arc::run(rest),
        [op, rest @ ..] if op == "grip" => lead::grip::run(rest),
        [op, rest @ ..] if op == "spin-study" => impact::spin::run(rest),
        [op, rest @ ..] if op == "charts" => lead::charts::run(rest),
        [op, rest @ ..] if op == "preview" => lead::preview::run(rest),
        [op, rest @ ..] if op == "proposals" => lead::proposals::run(rest),
        [op, rest @ ..] if op == "flight" => lead::launch::run(rest),
        [op, args @ ..] if matches!(op.as_str(), "hybrid" | "architecture") => {
            impact::experiment::run(op, args)
        }
        [op, fit, evidence, out] if op == "score-new" => {
            impact::prospective::run(fit.as_ref(), evidence.as_ref(), out.as_ref())
        }
        [op, folder, paths, through, choices, new_dir] if op == "fit-scenes" => {
            impact::scene_fit::fit(
                folder.as_ref(),
                paths.as_ref(),
                through,
                choices.as_ref(),
                new_dir.as_ref(),
            )
        }
        [op, folder] if op == "verify-evidence" => {
            println!("{}", impact::evidence::verify(folder.as_ref())?);
            Ok(())
        }
        [op, paths, output, rest @ ..] if op == "evidence" && rest.len() <= 1 => {
            let surveys = rest.first().map(|s| s.as_ref());
            println!(
                "{}",
                impact::evidence::write_inventory(paths.as_ref(), output.as_ref(), surveys)?
            );
            Ok(())
        }
        [op, shots, start, out] if op == "split" => {
            impact::run::split(shots.as_ref(), start, out.as_ref())
        }
        [op, family, shots, sources, reference, pin, out] if op == "impact-study" => {
            impact::study::run(
                family,
                shots.as_ref(),
                sources.as_ref(),
                reference.as_ref(),
                pin,
                out.as_ref(),
            )
        }
        [op, shots, folds, family, head, variant, out] if op == "fit-impact" => impact::run::fit(
            shots.as_ref(),
            folds.as_ref(),
            family,
            head,
            variant,
            out.as_ref(),
        ),
        [op, bundle, input, output] if op == "predict-impact" => {
            impact::run::predict(bundle.as_ref(), input.as_ref(), output.as_ref())
        }
        [op, csv, baseline, pred, out] if op == "score" => {
            experiment::score_main(csv.as_ref(), baseline.as_ref(), pred.as_ref(), out.as_ref())
        }
        [op, csv, shots, fit, pred, out] if op == "score-archive" => experiment::score(
            csv.as_ref(),
            shots.as_ref(),
            fit.as_ref(),
            pred.as_ref(),
            out.as_ref(),
        ),
        [op, base, extra, lens, out] if op == "train-calibrated" => {
            experiment::train_calibrated(base.as_ref(), extra.as_ref(), lens, out.as_ref())
        }
        [op, root, out] if op == "train" => experiment::train(root.as_ref(), out.as_ref()),
        [op, model, root, out] if op == "burst" => {
            experiment::burst(model.as_ref(), root.as_ref(), out.as_ref())
        }
        [op, field, tracks, out] if op == "contact-predict" => {
            experiment::contact::run(field.as_ref(), tracks.as_ref(), out.as_ref())
        }
        [op, predictions, report, out] if op == "contact-score" => {
            experiment::contact::score::run(predictions.as_ref(), report.as_ref(), out.as_ref())
        }
        [op, field, tracks, contact, font, dir] if op == "swing-overlay" => {
            experiment::overlay::run(
                field.as_ref(),
                tracks.as_ref(),
                contact.as_ref(),
                font.as_ref(),
                dir.as_ref(),
            )
        }
        [op, field, report, font, dir] if op == "impact-replay" => {
            experiment::through::run(field.as_ref(), report.as_ref(), font.as_ref(), dir.as_ref())
        }
        [op, field, report, dir] if op == "strike-frames" => {
            experiment::strike_review::frames(field.as_ref(), report.as_ref(), dir.as_ref())
        }
        [op, report, dir, notes @ ..] if op == "strike-review" && notes.len() <= 1 => {
            experiment::strike_review::run(
                report.as_ref(),
                dir.as_ref(),
                notes.first().map(|n| n.as_ref()),
            )
        }
        [op, out] if op == "strike-controls" => experiment::observed::controls_report(out.as_ref()),
        [op, root, labels, out] if op == "pose-study" => {
            experiment::pose_study::run(root.as_ref(), labels.as_ref(), out.as_ref())
        }
        [op, root, out] if op == "label-geometry" => {
            experiment::observed::export(root.as_ref(), out.as_ref())
        }
        [op, model, root, out] if op == "observe-scenes" => {
            experiment::observed::dev(model.as_ref(), root.as_ref(), out.as_ref())
        }
        [op, model, root, out] if op == "replay" => {
            experiment::replay(model.as_ref(), root.as_ref(), out.as_ref())
        }
        [op, root] if op == "pack" => Ok(lead::compact::pack(root.as_ref())?),
        [op, runs, dir] if op == "early" => generate::early(runs.as_ref(), dir.as_ref()),
        [op, collection, output, cap] if op == "capture" || op == "capture-compact" => {
            capture::run(
                collection.as_ref(),
                output.as_ref(),
                cap.parse()?,
                op == "capture-compact",
            )
        }
        [op, shots, folds, fit, pilot, package, strike, output] if op == "generate-setup" => {
            let cam = lead::field::scene_setup(strike.as_ref())?;
            generate::run(
                shots.as_ref(),
                folds.as_ref(),
                fit.as_ref(),
                pilot.as_ref(),
                package.as_ref(),
                output.as_ref(),
                generate::Variant::Setup(&cam),
            )
        }
        [op, shots, folds, fit, pilot, package, output]
            if matches!(
                op.as_str(),
                "generate" | "generate-raised" | "generate-near"
            ) =>
        {
            generate::run(
                shots.as_ref(),
                folds.as_ref(),
                fit.as_ref(),
                pilot.as_ref(),
                package.as_ref(),
                output.as_ref(),
                match op.as_str() {
                    "generate-raised" => generate::Variant::Raised,
                    "generate-near" => generate::Variant::Near,
                    _ => generate::Variant::Standard,
                },
            )
        }
        _ => Err(USAGE.into()),
    }
}
