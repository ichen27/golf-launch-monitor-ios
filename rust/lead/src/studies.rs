//! The help text and dispatcher share one list of enabled study commands.
use super::Result;
use lead::{flight_calibration, portrait, spin_evidence, venue, video_club};
mod archive;
mod mounts;

type Handler = fn(&str, &[String]) -> Result<()>;
const COMMANDS: &[(&[&str], Handler)] = &[
    (&["mount-study", "mount-framing"], mounts::run),
    (&["omni-lie"], archive::lie),
    (&["rtx-audit"], archive::audit),
    (&["temporal-score"], archive::temporal_score),
    (&["impact-session"], |_, rest| {
        lead::flight::material::session::run(rest)
    }),
    (&["field-physics"], |_, rest| {
        Ok(spin_evidence::simulation::physics::run(rest)?)
    }),
    (&["trackman-kit"], |_, rest| {
        lead::flight::material::trackman::kit::run(rest)
    }),
    (&["trackman-replay"], |_, rest| {
        lead::flight::material::trackman::run(rest)
    }),
    (&["omni-review"], |_, rest| {
        venue::omni_stage::review::run(rest)
    }),
    (&["spin-prior"], |_, rest| {
        lead::impact::evaluation::prior::run(rest)
    }),
    (&["shared-scenes"], |_, rest| {
        venue::indoor::shared::run(rest)
    }),
    (&["material-review"], |_, rest| {
        lead::flight::material::run(rest)
    }),
    (&["omni-interiors"], |_, rest| {
        venue::indoor::interiors::run(rest)
    }),
    (&["joint-dynamics"], |_, rest| {
        venue::variants::orbit::dynamics::run(rest)
    }),
    (&["omni-device"], |_, rest| {
        venue::omni_stage::device::run(rest)
    }),
    (&["omni-pathtrace"], |_, rest| {
        venue::omni_render::pathtrace::run(rest)
    }),
    (&["omni-swing-movies"], |_, rest| {
        venue::variants::scenes::movies::run(rest)
    }),
    (&["omni-swing-capture"], |_, rest| {
        venue::flight_study::movie::acquire::review::run(rest)
    }),
    (&["omni-fairway"], |_, rest| {
        venue::variants::scenes::fairway::run(rest)
    }),
    (
        &[
            "indoor-score",
            "transfer-score",
            "trail-room-score",
            "transfer-departure",
        ],
        venue::indoor::run,
    ),
    (&["omni-venues"], |_, rest| {
        venue::variants::scenes::run(rest)
    }),
    (&["swing-audit"], |_, rest| {
        venue::variants::orbit::audit::run(rest)
    }),
    (
        &["behind-video", "ground-video", "field-live3d"],
        venue::capture::run,
    ),
    (&["field-camera"], |_, rest| {
        Ok(spin_evidence::simulation::images::field::camera::run(rest)?)
    }),
    (&["field-benchmark"], |_, rest| {
        Ok(spin_evidence::simulation::images::field::benchmark::run(
            rest,
        )?)
    }),
    (&["club-library"], |_, rest| {
        Ok(video_club::library::run(rest)?)
    }),
    (&["engine-video-score"], |_, rest| {
        Ok(spin_evidence::dual::engine::run_score(rest)?)
    }),
    (&["motion-score"], |_, rest| {
        Ok(spin_evidence::simulation::images::motion::score::run(rest)?)
    }),
    (&["motion-report"], |_, rest| {
        Ok(spin_evidence::simulation::images::motion::report::run(
            rest,
        )?)
    }),
    (&["matched-finish"], |_, rest| {
        Ok(video_club::matched::finish::run(rest)?)
    }),
    (&["range-reference"], |_, rest| {
        Ok(video_club::matched::reference::run(rest)?)
    }),
    (&["range-review"], |_, rest| {
        Ok(video_club::matched::reference::gallery::run(rest)?)
    }),
    (&["swing-fidelity"], |_, rest| {
        venue::variants::axis::fidelity::run(rest)
    }),
    (&["matched-review"], |_, rest| {
        Ok(video_club::matched::review::run(rest)?)
    }),
    (&["matched-pair"], |_, rest| {
        Ok(video_club::matched::pair::run(rest)?)
    }),
    (&["matched-camera"], |_, rest| {
        Ok(video_club::matched::camera::run(rest)?)
    }),
    (&["matched-reference"], |_, rest| {
        Ok(video_club::matched::measure::run(rest)?)
    }),
    (&["swing-orbit"], |_, rest| {
        venue::variants::orbit::run(rest)
    }),
    (&["swing-review"], |_, rest| {
        Ok(video_club::render::review::run(rest)?)
    }),
    (&["omni-scan-export"], |_, rest| {
        venue::omni_render::scan::export::run(rest)
    }),
    (&["swing-film"], |_, rest| {
        Ok(video_club::render::film::run(rest)?)
    }),
    (&["swing-bind"], |_, rest| {
        Ok(video_club::golfer::binding::run(rest)?)
    }),
    (&["swing-skeleton"], |_, rest| {
        Ok(video_club::golfer::skeleton::run(rest)?)
    }),
    (&["turf-validation"], |_, rest| {
        venue::variants::turf::validation::run(rest)
    }),
    (&["swing-mannequin"], |_, rest| {
        Ok(video_club::golfer::mannequin::run(rest)?)
    }),
    (&["divot-stage", "shot-physics"], venue::variants::turf::run),
    (
        &["omni-phone", "omni-lens", "omni-reference", "omni-library"],
        |op, rest| venue::omni_stage::run(op, rest),
    ),
    (&["portrait-club-score"], |_, rest| {
        Ok(video_club::portrait::score::run(rest)?)
    }),
    (&["trajectory-score"], |_, rest| {
        Ok(spin_evidence::simulation::trajectory::score::run(rest)?)
    }),
    (&["video-detail-golfer"], |_, rest| {
        Ok(video_club::golfer::run(rest)?)
    }),
    (&["whole-pose"], |_, rest| {
        venue::omni_render::whole::pose::run(rest)
    }),
    (&["video-club-render"], |_, rest| {
        Ok(video_club::render::run(rest)?)
    }),
    (&["video-detail-phone"], |_, rest| {
        Ok(video_club::render::phone::run(rest)?)
    }),
    (&["omni-pair"], |_, rest| {
        Ok(video_club::render::pair::run(rest)?)
    }),
    (&["omni-grasp"], |_, rest| {
        venue::variants::grip::legacy::run(rest)
    }),
    (&["swing-grip"], |_, rest| venue::variants::grip::run(rest)),
    (&["coverage-report"], |_, rest| {
        Ok(spin_evidence::simulation::coverage::run(rest)?)
    }),
    (&["video-club-compare"], |_, rest| {
        Ok(video_club::compare::run(rest)?)
    }),
    (&["swing-axis", "swing-source"], venue::variants::axis::run),
    (&["video-club-observe"], |_, rest| {
        Ok(video_club::observe::run(rest)?)
    }),
    (&["shared-rig"], |_, rest| venue::variants::rig::run(rest)),
    (&["video-club-dynamics"], |_, rest| {
        Ok(video_club::validation::dynamics::run(rest)?)
    }),
    (&["video-club-validate"], |_, rest| {
        Ok(video_club::validation::run(rest)?)
    }),
    (&["lead-field"], |_, rest| {
        venue::ultrawide::field::run(rest)
    }),
    (&["video-club-export"], |_, rest| {
        Ok(video_club::export::run(rest)?)
    }),
    (
        &["lead-trigger-audit", "lead-trigger-replay"],
        venue::ultrawide::trigger::run,
    ),
    (&["lead-rtx"], |_, rest| {
        venue::flight_study::movie::acquire::sweep::lead::run(rest)
    }),
    (&["video-swing-pose"], |_, rest| {
        Ok(video_club::rig::pose::run(rest)?)
    }),
    (&["app-rtx"], |_, rest| {
        venue::flight_study::movie::acquire::run(rest)
    }),
    (&["benchmark-score", "launch-comparison"], |op, rest| {
        Ok(spin_evidence::contrast::benchmark::launch::run(
            rest,
            op == "launch-comparison",
        )?)
    }),
    (&["burst-replay"], |_, rest| {
        Ok(spin_evidence::contrast::run(rest)?)
    }),
    (&["calibration-csv"], |_, rest| {
        let [input, columns @ ..] = rest else {
            return Err("expected calibration-csv FILE COLUMNS".into());
        };
        Ok(flight_calibration::chronology::csv_columns(
            input.as_ref(),
            columns,
            std::io::stdout().lock(),
        )?)
    }),
    (&["camera-movie"], |_, rest| {
        venue::flight_study::movie::run(rest)
    }),
    (&["club-delivery"], |_, rest| {
        venue::variants::delivery::run(rest)
    }),
    (&["club-pose"], |_, rest| {
        Ok(spin_evidence::contrast::pose::run(rest)?)
    }),
    (&["club-rotation"], |_, rest| {
        Ok(spin_evidence::contrast::rotation::run(rest)?)
    }),
    (&["contact-motion"], |_, rest| {
        Ok(spin_evidence::contrast::motion::run(rest)?)
    }),
    (&["continuous-camera"], |_, rest| {
        venue::flight_study::continuous::run(rest)
    }),
    (&["delivery-calibration"], |_, rest| {
        Ok(spin_evidence::delivery::run(rest)?)
    }),
    (&["expansion-plan", "sweep-plan"], |op, rest| {
        venue::variants::run(op, rest)
    }),
    (&["expansion-report"], |_, rest| {
        venue::flight_study::expansion::run(rest)
    }),
    (&["expansion-rtx"], |_, rest| {
        venue::flight_study::movie::acquire::expansion::run(rest)
    }),
    (&["export-study-spin"], |_, rest| {
        Ok(spin_evidence::burst::run(rest)?)
    }),
    (&["flight-bearings"], |_, rest| {
        venue::flight_study::bearings::run(rest)
    }),
    (&["flight-calibration"], |_, rest| {
        Ok(flight_calibration::run(rest)?)
    }),
    (&["flight-field"], |_, rest| {
        venue::flight_study::field::run(rest)
    }),
    (&["flight-report"], |_, rest| {
        venue::flight_study::report::run(rest)
    }),
    (&["flight-residual"], |_, rest| {
        venue::flight_study::residual::run(rest)
    }),
    (&["flight-score"], |_, rest| {
        venue::flight_study::score::run(rest)
    }),
    (&["flight-study"], |_, rest| venue::flight_study::run(rest)),
    (&["flight-validation"], |_, rest| {
        venue::flight_study::validation::run(rest)
    }),
    (
        &["iron-reconstruction", "iron-calibration", "iron-history"],
        |op, rest| venue::iron::run(op, rest),
    ),
    (&["iron-speed", "iron-face"], |op, rest| {
        Ok(spin_evidence::contrast::iron::run(rest, op == "iron-face")?)
    }),
    (&["joint-strikes"], |_, rest| {
        Ok(spin_evidence::contact::run(rest)?)
    }),
    (&["lead-club"], |_, rest| venue::ultrawide::club::run(rest)),
    (&["lead-rtx-audit"], |_, rest| {
        venue::ultrawide::audit::run(rest)
    }),
    (&["lead-temporal-extract"], |_, rest| {
        venue::ultrawide::samples::run(rest)
    }),
    (&["lead-temporal-score"], |_, rest| {
        venue::ultrawide::score::run(rest)
    }),
    (&["lead-video"], |_, rest| {
        venue::ultrawide::video::run(rest)
    }),
    (&["measurement-splits"], |_, rest| {
        venue::flight_study::splits::run(rest)
    }),
    (&["native-detector-eval"], |_, rest| {
        venue::flight_study::movie::acquire::sweep::native::evaluation::run(rest)
    }),
    (&["native-detector-pack"], |_, rest| {
        venue::flight_study::movie::acquire::sweep::pack::run(rest)
    }),
    (&["native-detector-sweep"], |_, rest| {
        venue::flight_study::movie::acquire::sweep::native::sweep(rest)
    }),
    (&["native-detector"], |_, rest| {
        venue::flight_study::movie::acquire::sweep::native::run(rest)
    }),
    (&["omni-eval"], |_, rest| venue::check::run(rest)),
    (&["phone-response"], |_, rest| {
        venue::flight_study::response::run(rest)
    }),
    (&["physics-review"], |_, rest| Ok(venue::review::run(rest)?)),
    (
        &["portrait-attribution", "portrait-motion-score"],
        |op, rest| {
            Ok(flight_calibration::portrait::run(
                rest,
                op == "portrait-motion-score",
            )?)
        },
    ),
    (&["portrait-benchmark"], |_, rest| {
        Ok(flight_calibration::portrait::benchmark::run(rest)?)
    }),
    (&["portrait-score"], |_, rest| {
        Ok(portrait::score::run(rest)?)
    }),
    (&["pose-replay", "rotation-replay"], |op, rest| {
        Ok(spin_evidence::replay::run(rest, op == "pose-replay")?)
    }),
    (&["recorded-camera"], |_, rest| {
        venue::flight_study::recorded::run(rest)
    }),
    (&["rotation-limit"], |_, rest| {
        Ok(spin_evidence::contrast::rotation_limit::run(rest)?)
    }),
    (&["screen-check", "contrast-benchmark"], |op, rest| {
        Ok(spin_evidence::contrast::benchmark::run(
            rest,
            op == "screen-check",
        )?)
    }),
    (&["spin-session"], |_, rest| {
        Ok(spin_evidence::run_session(rest)?)
    }),
    (&["sweep-rtx"], |_, rest| {
        venue::flight_study::movie::acquire::sweep::run(rest)
    }),
    (&["swing-fingers"], |_, rest| {
        venue::variants::fingers::run(rest)
    }),
    (&["temporal-real"], |_, rest| {
        venue::flight_study::movie::temporal::run(rest)
    }),
    (&["variant-recoil"], |_, rest| {
        venue::variants::recoil::run(rest)
    }),
    (&["venue-visibility"], |_, rest| {
        Ok(venue::visibility::run(rest)?)
    }),
    (&["video-club-assets"], |_, rest| {
        Ok(video_club::assets::run(rest)?)
    }),
    (&["video-club-camera"], |_, rest| {
        Ok(video_club::camera::run(rest)?)
    }),
    (&["video-club-projection"], |_, rest| {
        Ok(video_club::projection::run(rest)?)
    }),
    (&["video-swing-bind"], |_, rest| {
        Ok(video_club::rig::bind::run(rest)?)
    }),
    (&["video-swing-library"], |_, rest| {
        Ok(video_club::rig::library::run(rest)?)
    }),
    (&["view-demo"], |_, rest| {
        Ok(portrait::views::demo::run(rest)?)
    }),
    (&["view-score"], |_, rest| {
        Ok(portrait::views::score::run(rest)?)
    }),
    (&["whole-calibration"], |_, rest| {
        Ok(spin_evidence::dual::calibration::run(rest)?)
    }),
    (&["whole-flight"], |_, rest| {
        Ok(flight_calibration::chronology::run(rest)?)
    }),
];

pub fn run(name: &str, arguments: &[String]) -> Option<Result<()>> {
    let (_, action) = COMMANDS.iter().find(|(group, _)| group.contains(&name))?;
    Some(action(name, arguments))
}
pub fn help() -> String {
    let mut list: Vec<_> = COMMANDS
        .iter()
        .flat_map(|(names, _)| names.iter().copied())
        .collect();
    list.sort_unstable();
    list.join("\n  ")
}
#[test]
fn unique_routes() {
    let names = help();
    let routes = names.lines().map(str::trim).collect::<Vec<_>>();
    assert!(routes.windows(2).all(|p| p[0] < p[1]));
    assert!(routes.contains(&"view-demo") && routes.contains(&"flight-calibration"));
    assert!(routes.contains(&"engine-video-score"));
    for disabled in [
        "engine-video",
        "motion-infer",
        "motion-study",
        "multiview",
        "rear-height",
        "range-capture",
        "matched-stage",
    ] {
        assert!(run(disabled, &[]).is_none());
    }
    assert!(!routes.contains(&"rtx-setup"));
}
