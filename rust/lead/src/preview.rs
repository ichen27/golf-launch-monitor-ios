//! Standalone browser chart. Embed the audited template and export only the
//! five coefficients and aggregate row/date counts from a local model.
use crate::launch::{self, Air, Coefficients};
use serde::{de::IgnoredAny, Deserialize};
use std::{
    fs::{self, File},
    io::Write,
    path::Path,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const TEMPLATE: &str = include_str!("../../../examples/flight.html");
const DEFAULT: &str = "const coeff = [0.21,0.18,0.10,1.6,3.0];";
const LABEL: &str = "Illustrative coefficients";
const DISCLAIMER: &str = "No camera measurements.";

#[derive(Deserialize)]
struct Model {
    coefficients: Coefficients,
    shots: usize,
    folds: Vec<IgnoredAny>,
}

fn render(bytes: &[u8], template: &str) -> Result<String> {
    let model: Model = serde_json::from_slice(bytes)?;
    launch::simulate(
        [125., 15., 0., 3200., 8.],
        Air::Regulation(model.coefficients),
        0.01,
        0.,
        None,
    )?;
    for token in [DEFAULT, LABEL, DISCLAIMER] {
        if template.matches(token).count() != 1 {
            return Err("unexpected flight chart template".into());
        }
    }
    let coefficients = serde_json::to_string(&model.coefficients)?;
    let label = format!(
        "Calibrated on {} normalized shots across {} dates",
        model.shots,
        model.folds.len()
    );
    Ok(template
        .replace(DEFAULT, &format!("const coeff = {coefficients};"))
        .replace(LABEL, &label)
        .replace(
            DISCLAIMER,
            "Agreement with normalized TrackMan results does not establish outdoor accuracy.",
        ))
}

pub fn export(model: &Path, output: &Path) -> Result<()> {
    let html = render(&fs::read(model)?, TEMPLATE)?;
    File::create_new(output)?.write_all(html.as_bytes())?;
    Ok(())
}

pub fn run(args: &[String]) -> Result<()> {
    let [model, output] = args else {
        return Err("expected preview MODEL NEW_HTML".into());
    };
    export(model.as_ref(), output.as_ref())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;
    const MODEL:&[u8]=br#"{"coefficients":[0.19,0.31,0.2,1.5,4],"shots":30,"folds":[{"held_out":"private-day"},{},{}]}"#;

    #[test]
    fn export_excludes_source_records_and_refuses_replacement() {
        let dir = std::env::temp_dir().join(format!("lead-preview-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let input = dir.join("model.json");
        let output = dir.join("preview.html");
        fs::write(&input, MODEL).unwrap();
        export(&input, &output).unwrap();
        let html = fs::read_to_string(&output).unwrap();
        assert!(!html.contains("private-day") && !html.contains(DEFAULT));
        assert!(html.contains("Calibrated on 30 normalized shots across 3 dates"));
        assert!(html.contains("does not establish outdoor accuracy"));
        assert!(export(&input, &output).is_err());
        assert_eq!(fs::read_to_string(output).unwrap(), html);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn invalid_coefficients_or_ambiguous_templates_fail() {
        assert!(render(
            br#"{"coefficients":[0,0,0,0,0],"shots":1,"folds":[]}"#,
            TEMPLATE
        )
        .is_err());
        assert!(render(MODEL, &TEMPLATE.repeat(2)).is_err());
        assert!(render(MODEL, &TEMPLATE.replace(DEFAULT, "")).is_err());
        assert!(run(&[]).is_err());
    }

    #[test]
    fn browser_matches_regulation_integrator() {
        let shots = [
            [30., 2., -20., 500., -45.],
            [125., 15., 0., 3200., 8.],
            [185., 11., 5., 2400., -15.],
            [80., 48., 10., 10000., 20.],
        ];
        let model: Model = serde_json::from_slice(MODEL).unwrap();
        let html = render(MODEL, TEMPLATE).unwrap();
        let script = html
            .split_once("<script>")
            .unwrap()
            .1
            .split_once("</script>")
            .unwrap()
            .0;
        let cases = serde_json::to_string(&shots).unwrap();
        let program=format!("{script}\nconsole.log(JSON.stringify({cases}.map(x=>{{const f=flight(...x);return [f.carry,f.side,f.peak,f.hang]}})))");
        let out = match Command::new("node").args(["-e", &program]).output() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                eprintln!("Node.js unavailable, skipping browser cross-check");
                return;
            }
            other => other.unwrap(),
        };
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let actual: Vec<[f64; 4]> = serde_json::from_slice(&out.stdout).unwrap();
        let expected = launch::batch(
            &shots,
            &[Air::Regulation(model.coefficients)],
            1. / 240.,
            &[0.],
        )
        .unwrap();
        assert_eq!(actual.len(), expected.len());
        for (web, native) in actual.iter().zip(expected) {
            for (x, y) in web.iter().zip(native.landing) {
                assert!((x - y).abs() < 0.001, "{x} vs {y}");
            }
        }
    }
}
