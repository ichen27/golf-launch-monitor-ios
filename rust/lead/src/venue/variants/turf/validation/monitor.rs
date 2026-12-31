use super::*;
use std::{io::Write, sync::mpsc, thread, time::Duration};

const MONITOR: &str = r#"
import {pathToFileURL} from 'node:url'
import { readFileSync } from 'node:fs'
const { simulate, initial, mph, yard, rad } = await import(pathToFileURL(process.argv[1]))
const { groundShot } = await import(pathToFileURL(process.argv[2]))
const rows = JSON.parse(readFileSync(0,'utf8'))
const projected = rows.map(([speed,loft,back,side]) => {
    const input={...initial,engine:'Dimple',speed:speed/mph,loft,direction:0,
        spin:Math.hypot(back,side),axis:Math.atan2(side,back)/rad,wind:0,surface:'Fairway'}
    const base=simulate(input,{density:1.184,windFactor:()=>1})
    const next=groundShot(input,base)
    return [base.carry*yard,base.total*yard,next.total*yard]
})
console.log(JSON.stringify(projected))
"#;

fn simulate(checkout: &Path, requests: &[[f64; 4]]) -> Result<Vec<[f64; 3]>> {
    let mut job = Command::new("node")
        .args(["--input-type=module", "-e", MONITOR])
        .arg(checkout.join("src/physics.js").canonicalize()?)
        .arg(checkout.join("packages/physics/ground.js").canonicalize()?)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut input = job.stdin.take().ok_or("missing Arc input")?;
    let output = job.stdout.take().ok_or("missing Arc output")?;
    let bytes = serde_json::to_vec(requests)?;
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let request = input.write_all(&bytes);
        drop(input);
        let result = request.and_then(|_| {
            serde_json::from_reader::<_, Vec<[f64; 3]>>(output).map_err(std::io::Error::other)
        });
        let _ = tx.send(result);
    });
    let result = rx.recv_timeout(Duration::from_secs(90));
    if !matches!(result, Ok(Ok(_))) {
        let _ = job.kill();
    }
    let status = job.wait()?;
    let values = result??;
    if !status.success() {
        return Err("monitor projection failed".into());
    }
    Ok(values)
}
pub fn monitor(arc: &Path, manifest: &Path) -> Result<Value> {
    score_monitor(manifest, |requests| simulate(arc, requests))
}
pub(super) fn score_monitor(
    manifest: &Path,
    project: impl FnOnce(&[[f64; 4]]) -> Result<Vec<[f64; 3]>>,
) -> Result<Value> {
    let mut reader = csv::Reader::from_path(manifest)?;
    let columns = reader.headers()?.clone();
    let mut ids = vec![];
    for key in [
        "shot",
        "golfer",
        "club",
        "ball_mps",
        "launch_deg",
        "backspin_rpm",
        "sidespin_rpm",
        "carry_m",
        "total_m",
    ] {
        ids.push(
            columns
                .iter()
                .position(|k| k == key)
                .ok_or("Incomplete monitor CSV")?,
        );
    }
    let mut shots = BTreeSet::new();
    let mut golfers = BTreeSet::new();
    let mut values = vec![];
    let mut observed = vec![];
    for record in reader.records() {
        let record = record?;
        let shot = record[ids[0]].trim();
        let golfer = record[ids[1]].trim();
        if shot.is_empty() || golfer.is_empty() || !shots.insert(shot.to_string()) {
            return Err("Need unique nonempty monitor attempt IDs and golfer IDs".into());
        }
        if &record[ids[2]] != "7-iron" {
            return Err("Expected a 7-iron monitor selection".into());
        }
        if ids[3..].iter().any(|&i| record[i].trim().is_empty()) {
            continue;
        }
        let mut row = [0.; 6];
        for (x, &k) in row.iter_mut().zip(&ids[3..]) {
            *x = record[k].trim().parse::<f64>()?;
        }
        if row.iter().any(|x| !x.is_finite()) {
            return Err("Expected complete finite monitor rows".into());
        }
        golfers.insert(golfer.to_owned());
        values.push([row[0], row[1], row[2], row[3]]);
        observed.push([row[4], row[5]]);
    }
    if values.is_empty() {
        return Err("Expected complete finite monitor rows".into());
    }
    let predicted = project(&values)?;
    if predicted.len() != values.len() || predicted.iter().flatten().any(|x| !x.is_finite()) {
        return Err("Invalid flight return".into());
    }
    let deltas = |j: usize, offset: bool| {
        errors(predicted.iter().zip(&observed).map(|(p, a)| {
            let dy = p[j] - a[usize::from(j != 0)];
            if offset {
                (dy - p[0] + a[0]) / YARD
            } else {
                dy / YARD
            }
        }))
    };
    let mut report = json!({"attempts":shots.len(),"scored":values.len(),"golfers":golfers.len(),"carry_yd":deltas(0,false)?,"source":"Indoor monitor estimates with supplied launch and spin. No observed outdoor landings."});
    for (name, k) in [("standard", 1), ("rebound", 2)] {
        report[name] = json!({"total_yd":deltas(k,false)?,"runout_yd":deltas(k,true)?});
    }
    Ok(report)
}
