//! Read the local development cohort and report anonymous, time-weighted
//! diagnostics. Source tracks use Y-up centimetres. No source paths, absolute
//! timestamps or individual measurements are placed in the public summary.
use super::{scenes, V};
use dimple_ios_tools::Result;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};
pub type Row = BTreeMap<String, String>;
pub type Position = [V; 21];
pub(crate) const STREAM: &str = "pns-joint-root-relative-position/cm-values";
pub(crate) const QUATS: &str = "pns-joint-quaternion/angle-values";
pub(crate) fn manifest(path: &Path) -> Result<(PathBuf, Vec<Row>)> {
    let p = path.canonicalize()?;
    let mut reader = csv::Reader::from_path(&p)?;
    let rows = reader
        .deserialize()
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok((
        p.parent().ok_or("missing manifest parent")?.to_owned(),
        rows,
    ))
}
pub(crate) fn field<'a>(r: &'a Row, key: &str) -> Result<&'a str> {
    r.get(key)
        .filter(|v| !v.is_empty())
        .map(String::as_str)
        .ok_or_else(|| format!("missing {key}").into())
}
pub(crate) fn local(root: &Path, r: &Row, key: &str) -> Result<PathBuf> {
    let p = root.join(field(r, key)?).canonicalize()?;
    if !p.starts_with(root) {
        return Err("outside_dataset".into());
    }
    Ok(p)
}
pub(crate) struct Capture(hdf5_reader::Hdf5File);
impl Capture {
    pub(crate) fn open(path: &Path) -> Result<Self> {
        Ok(Self(hdf5_reader::Hdf5File::open(path)?))
    }
    pub(crate) fn group_exists(&self, key: &str) -> bool {
        self.0.group(&format!("/{key}")).is_ok()
    }
    pub(crate) fn is_float32(&self, key: &str, column: &str) -> Result<bool> {
        let ds = self.0.dataset(&format!("/{key}/{column}"))?;
        Ok(matches!(
            ds.dtype(),
            hdf5_reader::Datatype::FloatingPoint { size: 4, .. }
        ))
    }
    pub(crate) fn values(&self, key: &str, column: &str) -> Result<(Vec<usize>, Vec<f64>)> {
        let ds = self.0.dataset(&format!("/{key}/{column}"))?;
        if let Ok(data) = ds.read_array::<f64>() {
            return Ok((data.shape().to_vec(), data.iter().copied().collect()));
        }
        if key.starts_with("wireless-insole-") && column == "data" {
            if let Ok(data) = ds.read_array::<u16>() {
                return Ok((
                    data.shape().to_vec(),
                    data.iter().map(|&x| f64::from(x)).collect(),
                ));
            }
            if let Ok(data) = ds.read_array::<i16>() {
                return Ok((
                    data.shape().to_vec(),
                    data.iter().map(|&x| f64::from(x)).collect(),
                ));
            }
        }
        let data = ds.read_array::<f32>()?;
        Ok((
            data.shape().to_vec(),
            data.iter().map(|&v| f64::from(v)).collect(),
        ))
    }
    pub(crate) fn positions(&self, impact: f64) -> Result<(Vec<f64>, Vec<Position>)> {
        let (_, mut t) = self.values(STREAM, "time_s")?;
        for x in &mut t {
            *x -= impact
        }
        let (size, p) = self.values(STREAM, "data")?;
        if size != [t.len(), 63] {
            return Err("bad_shape".into());
        }
        let rows = p
            .as_chunks::<63>()
            .0
            .iter()
            .map(|s| std::array::from_fn(|i| V::from_slice(&s[i * 3..])))
            .collect();
        Ok((t, rows))
    }
}
pub(crate) fn percentile(x: &[f64], fraction: f64) -> f64 {
    let pos = (x.len() - 1) as f64 * fraction;
    let (i, j) = (pos.floor() as usize, pos.ceil() as usize);
    x[i] + (x[j] - x[i]) * pos.fract()
}
pub(crate) fn median(values: impl Iterator<Item = f64>) -> f64 {
    let mut v = values.collect::<Vec<_>>();
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(f64::total_cmp);
    percentile(&v, 0.5)
}
pub(crate) fn linear(t: &[f64], y: &[f64], x: f64) -> f64 {
    let i = t.partition_point(|&v| v < x);
    if i == 0 {
        return y[0];
    }
    if i == t.len() {
        return y[i - 1];
    }
    y[i - 1] + (x - t[i - 1]) * (y[i] - y[i - 1]) / (t[i] - t[i - 1])
}
pub(crate) fn smooth<const N: usize>(data: &[[f64; N]], sigma: f64) -> Vec<[f64; N]> {
    let radius = (sigma * 4. + 0.5) as isize;
    let mut weights = (-radius..=radius)
        .map(|i| (-0.5 * (i as f64 / sigma).powi(2)).exp())
        .collect::<Vec<_>>();
    let sum = weights.iter().sum::<f64>();
    for w in &mut weights {
        *w /= sum
    }
    (0..data.len())
        .map(|i| {
            let mut v = [0.; N];
            for (k, &w) in weights.iter().enumerate() {
                let idx = (i + k).saturating_sub(radius as usize).min(data.len() - 1);
                for (q, &u) in v.iter_mut().zip(&data[idx]) {
                    *q += u * w
                }
            }
            v
        })
        .collect()
}
pub(crate) fn unique_times(t: &[f64]) -> Vec<usize> {
    (0..t.len())
        .filter(|&i| (i == 0 || t[i] != t[i - 1]) && (i + 1 == t.len() || t[i] != t[i + 1]))
        .collect()
}
fn window(t: &[f64], indices: &[usize]) -> Option<std::ops::Range<usize>> {
    let a = indices.partition_point(|&i| t[i] <= -1.);
    let b = indices.partition_point(|&i| t[i] < 0.);
    (a > 0 && b < indices.len()).then(|| a - 1..b + 1)
}
fn rounded(v: f64, n: usize) -> f64 {
    format!("{v:.n$}").parse().unwrap()
}
fn reject(mut report: Value, reason: &str) -> Value {
    report["rejected"] = json!(reason);
    report
}
/// Relative seconds and raw Y-up centimetres.
pub fn measure(t: &[f64], p: &[Position]) -> Value {
    if t.len() != p.len() {
        return json!({"rejected":"bad_shape"});
    }
    if t.len() < 2 || !t.iter().all(|x| x.is_finite()) || t.windows(2).any(|w| w[1] < w[0]) {
        return json!({"rejected":"bad_clock"});
    }
    let unique = unique_times(t);
    let mut row = json!({"dropped_rows":t.len()-unique.len()});
    let Some(range) = window(t, &unique) else {
        return reject(row, "short_window");
    };
    let indices = &unique[range];
    let ts = indices.iter().map(|&i| t[i]).collect::<Vec<_>>();
    let gap = ts.windows(2).map(|w| w[1] - w[0]).fold(0., f64::max);
    row["max_gap_ms"] = json!(rounded(1000. * gap, 3));
    if gap > 0.050001 || !ts.iter().any(|x| x.abs() <= 0.025001) {
        return reject(row, "clock_gap");
    }
    let mut channels: [Vec<f64>; 4] = std::array::from_fn(|_| Vec::with_capacity(ts.len()));
    for &i in indices {
        let j = &p[i];
        let head = j[12] - j[0];
        let hands = ((j[16] - j[0]) + (j[20] - j[0])) / 2.;
        let spacing = j[16].distance(j[20]);
        if !j.iter().all(|v| v.is_finite())
            || !(15.0..=100.).contains(&head.y)
            || hands.length() > 150.
            || spacing > 40.
        {
            return reject(row, "implausible_pose");
        }
        for (v, x) in channels.iter_mut().zip([hands.y, head.x, head.z, spacing]) {
            v.push(x)
        }
    }
    let grid = (0..101)
        .map(|i| {
            channels
                .each_ref()
                .map(|v| linear(&ts, v, i as f64 / 100. - 1.))
        })
        .collect::<Vec<_>>();
    let mut sway = 0.0_f64;
    for (i, a) in grid.iter().enumerate() {
        for b in &grid[..i] {
            sway = sway.max((a[1] - b[1]).hypot(a[2] - b[2]))
        }
    }
    let spacing = median(grid.iter().map(|q| q[3]));
    let span = grid.iter().map(|q| q[0]).fold(f64::NEG_INFINITY, f64::max)
        - grid.iter().map(|q| q[0]).fold(f64::INFINITY, f64::min);
    if !(2.0..=30.).contains(&spacing) || span < 10. {
        return reject(row, "implausible_motion");
    }
    let lo = ts.partition_point(|&x| x < -1.);
    let hi = ts.partition_point(|&x| x <= 0.);
    let peak = (lo..hi)
        .min_by(|&a, &b| channels[0][b].total_cmp(&channels[0][a]))
        .unwrap();
    if peak == lo || peak + 1 == hi {
        return reject(row, "boundary_peak");
    }
    row["metrics"] = json!({"hand_peak_before_ms":rounded(-1000.*ts[peak],1),
        "hand_peak_above_hip_cm":rounded(channels[0][peak],2),"hand_vertical_range_cm":rounded(span,2),
        "head_horizontal_span_cm":rounded(sway,2),"median_hand_separation_cm":rounded(spacing,2)});
    row
}
fn distribution<'a>(rows: impl Iterator<Item = &'a Value>) -> Value {
    let mut values = BTreeMap::<&str, Vec<f64>>::new();
    let mut declined = BTreeMap::<&str, usize>::new();
    let (mut n, mut accepted) = (0, 0);
    for r in rows {
        n += 1;
        if let Some(rejection) = r["rejected"].as_str() {
            *declined.entry(rejection).or_default() += 1;
            continue;
        }
        accepted += 1;
        for (key, val) in r["metrics"].as_object().unwrap() {
            values.entry(key).or_default().push(val.as_f64().unwrap())
        }
    }
    let mut summary =
        json!({"attempts":n,"accepted":accepted,"declined":declined,"p10_p50_p90":{}});
    for (key, mut v) in values {
        v.sort_by(f64::total_cmp);
        summary["p10_p50_p90"][key] =
            json!([0.1, 0.5, 0.9].map(|f| (percentile(&v, f) * 100.).round_ties_even() / 100.));
    }
    summary
}
fn read(root: &Path, r: &Row) -> Result<(Vec<f64>, Vec<Position>)> {
    let p = local(root, r, "imc_file")?;
    Capture::open(&p)?.positions(field(r, "front_impact_unix_s")?.parse()?)
}
pub fn audit(path: &Path) -> Result<(Value, BTreeMap<String, Value>)> {
    let (root, rows) = manifest(path)?;
    let mut records = BTreeMap::new();
    let mut groups = BTreeSet::new();
    let (mut ties, mut dropped) = (0, 0);
    for r in &rows {
        let shot = field(r, "shot")?;
        let group = field(r, "golfer")?;
        if records.contains_key(shot) {
            return Err("expected unique shot IDs".into());
        }
        let record = if field(r, "imc_file").is_err() || field(r, "front_impact_unix_s").is_err() {
            json!({"rejected":"missing_source"})
        } else {
            match read(&root, r) {
                Ok((t, p)) => measure(&t, &p),
                Err(e) if e.to_string() == "outside_dataset" => {
                    json!({"rejected":"outside_dataset"})
                }
                Err(_) => json!({"rejected":"unreadable_source"}),
            }
        };
        if record.get("metrics").is_some() {
            groups.insert(group);
        }
        let count = record["dropped_rows"].as_u64().unwrap_or_default();
        if count > 0 {
            ties += 1;
            dropped += count
        }
        records.insert(shot.to_owned(), record);
    }
    let mut report = distribution(records.values());
    report["accepted_groups"] = json!(groups.len());
    report["records_with_ties"] = json!(ties);
    report["samples_dropped_for_ties"] = json!(dropped);
    Ok((report, records))
}
pub fn training_iron(events: &[Value], arc: &Path, original: bool) -> Result<Value> {
    let mut records = Vec::new();
    for row in scenes::assignments(events)? {
        if row["split"] != "train" || row["club"] != "7i" || row["control"] != false {
            continue;
        }
        let event = events
            .iter()
            .find(|e| e["id"] == row["event"])
            .ok_or("missing event")?;
        let (mut swing, _) = scenes::setup(event, &row, arc)?;
        if original {
            swing.delay = 0.;
            swing.drop = 0.
        }
        let grid = (0..=240).map(|i| i as f64 / 240. - 1.).collect::<Vec<_>>();
        let mut p = Vec::new();
        for &t in &grid {
            let b = swing.body(t)?;
            let mut row = [V::ZERO; 21];
            for (index, key) in [
                (0, "pelvis"),
                (12, "head"),
                (16, "leftWrist"),
                (20, "rightWrist"),
            ] {
                let v = b.joints[key];
                row[index] = 100. * V::new(v.x, v.z, v.y)
            }
            p.push(row)
        }
        records.push(measure(&grid, &p))
    }
    let mut report = distribution(records.iter());
    report["scope"]=json!("Unpaired synthetic 7-iron training strikes, sampled at 240 Hz. Model wrist and head locations approximate the reference landmarks. Simulated contact and annotated impact have different timing uncertainty. Descriptive only.");
    Ok(report)
}

