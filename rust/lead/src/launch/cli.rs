//! Single-shot reference calculation at 240 Hz.
use super::{simulate, Air, Coefficients, Shot, Trace, INITIAL, OUTPUTS};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::{
    fs::{self, File},
    io::{BufWriter, Write},
    path::Path,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const USAGE: &str =
    "lead flight MPH ELEVATION_DEG HEADING_DEG RPM TILT_DEG [--model MODEL.json] [--trace NEW.csv]";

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
                "--trace" if trace.is_none() => trace = Some(Path::new(file)),
                _ => return Err(USAGE.into()),
            }
        } else {
            numbers.push(arg.parse::<f64>().map_err(|_| USAGE)?);
        }
    }
    let shot: Shot = numbers.try_into().map_err(|_| USAGE)?;
    let coefficients = match model {
        None => INITIAL,
        Some(file) => serde_json::from_slice::<Profile>(&fs::read(file)?)?.coefficients,
    };
    let mut path = Trace::new();
    let out = simulate(
        shot,
        Air::Regulation(coefficients),
        1. / 240.,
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
            "{USAGE}\nTrace positions are in metres, sampled at 240 Hz through first landing."
        );
        return Ok(());
    }
    println!("{}", serde_json::to_string_pretty(&calculate(args)?)?);
    Ok(())
}
