//! Read the original TrackMan observations in source order. Unknown quality
//! stays distinct from a reported absence of warnings. The normalized export
//! and alternate impact-location fields never fill gaps in these observations.
use super::MPH;
use jiff::{civil::Date, Timestamp};
use serde::{
    de::{self, MapAccess, SeqAccess, Visitor},
    Deserialize, Deserializer,
};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    fmt, fs,
    io::Write,
    path::{Path, PathBuf},
};

type Field = (&'static str, &'static str, &'static str, f64);
const DELIVERY: [Field; 7] = [
    ("club_mph", "club_speed_mph", "clubSpeed", 1. / MPH),
    ("attack_deg", "attack_angle_deg", "attackAngle", 1.),
    ("path_deg", "club_path_deg", "clubPath", 1.),
    ("face_deg", "face_angle_deg", "faceAngle", 1.),
    ("loft_deg", "dynamic_loft_deg", "dynamicLoft", 1.),
    ("toe_mm", "impact_offset_mm", "impactOffset", 1000.),
    ("high_mm", "impact_height_mm", "impactHeight", 1000.),
];
const LAUNCH: [Field; 5] = [
    ("speed_mph", "ball_speed_mph", "ballSpeed", 1. / MPH),
    ("elevation_deg", "launch_angle_deg", "launchAngle", 1.),
    (
        "direction_deg",
        "launch_direction_deg",
        "launchDirection",
        1.,
    ),
    ("spin_rpm", "spin_rate_rpm", "spinRate", 1.),
    ("axis_deg", "spin_axis_deg", "spinAxis", 1.),
];

fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

// serde_json::Value normally keeps only the last occurrence of a duplicate
// key. Check all objects, including nested measurement and survey records.
struct Unique(Value);
impl<'de> Deserialize<'de> for Unique {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Check;
        impl<'de> Visitor<'de> for Check {
            type Value = Unique;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("JSON without duplicate fields")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<Unique, A::Error> {
                let mut fields = Map::new();
                while let Some((key, Unique(v))) = a.next_entry::<String, Unique>()? {
                    if fields.insert(key, v).is_some() {
                        return Err(de::Error::custom("duplicate JSON field"));
                    }
                }
                Ok(Unique(Value::Object(fields)))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Unique, A::Error> {
                let mut rows = Vec::new();
                while let Some(Unique(v)) = a.next_element()? {
                    rows.push(v);
                }
                Ok(Unique(Value::Array(rows)))
            }
            fn visit_str<E>(self, s: &str) -> Result<Unique, E> {
                Ok(Unique(s.into()))
            }
            fn visit_unit<E>(self) -> Result<Unique, E> {
                Ok(Unique(Value::Null))
            }
            fn visit_bool<E>(self, v: bool) -> Result<Unique, E> {
                Ok(Unique(v.into()))
            }
            fn visit_i64<E>(self, v: i64) -> Result<Unique, E> {
                Ok(Unique(v.into()))
            }
            fn visit_u64<E>(self, v: u64) -> Result<Unique, E> {
                Ok(Unique(v.into()))
            }
            fn visit_f64<E>(self, v: f64) -> Result<Unique, E> {
                Ok(Unique(v.into()))
            }
        }
        d.deserialize_any(Check)
    }
}
pub(crate) fn parse(data: &[u8]) -> Result<Value, String> {
    let payload = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data);
    serde_json::from_slice::<Unique>(payload)
        .map(|x| x.0)
        .map_err(|e| e.to_string())
}

