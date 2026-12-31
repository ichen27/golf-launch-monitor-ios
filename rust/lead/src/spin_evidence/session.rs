//! Join replay, pose and primary measurement rows on one local evaluation day.
use super::{Inputs, Pair, Path, Result, Value};
use crate::npz::{Reader, Writer};
use jiff::{civil::Date, tz::TimeZone, Timestamp};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
};

#[derive(Default)]
pub struct Session {
    pub day: String,
    pub attempts: usize,
    pub id: Vec<i64>,
    pub phone: Vec<Inputs>,
    pub reference: Vec<Inputs>,
    pub truth: Vec<Pair>,
    pub landing: Vec<Pair>,
    pub replay: Vec<Pair>,
    pub motion: Vec<[f64; 3]>,
}

fn valid_matrix<const N: usize>(data: &[[f64; N]], n: usize, name: &str) -> Result<()> {
    if data.len() != n || data.iter().flatten().any(|x| x.is_infinite()) {
        return Err(format!("invalid session {name}"));
    }
    Ok(())
}

impl Session {
    pub fn load(path: &Path) -> Result<Self> {
        let mut r = Reader::open(path)?;
        let s = Self {
            day: r.string("day")?,
            attempts: usize::try_from(r.integer("attempts")?)
                .map_err(|_| "invalid opportunity count")?,
            id: r.integers("id")?,
            phone: r.rows("phone")?,
            reference: r.rows("reference")?,
            truth: r.rows("truth")?,
            landing: r.rows("landing")?,
            replay: r.rows("replay")?,
            motion: r.rows("motion")?,
        };
        s.validate()?;
        Ok(s)
    }

    pub fn validate(&self) -> Result<()> {
        self.day.parse::<Date>().map_err(|_| "invalid local date")?;
        let n = self.id.len();
        if n == 0 || self.id.iter().collect::<BTreeSet<_>>().len() != n || self.attempts < n {
            return Err("need unique shot IDs and complete opportunity count".into());
        }
        valid_matrix(&self.phone, n, "phone")?;
        valid_matrix(&self.reference, n, "reference")?;
        valid_matrix(&self.truth, n, "truth")?;
        valid_matrix(&self.landing, n, "landing")?;
        valid_matrix(&self.replay, n, "replay")?;
        valid_matrix(&self.motion, n, "motion")?;
        if self
            .truth
            .iter()
            .any(|&[rpm, axis]| !rpm.is_finite() || rpm < 0. || !axis.is_finite())
        {
            return Err("need a spin reference for each paired row".into());
        }
        Ok(())
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        self.validate()?;
        let attempts = i64::try_from(self.attempts).map_err(|_| "invalid opportunity count")?;
        let mut w = Writer::create(path)?;
        w.string("day", &self.day)?;
        w.integer("attempts", attempts)?;
        w.integers("id", &self.id)?;
        w.rows("phone", &self.phone)?;
        w.rows("reference", &self.reference)?;
        w.rows("truth", &self.truth)?;
        w.rows("landing", &self.landing)?;
        w.rows("replay", &self.replay)?;
        w.rows("motion", &self.motion)?;
        w.finish()
    }
}

type Record = BTreeMap<String, String>;

fn records(path: &Path) -> Result<Vec<Record>> {
    let mut csv = csv::Reader::from_path(path).map_err(|e| e.to_string())?;
    let h = csv.headers().map_err(|e| e.to_string())?;
    if h.iter().collect::<BTreeSet<_>>().len() != h.len() {
        return Err("duplicate CSV header".into());
    }
    csv.deserialize()
        .collect::<std::result::Result<_, _>>()
        .map_err(|e| e.to_string())
}

fn text<'a>(r: &'a Record, key: &str) -> Result<&'a str> {
    r.get(key)
        .map(String::as_str)
        .ok_or_else(|| format!("missing column {key}"))
}

fn id(r: &Record, key: &str) -> Result<i64> {
    text(r, key)?
        .trim()
        .parse()
        .map_err(|_| format!("invalid {key}"))
}

fn table<const N: usize>(r: &Record, prefix: &str, fields: [&str; N]) -> Result<[f64; N]> {
    let mut out = [f64::NAN; N];
    for (x, field) in out.iter_mut().zip(fields) {
        let key = format!("{prefix}_{field}");
        let s = text(r, &key)?.trim();
        if !s.is_empty() {
            *x = s.parse().map_err(|_| format!("invalid number in {key}"))?;
        }
    }
    Ok(out)
}

fn reference(measurement: &Value, row: &Record) -> Result<(Inputs, Pair, Pair)> {
    let mut values = [f64::NAN; 14];
    let fields = [
        "ballSpeed",
        "launchAngle",
        "launchDirection",
        "clubSpeed",
        "attackAngle",
        "clubPath",
        "dynamicLoft",
        "faceAngle",
        "impactOffset",
        "impactHeight",
        "spinRate",
        "spinAxis",
        "carry",
        "carrySide",
    ];
    for (x, key) in values.iter_mut().zip(fields) {
        let v = measurement
            .get(key)
            .ok_or_else(|| format!("missing measurement {key}"))?;
        if !v.is_null() {
            *x = v
                .as_f64()
                .or_else(|| v.as_str()?.parse().ok())
                .ok_or_else(|| format!("invalid measurement {key}"))?;
        }
    }
    for j in [0, 3] {
        values[j] /= 0.44704;
    }
    for j in [8, 9] {
        values[j] *= 1000.;
    }
    for j in [12, 13] {
        values[j] /= 0.9144;
    }
    let logged = table(
        row,
        "trackman",
        [
            "ball_mph",
            "elevation_deg",
            "direction_deg",
            "spin_rpm",
            "axis_deg",
            "carry_yd",
            "carry_side_yd",
        ],
    )?;
    for (j, expected) in [0, 1, 2, 10, 11, 12, 13].into_iter().zip(logged) {
        let actual = values[j];
        if !((actual - expected).abs() <= 1e-4 || (actual.is_nan() && expected.is_nan())) {
            return Err("reference order or units changed".into());
        }
    }
    Ok((
        std::array::from_fn(|i| values[i]),
        [values[10], values[11]],
        [values[12], values[13]],
    ))
}