fn controls(t: &[f64], positions: &[Position]) -> std::result::Result<[f64; 69], String> {
    let report = measure(t, positions);
    if let Some(reason) = report["rejected"].as_str() {
        return Err(reason.to_string());
    }
    let peak = report["metrics"]["hand_peak_before_ms"].as_f64().unwrap() / 1000.;
    if !(0.20..=0.65).contains(&peak) {
        return Err("peak_window".into());
    }
    let unique = unique_times(t);
    let times = &unique[window(t, &unique).unwrap()];
    let feet = times
        .iter()
        .map(|&i| (positions[i][6] - positions[i][3]).with_y(0.))
        .collect::<Vec<_>>();
    let axis = V::new(
        median(feet.iter().map(|p| p.x)),
        0.,
        median(feet.iter().map(|p| p.z)),
    );
    if !(15.0..=70.).contains(&axis.length()) || feet.iter().any(|p| p.distance(axis) > 20.) {
        return Err("stance".into());
    }
    let dir = axis.normalize();
    let mut channels: [Vec<f64>; 4] = std::array::from_fn(|_| Vec::new());
    let mut seconds = Vec::new();
    for &i in times {
        let j = &positions[i];
        let hip = j[0] - (j[3] + j[6]) * 0.5;
        let hands = (j[16] + j[20]) * 0.5 - j[0];
        let head = j[12] - j[0];
        seconds.push(t[i]);
        for (dst, v) in channels
            .iter_mut()
            .zip([hands.y, hip.dot(dir), hip.y, head.dot(dir)])
        {
            dst.push(v)
        }
    }
    let mut result = [0.; 69];
    result[0] = peak;
    let grid = super::motion::knots(peak);
    for (j, values) in channels.iter().enumerate() {
        let base = if j == 0 {
            0.
        } else {
            linear(&seconds, values, 0.)
        };
        for (k, &at) in grid.iter().enumerate() {
            result[j * 17 + k + 1] = linear(&seconds, values, at) - base
        }
    }
    Ok(result)
}
pub fn derive_profiles(path: &Path) -> Result<(BTreeMap<String, super::motion::Profile>, Value)> {
    use super::motion::Profile;
    let (root, rows) = manifest(path)?;
    let mut seen = BTreeSet::new();
    let mut groups = BTreeMap::<&str, BTreeMap<&str, Vec<[f64; 69]>>>::new();
    let mut declined = BTreeMap::<String, usize>::new();
    for r in &rows {
        let golfer = field(r, "golfer")?;
        if !seen.insert(field(r, "shot")?) || field(r, "club")? != "7-iron" {
            return Err("expected distinct 7-iron attempts with groups".into());
        }
        let record = match read(&root, r) {
            Ok((t, p)) => controls(&t, &p),
            Err(e) if e.to_string() == "outside_dataset" => return Err(e),
            Err(_) => Err("unreadable".into()),
        };
        match record {
            Ok(v) => {
                let name = if v[0] < 0.30 {
                    "quick"
                } else if v[0] < 0.40 {
                    "measured"
                } else {
                    "extended"
                };
                groups
                    .entry(name)
                    .or_default()
                    .entry(golfer)
                    .or_default()
                    .push(v)
            }
            Err(reason) => *declined.entry(reason).or_default() += 1,
        }
    }
    let mut report = json!({"attempts":rows.len(),"accepted":{},"groups":{},"rejected":declined});
    let mut profiles = BTreeMap::new();
    for name in super::motion::NAMES {
        let players = groups
            .get(name)
            .filter(|x| x.len() >= 5)
            .ok_or("at least five golfers per timing band required")?;
        report["groups"][name] = json!(players.len());
        report["accepted"][name] = json!(players.values().map(Vec::len).sum::<usize>());
        let center: [f64; 69] = std::array::from_fn(|i| {
            median(players.values().map(|v| median(v.iter().map(|x| x[i]))))
        });
        let channel = |j: usize| {
            std::array::from_fn(|k| (center[1 + j * 17 + k] * 10.).round_ties_even() as i32)
        };
        profiles.insert(
            name.to_string(),
            Profile {
                lead_ms: (center[0] * 1000.).round_ties_even() as i32,
                hands: channel(0),
                shift: channel(1),
                rise: channel(2),
                sway: channel(3),
            },
        );
    }
    Ok((profiles, report))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (Vec<f64>, Vec<Position>) {
        let t = (-55..6).map(|i| i as f64 / 50.).collect::<Vec<_>>();
        let p = t
            .iter()
            .map(|&s| {
                let mut j = [V::splat(20. * s); 21];
                j[12] += V::new(3. * s, 60., 4. * s);
                j[3].x -= 18.;
                j[6].x += 18.;
                for (k, x) in [(16, -6.), (20, 6.)] {
                    j[k] += V::new(x, 65. - 100. * (s + 0.4).powi(2), 0.)
                }
                j
            })
            .collect();
        (t, p)
    }
    #[test]
    fn hip_relative_timing_and_duplicate_rows() {
        let (mut t, mut p) = fixture();
        let metrics = json!({"hand_peak_before_ms":400.,"hand_peak_above_hip_cm":65.,"hand_vertical_range_cm":36.,"head_horizontal_span_cm":5.,"median_hand_separation_cm":12.});
        assert_eq!(measure(&t, &p)["metrics"], metrics);
        let curve = controls(&t, &p).unwrap();
        assert_eq!(curve[0], 0.4);
        assert_eq!(curve[9], 65.);
        p[0][6].x = 1e6;
        t.insert(17, t[17]);
        p.insert(17, [V::splat(1000.); 21]);
        let row = measure(&t, &p);
        assert_eq!(row["dropped_rows"], 2);
        assert_eq!(row["max_gap_ms"], 40.);
        assert_eq!(row["metrics"], metrics);
        assert_eq!(controls(&t, &p).unwrap()[0], curve[0]);
    }
    #[test]
    fn quality_failures_and_summary_omit_private_fields() -> Result<()> {
        let (mut t, mut p) = fixture();
        assert_eq!(measure(&t, &p[..2])["rejected"], "bad_shape");
        assert_eq!(measure(&t[..42], &p[..42])["rejected"], "short_window");
        p[23][12].z = f64::NAN;
        assert_eq!(measure(&t, &p)["rejected"], "implausible_pose");
        p[23][12].z = 0.;
        t.drain(53..58);
        p.drain(53..58);
        assert_eq!(measure(&t, &p)["rejected"], "clock_gap");
        t.swap(0, 1);
        assert_eq!(measure(&t, &p)["rejected"], "bad_clock");
        let d = tempfile::tempdir()?;
        let f = d.path().join("manifest.csv");
        std::fs::write(
            &f,
            "shot,golfer,front_impact_unix_s\nshotA,golferX,987654321\nshotB,golferY,123456789\n",
        )?;
        let (summary, details) = audit(&f)?;
        assert_eq!(details.len(), 2);
        assert_eq!(summary["declined"]["missing_source"], 2);
        for key in [
            "shotA",
            "shotB",
            "golferX",
            "golferY",
            "987654321",
            "123456789",
        ] {
            assert!(!summary.to_string().contains(key))
        }
        Ok(())
    }
    #[test]
    fn archived_groups_reproduce_profiles() -> Result<()> {
        let Some(p) = std::env::var_os("IMC_MANIFEST") else {
            return Ok(());
        };
        let (report, _) = audit(Path::new(&p))?;
        eprintln!("cohort {report}");
        assert_eq!(report["attempts"], 200);
        assert_eq!(report["accepted"], 189);
        let (profiles, counts) = derive_profiles(Path::new(&p))?;
        eprintln!("timing {counts}");
        for (name, profile) in super::super::motion::NAMES
            .into_iter()
            .zip(super::super::motion::PROFILES)
        {
            assert_eq!(profiles[name], profile)
        }
        Ok(())
    }
}