fn token(v: &Value) -> Result<Option<&str>, String> {
    match v {
        Value::Null => Ok(None),
        Value::String(s) if s.is_empty() => Ok(None),
        Value::String(s) if s.trim() == s => Ok(Some(s)),
        _ => Err("expected plain text token".into()),
    }
}
fn flags(raw: &Value, native: bool) -> Result<Value, String> {
    let Some(field) = raw.get(if native {
        "reducedAccuracy"
    } else {
        "reduced_accuracy"
    }) else {
        return Ok(Value::Null);
    };
    let list = match (native, field) {
        (true, Value::Null) => return Ok(json!([])),
        (false, Value::String(s)) if s.is_empty() => return Ok(json!([])),
        (false, Value::String(s)) => parse(s.as_bytes())?,
        _ => field.clone(),
    };
    let mut names = HashSet::new();
    for f in list.as_array().ok_or("invalid accuracy flags")? {
        if !names.insert(token(f)?.ok_or("empty accuracy flag")?) {
            return Err("duplicate accuracy flag".into());
        }
    }
    Ok(list)
}
fn values(raw: &Value, spec: &[Field], native: bool) -> Result<Value, String> {
    let mut fields = Map::new();
    for &(field, csv, json, scale) in spec {
        let key = if native { json } else { csv };
        let raw = raw.get(key).ok_or_else(|| format!("missing field {key}"))?;
        let value = if raw.is_null() || (!native && raw == "") {
            Value::Null
        } else {
            let n = if native {
                raw.as_f64().map(|x| x * scale)
            } else {
                raw.as_str().and_then(|s| s.trim().parse::<f64>().ok())
            };
            Value::from(
                n.filter(|x| x.is_finite())
                    .ok_or_else(|| format!("invalid number in {key}"))?,
            )
        };
        fields.insert(field.into(), value);
    }
    Ok(Value::Object(fields))
}
fn observation(stroke: &Value, native: bool, day: &str, activity: &str) -> Result<Value, String> {
    let raw = if native {
        &stroke["measurement"]
    } else {
        stroke
    };
    let id = token(&raw[if native { "id" } else { "measurement_id" }])?;
    let key = if let Some(id) = id {
        digest(format!("measurement:{id}").as_bytes())
    } else {
        let fallback = token(&stroke["shot_key"])?.ok_or("missing shot identity")?;
        digest(format!("shot:{fallback}").as_bytes())
    };
    let hand = token(
        &raw[if native {
            "playerDexterity"
        } else {
            "player_dexterity"
        }],
    )?;
    Ok(json!({
        "key":key,"date":day,"activity":activity,"club":token(&stroke["club"])?,"hand":hand,
        "delivery":values(raw,&DELIVERY,native)?,"launch":values(raw,&LAUNCH,native)?,
        "flags":flags(raw,native)?
    }))
}
fn native_rows(bytes: &[u8]) -> Result<Vec<Value>, String> {
    let export = parse(bytes)?;
    let activity = match export["kind"].as_str() {
        Some("SIMULATOR") => "Course play",
        Some("VIRTUAL_RANGE") => "Virtual range",
        _ => return Err("unknown TrackMan activity".into()),
    };
    let strokes = export["strokes"].as_array().ok_or("missing strokes")?;
    if export
        .get("strokeCount")
        .is_some_and(|v| v.as_u64() != Some(strokes.len() as u64))
    {
        return Err("invalid stroke count".into());
    }
    let zone =
        jiff::tz::TimeZone::get("America/New_York").map_err(|_| "missing Eastern time zone")?;
    strokes
        .iter()
        .map(|stroke| {
            let raw = &stroke["measurement"];
            if !raw.is_object() {
                return Err("missing raw measurement".into());
            }
            let time = [&export["time"], &raw["time"], &stroke["time"]]
                .into_iter()
                .find(|v| !v.is_null() && **v != "")
                .and_then(Value::as_str)
                .ok_or("missing activity timestamp")?;
            let timestamp = time
                .parse::<Timestamp>()
                .map_err(|_| "invalid activity timestamp or missing UTC offset")?;
            let day = timestamp.to_zoned(zone.clone()).date();
            observation(stroke, true, &day.to_string(), activity)
        })
        .collect()
}
fn csv_rows(bytes: &[u8]) -> Result<Vec<Value>, String> {
    // The csv reader recovers silently from truncated quoted fields. Reject
    // those early so a damaged final row cannot masquerade as a real shot.
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let mut quoted = false;
    let mut start = true;
    let mut chars = bytes.iter().copied().peekable();
    while let Some(b) = chars.next() {
        if quoted {
            if b == b'"' {
                match chars.peek() {
                    Some(b'"') => {
                        chars.next();
                    }
                    Some(b',' | b'\r' | b'\n') | None => quoted = false,
                    _ => return Err("unexpected text after quoted CSV field".into()),
                }
            }
        } else {
            quoted = start && b == b'"';
            start = matches!(b, b',' | b'\r' | b'\n');
        }
    }
    if quoted {
        return Err("truncated quoted CSV field".into());
    }
    let mut csv = csv::Reader::from_reader(bytes);
    let headers = csv.headers().map_err(|_| "invalid CSV header")?.clone();
    let fields: HashSet<_> = headers.iter().collect();
    if fields.len() != headers.len()
        || !fields.contains("activity")
        || !fields.contains("activity_date_et")
    {
        return Err("invalid or duplicate CSV columns".into());
    }
    csv.records()
        .map(|item| {
            let record = item.map_err(|_| "malformed CSV record")?;
            let stroke = Value::Object(
                headers
                    .iter()
                    .zip(record.iter())
                    .map(|(k, v)| (k.into(), v.into()))
                    .collect(),
            );
            let activity = stroke["activity"].as_str().ok_or("missing activity")?;
            if !matches!(
                activity,
                "Range practice" | "Bullseye" | "Virtual range" | "Course play"
            ) {
                return Err("unknown TrackMan activity".into());
            }
            let date = stroke["activity_date_et"]
                .as_str()
                .ok_or("missing activity date")?;
            let day = date
                .parse::<Date>()
                .map_err(|_| "invalid Eastern activity date")?;
            if day.to_string() != date {
                return Err("expected YYYY-MM-DD activity date".into());
            }
            observation(&stroke, false, date, activity)
        })
        .collect()
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|e| e.to_string())
}
fn sources(paths: &Path) -> Result<Vec<PathBuf>, String> {
    let list = fs::read_to_string(paths).map_err(|e| e.to_string())?;
    let base = paths.parent().ok_or("missing manifest directory")?;
    let sources: Vec<_> = list
        .trim_start_matches('\u{feff}')
        .lines()
        .filter(|s| !s.trim().is_empty())
        .map(|s| base.join(s))
        .collect();
    if sources.is_empty() {
        return Err("empty TrackMan manifest".into());
    }
    Ok(sources)
}
struct Original {
    rows: Vec<Value>,
    hashes: Vec<String>,
    paths: Vec<PathBuf>,
}
impl Original {
    fn load(manifest: &Path) -> Result<Self, String> {
        let paths = sources(manifest)?;
        let mut hashes = Vec::new();
        let mut rows = Vec::new();
        let mut seen = HashSet::new();
        for (i, path) in paths.iter().enumerate() {
            let data = read(path)?;
            hashes.push(digest(&data));
            let raw = match path
                .extension()
                .and_then(|s| s.to_str())
                .map(str::to_ascii_lowercase)
                .as_deref()
            {
                Some("json") => native_rows(&data),
                Some("csv") => csv_rows(&data),
                _ => Err("expected a CSV or JSON file".into()),
            }
            .map_err(|e| format!("source {}: {e}", i + 1))?;
            if raw.is_empty() {
                return Err(format!("empty source {}", i + 1));
            }
            for (j, mut r) in raw.into_iter().enumerate() {
                if !seen.insert(r["key"].as_str().ok_or("missing shot identity")?.to_owned()) {
                    return Err(format!(
                        "duplicate shot identity in source {}, row {}",
                        i + 1,
                        j + 1
                    ));
                }
                r["source"] = json!(i + 1);
                r["row"] = json!(j + 1);
                rows.push(r);
            }
        }
        for (path, hash) in paths.iter().zip(&hashes) {
            if digest(&read(path)?) != *hash {
                return Err("source changed during import".into());
            }
        }
        if sources(manifest)? != paths {
            return Err("source manifest changed during import".into());
        }
        Ok(Self {
            rows,
            hashes,
            paths,
        })
    }
}
pub fn read_shots(paths: &Path) -> Result<Vec<Value>, String> {
    Ok(Original::load(paths)?.rows)
}