struct Poses {
    launch: Vec<[f64; 3]>,
    bright: Vec<[f64; 18]>,
    difference: Vec<[f64; 18]>,
}

fn assemble(
    camera: &[Record],
    crosswalk: &[Record],
    strokes: &[Value],
    pose: &Poses,
) -> Result<Session> {
    let mut ordered = Vec::with_capacity(strokes.len());
    for shot in strokes {
        let time = shot["time"]
            .as_str()
            .ok_or("missing stroke time")?
            .parse::<Timestamp>()
            .map_err(|_| "invalid stroke timestamp or missing time zone")?;
        ordered.push((time, &shot["measurement"]));
    }
    ordered.sort_by_key(|v| v.0);
    let eastern = TimeZone::get("America/New_York").map_err(|_| "missing Eastern time zone")?;
    let (mut dates, mut shots, mut measured, mut recordings) = (
        BTreeSet::new(),
        BTreeSet::new(),
        BTreeSet::new(),
        BTreeSet::new(),
    );
    let mut matched = BTreeMap::new();
    for row in crosswalk {
        let status = text(row, "match_status")?;
        if !matches!(status, "Matched" | "Unmatched") {
            continue;
        }
        let number = id(row, "trackman_no")?;
        if number < 1 || number as usize > ordered.len() || !shots.insert(number) {
            return Err("invalid shot numbers".into());
        }
        let (time, measurement) = ordered[number as usize - 1];
        let key = text(row, "tm_measurement_id")?;
        if key.is_empty() || !measured.insert(key) || measurement["id"].as_str() != Some(key) {
            return Err("crosswalk measurement IDs do not match the session".into());
        }
        dates.insert(time.to_zoned(eastern.clone()).date());
        if status == "Matched" {
            let recording = id(row, "dimple_no")?;
            if !recordings.insert(recording) {
                return Err("duplicate recording ID".into());
            }
            matched.insert(number, (recording, measurement));
        }
    }
    if dates.len() != 1 {
        return Err("expected exactly one local evaluation day".into());
    }
    let n = camera.len();
    if n == 0 || n != matched.len() {
        return Err("expected all and only matched impacts".into());
    }
    if pose.launch.len() != n || pose.bright.len() != n || pose.difference.len() != n {
        return Err("pose and replay lengths differ".into());
    }
    let mut result = Session {
        day: dates.first().unwrap().to_string(),
        attempts: shots.len(),
        ..Default::default()
    };
    let mut launches = BTreeSet::new();
    for (index, row) in camera.iter().enumerate() {
        let number = id(row, "trackman_no")?;
        let (recording, measurement) =
            matched.remove(&number).ok_or("missing or repeated match")?;
        if id(row, "dimple_no")? != recording {
            return Err("wrong recording ID".into());
        }
        let launch = table(
            row,
            "replay",
            ["ball_mph", "elevation_deg", "direction_deg"],
        )?;
        let unique = launch.map(|v| if v == 0. { 0 } else { v.to_bits() });
        if !launch
            .iter()
            .zip(pose.launch[index])
            .all(|(a, b)| (a - b).abs() <= 1e-5)
            || !launches.insert(unique)
        {
            return Err("pose and replay launch mismatch or ambiguous order".into());
        }
        // The archived bright fit supplies toe offset. All other delivery
        // estimates come from the frame difference fit, independent of labels.
        let q = pose.difference[index];
        result.id.push(number);
        result.phone.push([
            launch[0],
            launch[1],
            launch[2],
            q[5],
            q[6],
            q[7],
            q[3],
            q[2],
            pose.bright[index][0] * 1000.,
            q[1] * 1000.,
        ]);
        result
            .replay
            .push(table(row, "replay", ["spin_rpm", "axis_deg"])?);
        result.motion.push(table(
            row,
            "replay",
            ["club_mph", "attack_deg", "path_deg"],
        )?);
        let (inputs, spin, landing) = reference(measurement, row)?;
        result.reference.push(inputs);
        result.truth.push(spin);
        result.landing.push(landing);
    }
    result.validate()?;
    Ok(result)
}

pub fn run_session(args: &[String]) -> Result<()> {
    let [camera, crosswalk, strokes, pose, output] = args else {
        return Err(
            "expected spin-session CAMERA_CSV CROSSWALK_CSV STROKES_JSON POSE_NPZ NEW_SESSION_NPZ"
                .into(),
        );
    };
    let data: Value = serde_json::from_reader(fs::File::open(strokes).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let mut reader = Reader::open(Path::new(pose))?;
    let poses = Poses {
        launch: reader.rows("launch")?,
        bright: reader.rows("pose")?,
        difference: reader.rows("difference")?,
    };
    assemble(
        &records(Path::new(camera))?,
        &records(Path::new(crosswalk))?,
        data["strokes"].as_array().ok_or("missing strokes")?,
        &poses,
    )?
    .save(Path::new(output))
}
