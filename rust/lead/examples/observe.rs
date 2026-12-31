//! Regenerate the automatic visual tracks with the pinned weights and record
//! optional optical refinements. Abort on even one baseline mismatch.
use lead::{field, fusion::Input, streak, tracker::Tracker};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, io::Write, path::Path};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn read(path: &Path, hash: &str) -> Result<Value> {
    let bytes = fs::read(path)?;
    if format!("{:x}", Sha256::digest(&bytes)) != hash {
        return Err("wrong frozen input".into());
    }
    Ok(serde_json::from_slice(&bytes)?)
}
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [root, run, out] = args.as_slice() else {
        return Err("expected FIELD LEAD_FOUR NEW_OBSERVATIONS".into());
    };
    let run = Path::new(run);
    let model = read(
        &run.join("freeze/weights.json"),
        "3a123ada9bc4f99fb96663df5c5525a6e34ab129f6f4f47936ef0b2fe8c628f7",
    )?;
    let tracker: Tracker = serde_json::from_value(model["tracker"].clone())?;
    let base = read(
        &run.join("predictions.json"),
        "aefe6041940044efdd874561c6e1ec780c17183ea147f33f97aa41cc7847526f",
    )?;
    let mut shots = BTreeMap::new();
    for id in field::ids(root.as_ref())? {
        let w = field::load(root.as_ref(), &id)?
            .into_iter()
            .find(|w| w.mode == "auto")
            .ok_or("missing frozen trigger")?;
        let (ball, club) = tracker.predict(&w.frames, &w.times, w.address)?;
        let prior = &base["shots"][&id]["auto"];
        let exact = Input::new(&w.camera, w.address, &ball, &club);
        if json!(exact.geometry) != prior["solve"]
            || json!(ball) != prior["ball_track"]
            || json!(club) != prior["club_track"]
            || json!(w.trigger_s) != prior["trigger_s"]
        {
            return Err(format!("baseline mismatch on {id}").into());
        }
        let streak = streak::centers(&w.frames, &w.times, &ball, w.address);
        shots.insert(id,json!({"camera":w.camera,"address":w.address,"trigger_s":w.trigger_s,"ball":ball,"club":club,"streak":streak}));
        if shots.len() % 10 == 0 {
            println!("Verified {} / 80", shots.len());
        }
    }
    fs::File::create_new(out)?.write_all(&serde_json::to_vec(&shots)?)?;
    Ok(())
}