type Point = glam::DVec2;
fn cross(a: Point, b: Point, p: Point) -> f64 {
    (b - a).perp_dot(p - a)
}
fn distance(a: Point, b: Point, p: Point) -> f64 {
    let side = b - a;
    let projection = (p - a).dot(side);
    if projection <= 0. {
        (p - a).length()
    } else if projection >= side.length_squared() {
        (p - b).length()
    } else {
        cross(a, b, p).abs() / side.length()
    }
}
struct Survey {
    edges: Vec<(Point, Point)>,
    uncertainty: f64,
}
impl Survey {
    fn read(id: &str, v: &Value) -> Result<Self, String> {
        if id.trim().is_empty()
            || v["head_id"] != id
            || v["source"].as_str().is_none_or(|s| s.trim().is_empty())
        {
            return Err("survey requires a matching head identifier and source".into());
        }
        let uncertainty = v["uncertainty_mm"]
            .as_f64()
            .filter(|x| x.is_finite() && *x >= 0.)
            .ok_or("invalid survey uncertainty")?;
        let points: Vec<[f64; 2]> = serde_json::from_value(v["vertices_mm"].clone())
            .map_err(|_| "invalid face vertices")?;
        let mut points: Vec<_> = points.into_iter().map(Point::from_array).collect();
        if points.first() == points.last() {
            points.pop();
        }
        if points.len() < 3
            || points
                .iter()
                .enumerate()
                .any(|(i, p)| !p.is_finite() || points[..i].contains(p))
        {
            return Err("expected at least three distinct face vertices".into());
        }
        let edges: Vec<_> = points
            .iter()
            .copied()
            .zip(points.iter().copied().cycle().skip(1))
            .collect();
        for (i, &(a, b)) in edges.iter().enumerate() {
            if points
                .iter()
                .any(|&p| p != a && p != b && distance(a, b, p) == 0.)
                || edges[..i].iter().any(|&(c, d)| {
                    cross(a, b, c) * cross(a, b, d) < 0. && cross(c, d, a) * cross(c, d, b) < 0.
                })
            {
                return Err("self-intersecting or doubled-back perimeter".into());
            }
        }
        Ok(Self { edges, uncertainty })
    }
    fn classify(&self, point: Point) -> &'static str {
        let mut inside = false;
        for &(a, b) in &self.edges {
            if distance(a, b, point) <= self.uncertainty {
                return "edge";
            }
            if (a.y > point.y) != (b.y > point.y) && (cross(a, b, point) > 0.) == (b.y > a.y) {
                inside = !inside;
            }
        }
        if inside {
            "inside"
        } else {
            "outside"
        }
    }
}

