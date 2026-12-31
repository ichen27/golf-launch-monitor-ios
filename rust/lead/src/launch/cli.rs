//! Single-shot reference calculation with optional trace to first landing.
use super::{simulate, Air, Coefficients, FoamAir, Shot, Trace, INITIAL, OUTPUTS};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::{
    fs::{self, File},
    io::{BufWriter, Write},
    path::Path,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const USAGE: &str =
    "lead flight MPH ELEVATION_DEG HEADING_DEG RPM TILT_DEG [--model MODEL.json | --foam-grams G --diameter-mm MM] [--hz HZ] [--trace NEW.csv]";

#[derive(Deserialize)]
struct Profile {
    coefficients: Coefficients,
}

fn save(path: &Path, trace: &Trace) -> Result<()> {
    let mut writer = BufWriter::new(File::create_new(path)?);
    writeln!(writer, "seconds,forward_m,right_m,up_m")?;
    for [t, x, y, z] in trace {
        writeln!(writer, "{t:.8},{x:.8},{y:.8},{z:.8}")?;
    }
    writer.flush()?;
    Ok(())
}

pub(super) fn calculate(args: &[String]) -> Result<Value> {
    let mut numbers = Vec::new();
    let mut model = None;
    let mut trace = None;
    let (mut grams, mut diameter, mut frequency) = (None, None, None);
    let mut rest = args.iter().map(String::as_str);
    while let Some(arg) = rest.next() {
        if arg.starts_with("--") {
            let (name, file) = if let Some((name, path)) = arg.split_once('=') {
                (name, path)
            } else {
                (arg, rest.next().ok_or(USAGE)?)
            };
            match name {
                "--model" if model.is_none() => model = Some(Path::new(file)),
                "--foam-grams" if grams.is_none() => grams = Some(file.parse::<f64>()?),
                "--diameter-mm" if diameter.is_none() => diameter = Some(file.parse::<f64>()?),
                "--hz" if frequency.is_none() => frequency = Some(file.parse::<f64>()?),
                "--trace" if trace.is_none() => trace = Some(Path::new(file)),
                _ => return Err(USAGE.into()),
            }
        } else {
            numbers.push(arg.parse::<f64>().map_err(|_| USAGE)?);
        }
    }
    let shot: Shot = numbers.try_into().map_err(|_| USAGE)?;
    let air = match (model, grams, diameter) {
        (None, None, None) => Air::Regulation(INITIAL),
        (Some(file), None, None) => {
            Air::Regulation(serde_json::from_slice::<Profile>(&fs::read(file)?)?.coefficients)
        }
        (None, Some(g), Some(mm)) => Air::Foam(FoamAir::new(g, mm)),
        _ => return Err(USAGE.into()),
    };
    let mut path = Trace::new();
    let out = simulate(
        shot,
        air,
        1. / frequency.unwrap_or(240.),
        0.,
        trace.map(|_| &mut path),
    )?;
    if let Some(file) = trace {
        save(file, &path)?;
    }
    let fields = OUTPUTS
        .into_iter()
        .zip(out.landing)
        .map(|(key, y)| (key.to_owned(), json!((y * 1e4).round_ties_even() / 1e4)))
        .collect::<Map<String, Value>>();
    Ok(Value::Object(fields))
}

pub fn run(args: &[String]) -> Result<()> {
    if matches!(args,[key] if key=="-h" || key=="--help") {
        println!(
            "{USAGE}\nTrace positions are in metres through first landing. Default 240 Hz. Foam uses still air, texture 0.5 and decay 0.24/s."
        );
        return Ok(());
    }
    println!("{}", serde_json::to_string_pretty(&calculate(args)?)?);
    Ok(())
}
