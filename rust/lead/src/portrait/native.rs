//! Feed only calibrated window metadata and grayscale pixels to the native
//! detector. Keep partial runs isolated until the child exits successfully.
use super::*;
use std::{
    io::{BufRead, Write},
    os::unix::fs::symlink,
    process::{Command, Stdio},
};
const FIELDS: [&str; 10] = [
    "mode", "station", "club", "eye", "matrix", "focal", "offset", "address", "scan", "exposure",
];

fn predict(
    input: &mut impl Write,
    output: &mut impl BufRead,
    id: &str,
    meta: &Value,
    pixels: &[u8],
) -> Result<Vec<u8>> {
    if meta["mode"] != "portrait" || meta["station"] != "trailArm" || pixels.len() != COUNT {
        return Err("expected a calibrated trail-arm burst".into());
    }
    let mut payload = serde_json::json!({"id":id});
    for name in FIELDS {
        payload[name] = meta
            .get(name)
            .ok_or_else(|| format!("missing {name}"))?
            .clone();
    }
    if let Some(height) = meta.get("teeMM") {
        payload["teeMM"] = height.clone();
    }
    let header = serde_json::to_vec(&payload).map_err(err)?;
    let size = u32::try_from(header.len()).map_err(err)?;
    input.write_all(&size.to_le_bytes()).map_err(err)?;
    input.write_all(&header).map_err(err)?;
    input.write_all(pixels).map_err(err)?;
    input.flush().map_err(err)?;
    let mut line = Vec::new();
    output.read_until(b'\n', &mut line).map_err(err)?;
    if serde_json::from_slice::<Value>(&line).map_err(err)?["id"] != id {
        return Err(format!("incomplete native prediction for {id}"));
    }
    Ok(line)
}
pub fn run(inputs: &Path, models: &Path, destination: &Path, binary: &Path) -> Result<usize> {
    validate_models(models)?;
    let mut files = fs::read_dir(inputs)
        .map_err(err)?
        .map(|e| e.map(|e| e.path()))
        .collect::<std::io::Result<Vec<_>>>()
        .map_err(err)?;
    files.retain(|p| p.extension().and_then(|s| s.to_str()) == Some("json"));
    files.sort();
    if files.is_empty() {
        return Err("expected calibrated JSON and JPEG windows".into());
    }
    if destination.try_exists().map_err(err)? {
        return Err("destination exists".into());
    }
    let parent = destination
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent).map_err(err)?;
    let scratch = tempfile::tempdir_in(parent).map_err(err)?;
    let exe = scratch.path().join("native");
    fs::copy(binary, &exe).map_err(err)?;
    symlink(
        models.canonicalize().map_err(err)?,
        scratch.path().join("Portrait"),
    )
    .map_err(err)?;
    let path = scratch.path().join("predictions.jsonl");
    let mut result = fs::File::create_new(&path).map_err(err)?;
    let mut runner = Command::new(exe)
        .env_remove("DIMPLE_PORTRAIT_DIR")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(err)?;
    let stream = (|| -> Result<()> {
        let mut input = runner.stdin.take().ok_or("missing native input")?;
        let mut output = BufReader::new(runner.stdout.take().ok_or("missing native output")?);
        for (n, file) in files.iter().enumerate() {
            let (meta, pixels) = read_window(file)?;
            let id = file
                .file_stem()
                .and_then(|s| s.to_str())
                .ok_or("invalid input name")?;
            result
                .write_all(&predict(&mut input, &mut output, id, &meta, &pixels)?)
                .map_err(err)?;
            if (n + 1) % 100 == 0 {
                eprintln!("{} {}", n + 1, files.len());
            }
        }
        input.write_all(&[0; 4]).map_err(err)
    })();
    if stream.is_err() {
        let _ = runner.kill();
    }
    let status = runner.wait().map_err(err)?;
    stream?;
    if !status.success() {
        return Err("portrait burst evaluation failed".into());
    }
    result.sync_all().map_err(err)?;
    fs::hard_link(path, destination).map_err(err)?;
    Ok(files.len())
}

#[test]
fn wire_excludes_answers_and_rejects_reordered_responses() -> Result<()> {
    let meta = serde_json::json!({"mode":"portrait","station":"trailArm","club":"7i","eye":[1,2,3],"matrix":[[1,0,0],[0,1,0],[0,0,1]],"focal":677,"offset":[0,0],"address":[200,100],"scan":0.004,"exposure":0.001,"teeMM":6,"answer":"withheld"});
    let response = b"{\"id\":\"window\",\"values\":null,\"track\":[]}\n";
    let mut bytes = vec![];
    let pixels = vec![71; COUNT];
    assert_eq!(
        predict(&mut bytes, &mut &response[..], "window", &meta, &pixels)?,
        response
    );
    let size = u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize;
    let payload: Value = serde_json::from_slice(&bytes[4..4 + size]).map_err(err)?;
    assert_eq!(payload["teeMM"], 6);
    assert_eq!(payload["id"], "window");
    assert!(payload.get("answer").is_none());
    assert_eq!(bytes[4 + size..], pixels);
    assert!(predict(&mut Vec::new(), &mut &response[..], "other", &meta, &pixels).is_err());
    Ok(())
}