fn mask(flags: &Value) -> [bool; 5] {
    let Some(flags) = flags.as_array() else {
        return [false; 5];
    };
    let mut good = [true; 5];
    for flag in flags {
        match flag.as_str() {
            Some("BallSpeed") => good[0] = false,
            Some("LaunchAngle") => good[1] = false,
            Some("LaunchDirection") => good[2] = false,
            Some("SpinRate" | "SpinRateFit") => good[3] = false,
            Some("SpinAxis") => good[4] = false,
            Some("Carry" | "MaxHeight") => (),
            _ => return [false; 5],
        }
    }
    good
}
fn annotate(rows: &mut [Value], survey: &Value) -> Result<(), String> {
    let mut heads: BTreeMap<String, String> =
        serde_json::from_value(survey["heads"].clone()).map_err(|_| "invalid equipment log")?;
    if heads.values().any(|id| id.trim().is_empty()) {
        return Err("missing head identifier".into());
    }
    let mut outlines = BTreeMap::new();
    for (id, v) in survey["outlines"]
        .as_object()
        .ok_or("expected survey outlines")?
    {
        outlines.insert(id, Survey::read(id, v)?);
    }
    for row in rows {
        let head = heads.remove(row["key"].as_str().ok_or("missing shot key")?);
        let delivery = &row["delivery"];
        let complete = !row["club"].is_null() && DELIVERY.iter().all(|s| !delivery[s.0].is_null());
        let strike = match (
            head.as_ref().and_then(|id| outlines.get(id)),
            delivery["toe_mm"].as_f64(),
            delivery["high_mm"].as_f64(),
        ) {
            (Some(surface), Some(x), Some(y)) => surface.classify(Point::new(x, y)),
            _ => "unknown",
        };
        let mut usable = mask(&row["flags"]);
        let mut fields = Map::new();
        for ((name, _, _, _), flag) in LAUNCH.iter().zip(&mut usable) {
            *flag &= !row["launch"][*name].is_null();
            fields.insert((*name).into(), Value::Bool(*flag));
        }
        let velocity = usable[..3].iter().all(|v| *v);
        row["head_id"] = json!(head);
        row["strike"] = json!(strike);
        row["launch_mask"] = Value::Object(fields);
        row["delivery_complete"] = json!(complete);
        row["velocity_candidate"] = json!(velocity);
        row["impact_velocity_candidate"] = json!(complete && velocity);
        row["impact_full_candidate"] = json!(complete && usable.iter().all(|v| *v));
    }
    if !heads.is_empty() {
        return Err("equipment log refers to unknown shots".into());
    }
    Ok(())
}
fn report(original: &Original, shot_hash: String, survey: Option<&[u8]>) -> Value {
    let mut dates: BTreeMap<&str, usize> = BTreeMap::new();
    let mut activities: BTreeMap<&str, BTreeMap<String, usize>> = BTreeMap::new();
    for row in &original.rows {
        *dates.entry(row["date"].as_str().unwrap()).or_default() += 1;
        let counts = activities
            .entry(row["activity"].as_str().unwrap())
            .or_default();
        *counts.entry("total".into()).or_default() += 1;
        *counts.entry("warning".into()).or_default() += usize::from(
            row["flags"]
                .as_array()
                .is_some_and(|flags| !flags.is_empty()),
        );
        *counts.entry("quality_unknown".into()).or_default() += usize::from(row["flags"].is_null());
        *counts
            .entry(format!("strike_{}", row["strike"].as_str().unwrap()))
            .or_default() += 1;
        for field in [
            "delivery_complete",
            "velocity_candidate",
            "impact_velocity_candidate",
            "impact_full_candidate",
        ] {
            *counts.entry(field.into()).or_default() += usize::from(row[field] == true);
        }
    }
    let mut summary = json!({"schema":"impact-evidence-v1","total":original.rows.len(),
        "sources_sha256":original.hashes, "by_date": dates,"by_activity":activities,"shots_sha256":shot_hash});
    if let Some(bytes) = survey {
        summary["surveys_sha256"] = json!(digest(bytes));
    }
    summary
}
fn mapping(bytes: Option<&[u8]>) -> Result<Value, String> {
    match bytes {
        Some(data) => parse(data),
        None => Ok(json!({"heads":{},"outlines":{}})),
    }
}

/// Replay each original source against the private, read-only evidence archive.
/// Check source order, hashes, every field and mask, and all denominators.
pub fn verify(folder: &Path) -> Result<Value, String> {
    let summary = parse(&read(&folder.join("summary.json"))?)?;
    let shots = read(&folder.join("shots.jsonl"))?;
    if summary["schema"] != "impact-evidence-v1" || summary["shots_sha256"] != digest(&shots) {
        return Err("evidence schema or shots digest mismatch".into());
    }
    let surveys = folder.join("surveys.json");
    let survey = surveys
        .try_exists()
        .map_err(|e| e.to_string())?
        .then(|| read(&surveys))
        .transpose()?;
    let mut data = Original::load(&folder.join("paths.txt"))?;
    annotate(&mut data.rows, &mapping(survey.as_deref())?)?;
    let expected = report(&data, digest(&shots), survey.as_deref());
    if expected != summary {
        return Err("evidence source digest, survey or inventory summary mismatch".into());
    }
    let text = std::str::from_utf8(&shots).map_err(|_| "invalid UTF-8 in shot inventory")?;
    let mut lines = text.lines();
    for (i, raw) in data.rows.iter().enumerate() {
        let row = parse(lines.next().ok_or("truncated shot inventory")?.as_bytes())?;
        if row != *raw {
            let field = raw
                .as_object()
                .unwrap()
                .keys()
                .find(|k| row.get(*k) != raw.get(*k))
                .map_or("schema", String::as_str);
            return Err(format!("evidence mismatch at row {} in {field}", i + 1));
        }
    }
    if lines.next().is_some() {
        return Err("extra evidence rows".into());
    }
    Ok(summary)
}

