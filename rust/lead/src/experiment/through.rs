//! Private 1× Lead replay. Keep the original detections separate from the
//! visible head estimates. The physical delivery and strike models are unchanged.
mod render;
mod track;
use super::{camera_main, field, fs, json, save, sha, Path, Result, Value};
use field::Window;

type Track = Vec<Option<[f64; 2]>>;

fn samples(rows: &Value, times: &[f64]) -> Result<Track> {
    let mut hits = vec![None; times.len()];
    let mut previous = None;
    for row in rows.as_array().ok_or("missing track")? {
        let [t, x, y, _, _]: [f64; 5] = serde_json::from_value(row.clone())?;
        let i = times
            .iter()
            .position(|s| *s == t)
            .ok_or("unmatched sample time")?;
        if previous.is_some_and(|j| j >= i)
            || !(0.0..camera_main::WIDTH as f64).contains(&x)
            || !(0.0..camera_main::HEIGHT as f64).contains(&y)
        {
            return Err("non-monotone track or point outside the sensor".into());
        }
        hits[i] = Some([x, y]);
        previous = Some(i);
    }
    Ok(hits)
}

fn inputs(w: &Window, original: &Value) -> Result<(Track, Track)> {
    let setup = &original["observations"]["setup"];
    if w.times.len() != 37
        || w.times[12] != 0.
        || w.frames.len() != w.times.len() * super::AREA
        || original["trigger_s"] != w.trigger_s
        || original["address"] != json!(w.address)
        || setup["camera"] != w.camera
        || setup["frame_times_s"] != json!(w.times)
    {
        return Err("mismatched Main recording or departure window".into());
    }
    Ok((
        samples(&original["club_track"], &w.times)?,
        samples(&original["ball_track"], &w.times)?,
    ))
}

fn coverage(points: &[Option<[f64; 2]>]) -> [bool; 3] {
    std::array::from_fn(|i| points[11 + i].is_some())
}

pub fn run(root: &Path, input: &Path, font: &Path, out: &Path) -> Result<()> {
    let bytes = fs::read(input)?;
    let data: Value = serde_json::from_slice(&bytes)?;
    let ids = field::main_ids(root)?;
    if data["camera_profile"] != camera_main::PROFILE
        || data["shots"].as_object().map(|s| s.len()) != Some(ids.len())
    {
        return Err("expected a complete Main replay".into());
    }
    let face = fs::read(font)?;
    let mut shots = json!({});
    let mut total = [[0usize; 4]; 2];
    fs::create_dir(out)?;
    for id in &ids {
        let w = field::main_load(root, id)?
            .pop()
            .ok_or("missing Main window")?;
        let (prior, ball) = inputs(&w, &data["shots"][id]["marked"])?;
        let head = track::follow(&w, &prior, &ball);
        let file = format!("shot-{id}.mp4");
        render::video(&out.join(&file), &face, id, &w, &head, &ball)?;
        let windows = [coverage(&prior), coverage(&head)];
        for (counts, values) in total.iter_mut().zip(windows) {
            for (count, present) in counts.iter_mut().zip(values) {
                *count += usize::from(present);
            }
            counts[3] += usize::from(values.iter().all(|v| *v));
        }
        shots[id] = json!({"file":file,"address_px":w.address,"frame_times_s":w.times,"previous_px":prior,
            "club_px":head,"ball_px":ball,"previous_window":windows[0],"club_window":windows[1]});
        println!("shot {id}  {:?} -> {:?}", windows[0], windows[1]);
    }
    let stats = json!({"swings":ids.len(),"columns":["before","departure","after","all_three"],
        "previous":total[0],"club":total[1]});
    save(
        &out.join("tracks.json"),
        &json!({"schema":"lead-impact-replay-v1",
        "input_sha256":sha(&bytes),"marked_departure":true,"camera_profile":camera_main::PROFILE,
        "coverage":stats,"shots":shots}),
    )?;
    println!("{stats}");
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_misaligned_tracks_and_keeps_holes() {
        let times = [0., 1., 2.];
        let hit = json!([1., 100., 200., 0., 1.]);
        assert_eq!(
            samples(&json!([hit]), &times).unwrap(),
            vec![None, Some([100., 200.]), None]
        );
        assert!(samples(&json!([hit, hit]), &times).is_err());
        assert!(samples(&json!([[1.1, 10., 20., 0., 1.]]), &times).is_err());
        assert!(samples(&json!([[1., 1920., 20., 0., 1.]]), &times).is_err());
    }
    #[test]
    fn gap_at_departure_does_not_count_as_coverage() {
        let mut slots = vec![Some([7., 8.]); 37];
        slots[12] = None;
        assert_eq!(coverage(&slots), [true, false, true]);
    }
}