// Keep the v1 canonical wire format. Its SHA-256 identifies observations
// across independently frozen studies, so even spaces between fields matter.
pub(crate) struct V1Format;
impl serde_json::ser::Formatter for V1Format {
    fn begin_array_value<W: ?Sized + Write>(
        &mut self,
        w: &mut W,
        first: bool,
    ) -> std::io::Result<()> {
        if first {
            Ok(())
        } else {
            w.write_all(b", ")
        }
    }
    fn begin_object_key<W: ?Sized + Write>(
        &mut self,
        w: &mut W,
        first: bool,
    ) -> std::io::Result<()> {
        self.begin_array_value(w, first)
    }
    fn begin_object_value<W: ?Sized + Write>(&mut self, w: &mut W) -> std::io::Result<()> {
        w.write_all(b": ")
    }
    fn write_string_fragment<W: ?Sized + Write>(
        &mut self,
        w: &mut W,
        fragment: &str,
    ) -> std::io::Result<()> {
        if fragment.as_bytes().iter().all(|&b| b < 127) {
            return w.write_all(fragment.as_bytes());
        }
        for c in fragment.encode_utf16() {
            if c < 127 {
                w.write_all(&[c as u8])?;
            } else {
                write!(w, "\\u{c:04x}")?;
            }
        }
        Ok(())
    }
    fn write_f64<W: ?Sized + Write>(&mut self, w: &mut W, v: f64) -> std::io::Result<()> {
        let text = serde_json::Number::from_f64(v)
            .ok_or_else(|| std::io::Error::other("nonfinite evidence field"))?
            .to_string();
        if let Some((significand, exponent)) = text.split_once('e') {
            let exp = exponent.parse::<i32>().map_err(std::io::Error::other)?;
            write!(w, "{significand}e{exp:+03}")
        } else if v != 0. && v.abs() < 1e-4 {
            let text = format!("{v:e}");
            let (significand, exponent) = text.split_once('e').unwrap();
            let exp = exponent.parse::<i32>().map_err(std::io::Error::other)?;
            write!(w, "{significand}e{exp:+03}")
        } else {
            w.write_all(text.as_bytes())
        }
    }
}
fn encode(rows: &[Value]) -> Result<Vec<u8>, String> {
    use serde::Serialize;
    let mut output = Vec::new();
    for row in rows {
        row.serialize(&mut serde_json::Serializer::with_formatter(
            &mut output,
            V1Format,
        ))
        .map_err(|e| e.to_string())?;
        output.push(b'\n');
    }
    Ok(output)
}
fn write_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    fs::File::create_new(path)
        .and_then(|mut f| f.write_all(bytes))
        .map_err(|e| e.to_string())
}

/// Validate the entire manifest before creating a fresh private inventory.
/// The survey file is optional. It maps hashed keys to measured heads and
/// contains registered outlines. No club label implies a head assignment.
pub fn write_inventory(
    paths: &Path,
    folder: &Path,
    surveys: Option<&Path>,
) -> Result<Value, String> {
    let mut original = Original::load(paths)?;
    let survey = surveys.map(read).transpose()?;
    annotate(&mut original.rows, &mapping(survey.as_deref())?)?;
    let shots = encode(&original.rows)?;
    let summary = report(&original, digest(&shots), survey.as_deref());
    let mut manifest = String::new();
    for source in &original.paths {
        let absolute = std::path::absolute(source).map_err(|e| e.to_string())?;
        manifest.push_str(absolute.to_str().ok_or("invalid source path")?);
        manifest.push('\n');
    }
    let mut directory = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        directory.mode(0o700);
    }
    directory.create(folder).map_err(|e| e.to_string())?;
    write_new(&folder.join("paths.txt"), manifest.as_bytes())?;
    write_new(&folder.join("shots.jsonl"), &shots)?;
    if let Some(survey) = survey {
        write_new(&folder.join("surveys.json"), &survey)?;
    }
    let mut report = serde_json::to_vec_pretty(&summary).map_err(|e| e.to_string())?;
    report.push(b'\n');
    write_new(&folder.join("summary.json"), &report)?;
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn export() -> Value {
        json!({"kind":"SIMULATOR","time":"2026-06-02T03:45:00.0000001Z","strokeCount":1,
            "strokes":[{"club":"7Iron","measurement":{
                "id":"test","reducedAccuracy":null,"playerDexterity":"Left",
                "clubSpeed":44.704,"attackAngle":-1,"clubPath":0,"faceAngle":1,"dynamicLoft":15,
                "impactOffset":0.035,"impactHeight":0,"ballSpeed":53.6448,"launchAngle":12,
                "launchDirection":0,"spinRate":3200,"spinAxis":-1},
                "normalizedMeasurement":{"ballSpeed":999,"reducedAccuracy":["Carry"]},
                "impactLocation":{"height":0.02}}]})
    }
    fn csv() -> String {
        let mut headers = vec![
            "activity",
            "activity_date_et",
            "shot_key",
            "reduced_accuracy",
            "normalized_spin_rate_rpm",
            "impact_location_offset_mm",
        ];
        headers.extend(DELIVERY.iter().chain(&LAUNCH).map(|spec| spec.1));
        let mut data = vec!["Range practice", "2026-06-01", "test", "", "4500", "22"];
        data.extend([""; 7]);
        data.extend(["120", "12", "0", "", "-1"]);
        format!("\u{feff}{}\r\n{}\r\n", headers.join(","), data.join(","))
    }
    fn survey() -> Value {
        json!({"head_id":"A","source":"synthetic perimeter","uncertainty_mm":1,
            "vertices_mm":[[-20,-10],[40,-10],[40,20],[-20,20]]})
    }
    fn decode(v: &Value) -> Result<Vec<Value>, String> {
        native_rows(&serde_json::to_vec(v).unwrap())
    }

    #[test]
    fn original_units_timezones_and_missing_measurements() {
        let absent = csv_rows(csv().replace("reduced_accuracy", "unused").as_bytes()).unwrap();
        assert!(absent[0]["flags"].is_null());
        let warned = csv_rows(
            csv()
                .replace(",test,,", ",second,\"[\"\"SpinRateFit\"\"]\",")
                .as_bytes(),
        )
        .unwrap();
        assert_eq!(warned[0]["flags"], json!(["SpinRateFit"]));
        let csv = csv_rows(csv().as_bytes()).unwrap().remove(0);
        assert!(csv["launch"]["spin_rpm"].is_null() && csv["delivery"]["toe_mm"].is_null());
        assert!(csv["club"].is_null() && csv["hand"].is_null());
        assert_eq!(csv["flags"], json!([]));
        assert_eq!(csv["launch"]["speed_mph"], 120.);
        let mut native = export();
        let row = decode(&native).unwrap().remove(0);
        assert_eq!(row["key"], digest(b"measurement:test"));
        assert_eq!(csv["key"], digest(b"shot:test"));
        assert_ne!(row["key"], csv["key"]);
        assert_eq!(row["activity"], "Course play");
        assert_eq!(row["date"], "2026-06-01");
        assert_eq!(row["hand"], "Left");
        assert!((row["delivery"]["club_mph"].as_f64().unwrap() - 100.).abs() < 1e-10);
        assert!((row["launch"]["speed_mph"].as_f64().unwrap() - 120.).abs() < 1e-10);
        assert_eq!(row["delivery"]["toe_mm"], 35.);
        assert_eq!(row["delivery"]["high_mm"], 0.);
        native["time"] = json!("2026-12-02T04:15:00Z");
        native["strokes"][0]["measurement"]
            .as_object_mut()
            .unwrap()
            .remove("reducedAccuracy");
        let winter = decode(&native).unwrap().remove(0);
        assert_eq!(winter["date"], "2026-12-01");
        assert!(winter["flags"].is_null());
        native["time"] = json!("2026-06-02T04:15:00Z");
        assert_eq!(decode(&native).unwrap()[0]["date"], "2026-06-02");
        native["strokes"][0]["measurement"]["impactHeight"] = Value::Null;
        native["strokes"][0]["measurement"]["impactOffset"] = json!(-0.003);
        let delivery = &decode(&native).unwrap()[0]["delivery"];
        assert!(delivery["high_mm"].is_null());
        assert_eq!(delivery["toe_mm"], -3.);
    }
    #[test]
    fn malformed_observations_do_not_get_coerced() {
        assert!(parse(br#"{"outer":{"one":null,"one":2}}"#).is_err());
        for invalid in ["NaN,", "-inf,", "bogus,"] {
            assert!(csv_rows(csv().replace("120,", invalid).as_bytes()).is_err());
        }
        for invalid in ["\"-1", "\"-1\"1"] {
            assert!(csv_rows(csv().replace("-1", invalid).as_bytes()).is_err());
        }
        assert!(csv_rows(csv().replace(",test,", ",,").as_bytes()).is_err());
        assert!(csv_rows(
            csv()
                .replace("Range practice", "Unknown activity")
                .as_bytes()
        )
        .is_err());
        assert!(csv_rows(csv().replace("activity_date_et", "activity").as_bytes()).is_err());
        assert!(csv_rows(csv().replace("120,", "120,12,").as_bytes()).is_err());
        for bad in [json!(false), json!("38"), json!([])] {
            let mut v = export();
            v["strokes"][0]["measurement"]["clubSpeed"] = bad;
            assert!(decode(&v).is_err());
        }
        for bad in [
            json!("SpinRate"),
            json!([""]),
            json!([true]),
            json!(["Carry", "Carry"]),
            json!({}),
        ] {
            let mut v = export();
            v["strokes"][0]["measurement"]["reducedAccuracy"] = bad.clone();
            assert!(decode(&v).is_err());
            assert!(flags(&json!({"reduced_accuracy":bad.to_string()}), false).is_err());
        }
        for (field, value) in [
            ("kind", json!("other")),
            ("time", json!("2026-06-02T03:45:00")),
            ("strokeCount", json!(2)),
        ] {
            let mut v = export();
            v[field] = value;
            assert!(decode(&v).is_err());
        }
        for key in ["id", "clubPath"] {
            let mut v = export();
            v["strokes"][0]["measurement"]
                .as_object_mut()
                .unwrap()
                .remove(key);
            assert!(decode(&v).is_err());
        }
    }
    #[test]
    fn incomplete_strikes_and_unassigned_surveys_remain_unknown() {
        let raw = decode(&export()).unwrap().remove(0);
        let mut survey_log = mapping(None).unwrap();
        let key = raw["key"].as_str().unwrap();
        survey_log["outlines"]["A"] = survey();
        let mut rows = [raw.clone()];
        annotate(&mut rows, &survey_log).unwrap();
        assert_eq!(rows[0]["strike"], "unknown");
        assert_eq!(rows[0]["impact_full_candidate"], true);
        survey_log["heads"][key] = json!("A");
        for field in ["toe_mm", "high_mm"] {
            let mut rows = [raw.clone()];
            rows[0]["delivery"][field] = Value::Null;
            annotate(&mut rows, &survey_log).unwrap();
            let [row] = rows;
            assert_eq!(row["strike"], "unknown");
            assert_eq!(row["velocity_candidate"], true);
            assert_eq!(row["impact_velocity_candidate"], false);
        }
        let mut rows = [raw.clone(), raw.clone(), raw];
        rows[0]["club"] = Value::Null;
        rows[1]["flags"] = json!(["Carry", "MaxHeight"]);
        rows[1]["launch"]["axis_deg"] = Value::Null;
        rows[2]["flags"] = json!(["LaunchAngle"]);
        annotate(&mut rows, &mapping(None).unwrap()).unwrap();
        assert_eq!(rows[0]["impact_full_candidate"], false);
        assert_eq!(rows[1]["launch_mask"]["axis_deg"], false);
        assert_eq!(rows[1]["impact_velocity_candidate"], true);
        assert_eq!(rows[2]["velocity_candidate"], false);
        assert_eq!(rows[2]["launch_mask"]["speed_mph"], true);
        assert_eq!(rows[2]["launch_mask"]["elevation_deg"], false);
    }
    #[test]
    fn per_field_flags_and_no_geometry_rejection() {
        let raw = decode(&export()).unwrap().remove(0);
        let mut mapping = mapping(None).unwrap();
        let key = raw["key"].as_str().unwrap();
        mapping["heads"][key] = json!("A");
        mapping["outlines"]["A"] = survey();
        for (x, expected) in [(20., "inside"), (40., "edge"), (55., "outside")] {
            let mut rows = [raw.clone()];
            rows[0]["delivery"]["toe_mm"] = json!(x);
            annotate(&mut rows, &mapping).unwrap();
            let [row] = rows;
            assert_eq!(row["delivery"]["toe_mm"], x);
            assert_eq!(row["strike"], expected);
            assert_eq!(row["impact_full_candidate"], true);
        }
        for warning in ["SpinRate", "SpinRateFit", "SpinAxis"] {
            let mut rows = [raw.clone()];
            rows[0]["flags"] = json!([warning]);
            annotate(&mut rows, &mapping).unwrap();
            let [row] = rows;
            assert_eq!(row["impact_velocity_candidate"], true);
            assert_eq!(row["impact_full_candidate"], false);
            assert_eq!(
                row["launch_mask"][if warning == "SpinAxis" {
                    "axis_deg"
                } else {
                    "spin_rpm"
                }],
                false
            );
        }
        assert_eq!(
            mask(&json!(["LaunchAngle", "Carry", "MaxHeight"])),
            [true, false, true, true, true]
        );
        for bad in [
            Value::Null,
            json!(["PotentialGhost"]),
            json!(["SpinAxis", "unknown"]),
        ] {
            assert_eq!(mask(&bad), [false; 5]);
        }
        mapping["heads"]["unmapped"] = json!("B");
        assert!(annotate(&mut [raw], &mapping).is_err());
    }
    #[test]
    fn perimeter_winding_uncertainty_and_invalid_surveys() {
        let mut outline = survey();
        let rectangle = Survey::read("A", &outline).unwrap();
        for (x, y, expected) in [
            (36., 0., "inside"),
            (-23., 0., "outside"),
            (0., 15., "inside"),
            (0., -15., "outside"),
            (39., 0., "edge"),
            (40., 0., "edge"),
            (41., 0., "edge"),
        ] {
            assert_eq!(rectangle.classify(Point::new(x, y)), expected);
        }
        for field in ["source", "head_id", "vertices_mm", "uncertainty_mm"] {
            let mut bad = survey();
            bad[field] = Value::Null;
            assert!(Survey::read("A", &bad).is_err());
        }
        for invalid in [json!(true), json!(-1)] {
            let mut bad = survey();
            bad["uncertainty_mm"] = invalid;
            assert!(Survey::read("A", &bad).is_err());
        }
        outline["uncertainty_mm"] = json!(0.);
        assert_eq!(
            Survey::read("A", &outline)
                .unwrap()
                .classify(Point::new(40., 0.)),
            "edge"
        );
        outline["uncertainty_mm"] = json!(1.);
        assert_eq!(rectangle.classify(Point::new(40.5, 20.5)), "edge");
        assert_eq!(rectangle.classify(Point::new(41., 21.)), "outside");
        assert!(Survey::read("B", &outline).is_err());
        let mut perimeter = json!([[0, 0], [10, 0], [10, 10], [5, 5], [0, 10], [0, 0]]);
        for _ in 0..2 {
            outline["vertices_mm"] = perimeter.clone();
            let survey = Survey::read("A", &outline).unwrap();
            for (x, y, expected) in [(2., 5., "inside"), (5., 8., "outside"), (7., 6., "edge")] {
                assert_eq!(survey.classify(Point::new(x, y)), expected);
            }
            perimeter.as_array_mut().unwrap().reverse();
        }
        for v in [
            json!([[1, 2], [2, 3]]),
            json!([[0, 0], [1, 1], [2, 2]]),
            json!([[0, 0], [2, 2], [2, 0], [0, 2]]),
            json!([[0, 0], [2, 0], [1, 0], [1, 4]]),
            json!([[0, 0], [2, 0], [0, 0], [0, 3]]),
        ] {
            outline["vertices_mm"] = v;
            assert!(Survey::read("A", &outline).is_err());
        }
    }

    #[test]
    fn import_verify_and_tamper_detection() {
        let temp = std::env::temp_dir().join(format!(
            "dimple-evidence-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&temp).unwrap();
        let paths = temp.join("paths.txt");
        let file = temp.join("native.json");
        let out = temp.join("out");
        let surveys = temp.join("surveys.json");
        fs::write(&file, export().to_string()).unwrap();
        fs::write(temp.join("shots.csv"), csv()).unwrap();
        fs::write(&paths, "shots.csv\nnative.json\n").unwrap();
        let raw = read_shots(&paths).unwrap();
        assert_eq!(raw[1]["source"], 2);
        assert_eq!(raw[1]["row"], 1);
        let key = raw[1]["key"].as_str().unwrap();
        fs::write(
            &surveys,
            json!({"heads":{key:"A"},"outlines":{"A":survey()}}).to_string(),
        )
        .unwrap();
        let summary = write_inventory(&paths, &out, Some(&surveys)).unwrap();
        assert_eq!(summary["total"], 2);
        assert_eq!(summary["by_activity"]["Course play"]["strike_inside"], 1);
        assert_eq!(
            summary["by_activity"]["Range practice"]["delivery_complete"],
            0
        );
        assert_eq!(verify(&out).unwrap(), summary);
        assert!(write_inventory(&paths, &out, None).is_err());
        fs::write(&paths, "native.json\nnative.json\n").unwrap();
        assert!(read_shots(&paths).is_err());
        fs::write(&paths, "shots.csv\nshots.csv\n").unwrap();
        assert!(read_shots(&paths).is_err());
        fs::write(
            temp.join("shots.csv"),
            csv().replace("shot_key", "measurement_id"),
        )
        .unwrap();
        fs::write(&paths, "shots.csv\nnative.json\n").unwrap();
        assert!(read_shots(&paths).is_err());
        fs::write(temp.join("shots.csv"), csv()).unwrap();
        fs::write(&file, format!("{}\n", export())).unwrap();
        assert!(verify(&out).is_err());
        fs::write(&file, export().to_string()).unwrap();
        fs::write(out.join("shots.jsonl"), "{}\n").unwrap();
        assert!(verify(&out).is_err());
        fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    #[ignore = "requires the private evidence-v1 under LEAD_EVIDENCE"]
    fn archived_inventory() {
        let folder = PathBuf::from(std::env::var_os("LEAD_EVIDENCE").unwrap()).join("evidence-v1");
        let summary = verify(&folder).unwrap();
        assert_eq!(summary["total"], 1879);
        let mut data = read_shots(&folder.join("paths.txt")).unwrap();
        annotate(&mut data, &mapping(None).unwrap()).unwrap();
        let original = read(&folder.join("shots.jsonl")).unwrap();
        let replay = encode(&data).unwrap();
        for (i, (a, b)) in original
            .split(|c| *c == b'\n')
            .zip(replay.split(|c| *c == b'\n'))
            .enumerate()
        {
            let index = a.iter().zip(b).position(|(x, y)| x != y);
            assert!(
                a == b,
                "different archived encoding on row {}, byte {index:?}",
                i + 1
            );
        }
        assert_eq!(summary["shots_sha256"], digest(&replay));
    }
}
