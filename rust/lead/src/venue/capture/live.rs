//! Audit the historical 0.5x Lead study, Trail and Behind native evidence.
//! A tentative fit, a manual frame selection and a staged stroke without
//! its matching receipt cannot establish a read or a committed game stroke.
use super::*;
use crate::venue::flight_study::recorded;
const POSITIONS: [&str; 3] = ["behind", "trail", "lead"];
const MODEL: &str = "ball-3d-v1";
const LEAD: &str = "lead-uw-temporal-v1";
const COLUMNS: [&str; 4] = ["attempt", "position", "outcome", "capture"];
const EXTRA: [&str; 16] = [
    "recorded_at_utc",
    "club",
    "tee_mm",
    "lens",
    "focal_source",
    "calibration",
    "result",
    "burst_frames",
    "burst_gaps",
    "raw_luma",
    "movie",
    "movie_gaps",
    "matched_frames",
    "max_delta_ms",
    "trackman_session_id",
    "measurement_id",
];
type Counts = BTreeMap<String, usize>;
fn inc(counts: &mut Counts, k: &str) {
    *counts.entry(k.to_owned()).or_default() += 1
}
fn uid(raw: &Value) -> Result<String> {
    let mut s = text(raw)?;
    if let Some(rest) = s.strip_prefix("urn:uuid:") {
        s = rest
    }
    if let Some(rest) = s.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
        s = rest
    }
    let s = s.replace('-', "");
    if s.len() != 32 || !s.bytes().all(|v| v.is_ascii_hexdigit()) {
        return Err("invalid capture or session identity".into());
    }
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &s[..8],
        &s[8..12],
        &s[12..16],
        &s[16..20],
        &s[20..]
    )
    .to_ascii_uppercase())
}
fn load(path: &Path) -> Result<Value> {
    let bytes = match fs::read(path) {
        Ok(v) => v,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Value::Null),
        Err(e) => return Err(e.into()),
    };
    let v = parse(&bytes)?;
    if v.as_object().is_none_or(|m| m.is_empty()) {
        return Err("invalid metadata object".into());
    }
    Ok(v)
}
fn game_state(root: &Path, key: &str, shot: &Value) -> Result<&'static str> {
    let mut game = &shot["game"];
    let staged = &shot["stagedGame"];
    if !staged.is_null() {
        let rid = uid(&shot["roundID"])?;
        if uid(&staged["stroke"]["id"])? != key {
            return Err("wrong staged stroke".into());
        }
        let session = load(&root.join("SwingScope/Sessions").join(format!("{rid}.json")))?;
        if session.is_null() {
            return Ok("game_unknown");
        }
        if uid(&session["id"])? != rid {
            return Err("wrong session".into());
        }
        let receipt = &session["gameReceipts"][key];
        if !receipt.is_null() && uid(receipt)? == uid(&staged["receipt"])? {
            game = &staged["stroke"]
        }
    }
    if !game.is_null() {
        if uid(&game["id"])? != key {
            return Err("wrong game stroke".into());
        }
        if game["source"] == "capture" && game["mulligan"] != true {
            return Ok("committed");
        }
    }
    Ok("no_commit_evidence")
}
fn align(video: &Value, clip: &Value, burst: &Value, row: &mut Value) -> Result<&'static str> {
    if video["verified_clock"] != true {
        return Err("missing movie time stamps".into());
    }
    let pts: Vec<f64> = serde_json::from_value(video["pts"].clone())?;
    let scale = number(&video["timescale"])?;
    let times = pts.iter().map(|p| (p - pts[0]) / scale).collect::<Vec<_>>();
    let offset = number(&clip["automatic"]["offsetSeconds"])?;
    let reference = number(&burst["detections"][0]["time"])?;
    let burst: Vec<f64> = serde_json::from_value(burst["timesSeconds"].clone())?;
    if !burst.contains(&reference) || !(0.0..=*times.last().ok_or("empty clock")?).contains(&offset)
    {
        return Err("Lead trigger lies outside the recording".into());
    }
    let mut matched = 0;
    let mut worst = 0_f64;
    for t in &burst {
        let wanted = offset + (*t - reference);
        let err = times
            .iter()
            .map(|p| (p - wanted).abs())
            .fold(f64::INFINITY, f64::min);
        worst = worst.max(err);
        matched += usize::from(err <= 0.0005)
    }
    row["matched_frames"] = json!(matched);
    row["movie_gaps"] = json!(video["gap_after"]
        .as_array()
        .ok_or("invalid gap inventory")?
        .len());
    row["max_delta_ms"] = json!((worst * 1e7).round_ties_even() / 1e4);
    Ok(if matched == burst.len() {
        "aligned"
    } else {
        "partial"
    })
}
fn movie(folder: &Path, clip: &Value, burst: &Value, row: &mut Value) -> Result<&'static str> {
    let path = folder.join("swing.mov");
    if clip["interrupted"] == true || clip["mountChanged"] == true {
        return Ok("interrupted");
    }
    if clip.is_null() || !path.is_file() {
        return Ok(if burst["requestedClipID"].is_null() {
            "not_requested"
        } else {
            "missing"
        });
    }
    if burst.is_null() {
        return Ok("no_burst");
    }
    if clip["clock"].as_object().is_none_or(|v| v.is_empty()) {
        return Ok("missing_clock");
    }
    let Ok(probe) = recorded::probe(&path, None) else {
        return Ok("unreadable");
    };
    align(
        &recorded::video_clock("lead", clip, &probe, None)?,
        clip,
        burst,
        row,
    )
}
struct Evidence<'a> {
    root: &'a Path,
    key: &'a str,
    shot: Value,
    clip: Value,
    burst: Value,
}
impl Evidence<'_> {
    fn lead(&self, native: &Value, counts: &mut Counts, row: Option<&mut Value>) -> Result<()> {
        let Self {
            root,
            key,
            shot,
            clip,
            burst,
        } = self;
        let lens = &native["leadOptics"];
        let source = text(&lens["focalSource"])?;
        let native_size = |v: &Value| v["width"] == 1920 && v["height"] == 1080 && v["fps"] == 240;
        if lens["isUltraWide"] != true
            || !native_size(lens)
            || !matches!(source, "frame" | "format" | "correctedFormat")
            || !burst.is_null() && burst["leadOptics"] != *lens
            || !shot.is_null() && shot["capture"]["leadOptics"] != *lens
        {
            return Err("conflicting Lead optics".into());
        }
        inc(counts, "ultra_wide");
        inc(counts, &format!("focal_source:{source}"));
        if !burst["requestedClipID"].is_null() && uid(&burst["requestedClipID"])? != *key {
            return Err("wrong Lead movie request".into());
        }
        if !clip.is_null() {
            let c = &clip["capture"];
            let k = &c["leadOptics"];
            if clip["mount"] != "landscape"
                || clip["impactPosition"] != "Lead side"
                || !native_size(c)
                || clip["automatic"]["reviewOnly"] != true
                || !burst.is_null()
                    && uid(&clip["automatic"]["session"])? != uid(&burst["sessionID"])?
                || [
                    "isUltraWide",
                    "width",
                    "height",
                    "fps",
                    "distortionCorrection",
                ]
                .iter()
                .any(|f| lens.get(f).is_none() || lens[f] != k[f])
            {
                return Err("wrong Lead companion movie".into());
            }
            for f in ["fx", "fy"] {
                let ratio = number(&k[f])? / number(&lens[f])?;
                if !(ratio > 0.99 && ratio < 1.01) {
                    return Err("wrong companion focal length".into());
                }
            }
            for f in ["cx", "cy"] {
                if (number(&k[f])? - number(&lens[f])?).abs() >= 4. {
                    return Err("wrong companion principal point".into());
                }
            }
            inc(counts, "companion_metadata");
        }
        let Some(row) = row else { return Ok(()) };
        row["lens"] = json!("0.5x");
        row["focal_source"] = json!(source);
        row["calibration"] = native["calibration"].clone();
        if !burst.is_null() {
            let times: Vec<f64> = serde_json::from_value(burst["timesSeconds"].clone())?;
            if burst["width"] != 960
                || burst["height"] != 540
                || !(1..=52).contains(&times.len())
                || times.windows(2).any(|w| w[1] <= w[0])
            {
                return Err("invalid Lead burst clock or dimensions".into());
            }
            let raw = root.join("Strike").join(key).join("frames.gray");
            let complete = raw
                .metadata()
                .is_ok_and(|f| f.is_file() && f.len() == times.len() as u64 * 960 * 540);
            row["burst_frames"] = json!(times.len());
            row["burst_gaps"] = json!(times
                .windows(2)
                .filter(|w| w[1] - w[0] > 1.5 / 240.)
                .count());
            row["raw_luma"] = json!(if complete {
                "complete"
            } else {
                "missing_or_partial"
            });
        }
        let status = movie(&root.join("FullSwings").join(key), clip, burst, row)?;
        row["movie"] = json!(status);
        inc(counts, &format!("movie:{status}"));
        Ok(())
    }
    fn inspect(&self, position: &str, mut row: Option<&mut Value>) -> Result<Counts> {
        let Self {
            root,
            key,
            shot,
            clip,
            burst,
        } = self;
        let mut side = load(
            &root
                .join("FullSwings")
                .join(key)
                .join(format!("{MODEL}.json")),
        )?;
        let mut counts = Counts::new();
        if [shot, clip, burst, &side].iter().all(|r| r.is_null()) {
            inc(&mut counts, "missing_metadata");
            return Ok(counts);
        }
        let companion = position == "lead" && clip["impactPosition"] == "Lead side";
        if (!side.is_null() || !clip.is_null() && !companion) && position != "behind"
            || !burst.is_null() && position != "lead"
        {
            return Err("position conflicts with saved folder".into());
        }
        if let Some(r) = row.as_mut().filter(|_| !burst.is_null()) {
            r["recorded_at_utc"] = burst["recordedAt"].clone();
            r["club"] = burst["club"].clone();
            r["tee_mm"] = burst["teeMM"].clone();
            r["lens"] = json!(if burst["leadOptics"]["isUltraWide"] == false {
                "1x"
            } else {
                ""
            });
        }
        if !shot.is_null() {
            if shot["portraitClipID"].is_null() == (position == "behind")
                || if position == "lead" {
                    shot["impactCamera"] != "lead"
                } else {
                    !shot["impactCamera"].is_null()
                }
            {
                return Err("position conflicts with shot".into());
            }
            let session = if !burst["sessionID"].is_null() {
                &burst["sessionID"]
            } else {
                &clip["automatic"]["session"]
            };
            if !session.is_null()
                && !shot["roundID"].is_null()
                && uid(session)? != uid(&shot["roundID"])?
            {
                return Err("conflicting capture and shot sessions".into());
            }
            if !shot["portraitClipID"].is_null() && uid(&shot["portraitClipID"])? != *key {
                return Err("wrong portrait clip".into());
            }
            if shot["calibration"]["foam"] == true {
                return Err("expected regulation play".into());
            }
        }
        for r in [clip, shot] {
            if !r.is_null() && (uid(&r["id"])? != *key || r["capture"]["demo"] != false) {
                return Err("mismatched or demo capture".into());
            }
        }
        if clip["foam"] == true || burst["practiceBall"] == true || burst["close"] == true {
            return Err("expected regulation capture".into());
        }
        if !side.is_null() {
            if uid(&side["clipID"])? != *key || side["model"] != MODEL {
                return Err("mismatched portrait sidecar".into());
            }
            if side["manual"].as_bool().ok_or("missing manual flag")? {
                side = Value::Null
            }
        }
        inc(&mut counts, "saved_metadata");
        inc(&mut counts, game_state(root, key, shot)?);
        let analysis = &shot["analysis"];
        let mut records = [analysis, &side, burst]
            .into_iter()
            .map(|r| &r["live3D"])
            .filter(|v| !v.is_null());
        let Some(native) = records.next() else {
            inc(&mut counts, "unknown");
            return Ok(counts);
        };
        if records.any(|v| v != native) {
            return Err("conflicting copies of live 3D evidence".into());
        }
        if uid(&native["shotID"])? != *key
            || native["position"] != position
            || !(native["model"] == MODEL || position == "lead" && native["model"] == LEAD)
        {
            return Err("wrong native shot, position or model".into());
        }
        if native["model"] == LEAD {
            self.lead(native, &mut counts, row)?
        } else if companion
            || !native["leadOptics"].is_null()
            || burst["leadOptics"]["isUltraWide"] == true
        {
            return Err("wrong model for Lead camera".into());
        }
        inc(&mut counts, "live3D");
        if native["calibration"] == "Ball" {
            inc(&mut counts, "ball_setup")
        }
        if native["weightsSHA256"].is_null() {
            inc(&mut counts, "missing_weights_id")
        } else {
            let hash = text(&native["weightsSHA256"])?;
            if hash.len() != 64
                || !hash
                    .bytes()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
            {
                return Err("invalid detector digest".into());
            }
            inc(&mut counts, &format!("weights:{hash}"))
        }
        let mut launches = vec![];
        let hit = &analysis["launch"];
        if !analysis["live3D"].is_null() && !hit.is_null() {
            launches.push([
                number(&hit["mph"])?,
                number(&hit["elevation"])?,
                number(&hit["direction"])?,
            ])
        }
        if !side["live3D"].is_null() && side["values"].as_array().is_some_and(|a| !a.is_empty()) {
            launches.push(vector(&side["values"])?)
        }
        let outcome = if !launches.is_empty() {
            if !native["issue"].is_null() || launches.first() != launches.last() {
                return Err("conflicting launch evidence".into());
            }
            "read"
        } else if !native["issue"].is_null() {
            "no_read"
        } else {
            "unknown"
        };
        inc(&mut counts, outcome);
        Ok(counts)
    }
}
pub fn audit(root: &Path, roster: &[u8], pairing: bool) -> Result<(Value, Vec<Value>)> {
    if !["SwingScope", "FullSwings", "Strike"]
        .iter()
        .any(|dir| root.join(dir).is_dir())
    {
        return Err("expected a Dimple library root".into());
    }
    let mut reader = csv::Reader::from_reader(roster);
    if reader.headers()?.iter().ne(COLUMNS) {
        return Err("expected attempt,position,outcome,capture".into());
    }
    let (mut attempts, mut captures) = (BTreeSet::new(), BTreeSet::new());
    let mut sheet = vec![];
    let mut report = POSITIONS
        .map(|v| {
            (
                v,
                BTreeMap::from([("strike", Counts::new()), ("control", Counts::new())]),
            )
        })
        .into_iter()
        .collect::<BTreeMap<_, _>>();
    for record in reader.records() {
        let r = record?;
        if r.iter().any(|s| s.trim() != s) || r[0].is_empty() || !attempts.insert(r[0].to_owned()) {
            return Err("invalid roster row or duplicate attempt".into());
        }
        let view = &r[1];
        let panel = report
            .get_mut(view)
            .and_then(|p| p.get_mut(&r[2]))
            .ok_or("unknown position or outcome")?;
        inc(panel, "attempts");
        let mut row = (pairing && view == "lead")
            .then(|| json!({"attempt":&r[0],"position":view,"outcome":&r[2],"capture":&r[3]}));
        if r[3].is_empty() {
            inc(panel, "unlinked");
            if let Some(r) = row.as_mut() {
                r["result"] = json!("unlinked")
            }
        } else {
            let key = uid(&json!(&r[3]))?;
            if !captures.insert(key.clone()) {
                return Err("duplicate capture".into());
            }
            let e = Evidence {
                root,
                key: &key,
                shot: load(&root.join("SwingScope").join(&key).join("shot.json"))?,
                clip: load(&root.join("FullSwings").join(&key).join("capture.json"))?,
                burst: load(&root.join("Strike").join(&key).join("capture.json"))?,
            };
            let counts = e.inspect(view, row.as_mut())?;
            if let Some(r) = row.as_mut() {
                r["result"] = json!(["missing_metadata", "read", "no_read", "unknown"]
                    .iter()
                    .find(|k| counts.contains_key(**k))
                    .ok_or("missing result")?)
            }
            for (k, v) in counts {
                *panel.entry(k).or_default() += v
            }
        }
        if let Some(r) = row {
            sheet.push(r)
        }
    }
    if attempts.is_empty() {
        return Err("empty roster".into());
    }
    Ok((json!(report), sheet))
}
pub(super) fn run(args: &[String]) -> Result<()> {
    let [root, roster, opts @ ..] = args else {
        return Err("field-live3d LIBRARY ROSTER.csv [--lead-pairing NEW.csv]".into());
    };
    let dest = match opts {
        [] => None,
        [flag, path] if flag == "--lead-pairing" => Some(path),
        _ => return Err("expected --lead-pairing NEW.csv".into()),
    };
    let (report, rows) = audit(Path::new(root), &fs::read(roster)?, dest.is_some())?;
    if let Some(path) = dest {
        let mut writer = csv::WriterBuilder::new()
            .terminator(csv::Terminator::CRLF)
            .from_writer(fs::File::create_new(path)?);
        let names = || COLUMNS.into_iter().chain(EXTRA);
        writer.write_record(names())?;
        for r in &rows {
            writer.write_record(names().map(|key| match &r[key] {
                Value::Null => String::new(),
                Value::String(s) => s.clone(),
                v => v.to_string(),
            }))?
        }
        writer.flush()?;
    }
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const K: &str = "00000000-0000-0000-0000-00000000000A";
    const J: &str = "00000000-0000-0000-0000-00000000000B";
    const H: &str = "00000000-0000-0000-0000-00000000000C";
    fn save(root: &Path, file: &str, v: &Value) -> Result<()> {
        let p = root.join(file);
        fs::create_dir_all(p.parent().unwrap())?;
        fs::write(p, v.to_string())?;
        Ok(())
    }
    fn shot(view: &str) -> Value {
        json!({"id":K,"capture":{"demo":false},"analysis":{"launch":{"mph":95,"elevation":20,"direction":1},"live3D":{"shotID":K,"position":view,"model":MODEL,"calibration":"Ball","weightsSHA256":"a".repeat(64)}}})
    }
    fn review(root: &Path, lines: &str) -> Result<(Value, Vec<Value>)> {
        audit(
            root,
            format!("attempt,position,outcome,capture\n{lines}").as_bytes(),
            true,
        )
    }
    #[test]
    fn attempts_and_control_coverage() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let mut r = shot("trail");
        r["analysis"]["launch"] = Value::Null;
        r["analysis"]["live3D"]["issue"] = json!("Insufficient evidence");
        let path = format!("SwingScope/{K}/shot.json");
        save(root, &path, &r)?;
        let (v, _) = review(
            root,
            &format!("a,trail,strike,\nb,trail,strike,{J}\nc,trail,control,{K}"),
        )?;
        assert_eq!(
            v["trail"]["strike"],
            json!({"attempts":2,"unlinked":1,"missing_metadata":1})
        );
        let c = &v["trail"]["control"];
        assert_eq!(c["ball_setup"], 1);
        assert_eq!(c["no_read"], 1);
        assert!(c.get("read").is_none());
        assert_eq!(c[format!("weights:{}", "a".repeat(64))], 1);
        for row in [
            format!("a,trail,strike,{K}\na,trail,strike,"),
            format!(
                "a,trail,strike,{K}\nb,trail,strike,{}",
                K.to_ascii_lowercase()
            ),
            format!("a,lead,strike,{K}"),
            "".into(),
            " a,trail,strike,".into(),
        ] {
            assert!(review(root, &row).is_err())
        }
        r["analysis"]["live3D"]["shotID"] = json!(H);
        save(root, &path, &r)?;
        assert!(review(root, &format!("a,trail,strike,{K}")).is_err());
        Ok(())
    }
    #[test]
    fn automatic_and_manual_evidence_do_not_double_count() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let mut r = shot("behind");
        let mut side = json!({"clipID":K,"model":MODEL,"manual":false,"live3D":r["analysis"]["live3D"],"values":[95,20,1]});
        let path = format!("FullSwings/{K}/{MODEL}.json");
        let check = || -> Result<Value> {
            Ok(review(root, &format!("a,behind,strike,{K}"))?.0["behind"]["strike"].clone())
        };
        save(root, &path, &side)?;
        assert_eq!(check()?["read"], 1);
        side["manual"] = json!(true);
        save(root, &path, &side)?;
        assert_eq!(check()?["unknown"], 1);
        side["manual"] = json!(false);
        save(root, &path, &side)?;
        r["game"] = json!({"id":K,"source":"capture"});
        r["portraitClipID"] = json!(K);
        save(root, &format!("SwingScope/{K}/shot.json"), &r)?;
        let c = check()?;
        assert_eq!(c["read"], 1);
        assert_eq!(c["committed"], 1);
        assert_eq!(c["live3D"], 1);
        side["values"][2] = json!(-1);
        save(root, &path, &side)?;
        assert!(check().is_err());
        Ok(())
    }
    #[test]
    fn receipt_must_match_before_commit() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let mut r =
            json!({"roundID":J,"stagedGame":{"stroke":{"id":K,"source":"capture"},"receipt":H}});
        assert_eq!(game_state(root, K, &r)?, "game_unknown");
        for receipt in [J, H] {
            save(
                root,
                &format!("SwingScope/Sessions/{J}.json"),
                &json!({"id":J,"gameReceipts":{(K):receipt}}),
            )?;
            assert_eq!(game_state(root, K, &r)? == "committed", receipt == H)
        }
        r["stagedGame"]["stroke"]["mulligan"] = json!(true);
        assert_eq!(game_state(root, K, &r)?, "no_commit_evidence");
        Ok(())
    }
    fn ultra() -> (Value, Value, Value) {
        let lens = json!({"isUltraWide":true,"width":1920,"height":1080,"fps":240,"distortionCorrection":false,"fx":360,"fy":360,"cx":479.5,"cy":269.5,"focalSource":"format","formatFOV":106.26});
        let mut r = shot("lead");
        r["impactCamera"] = json!("lead");
        r["roundID"] = json!(J);
        r["capture"]["leadOptics"] = lens.clone();
        r["analysis"]["live3D"]["leadOptics"] = lens.clone();
        r["analysis"]["live3D"]["model"] = json!(LEAD);
        let times = |n, offset: f64| (0..n).map(|i| offset + i as f64 / 240.).collect::<Vec<_>>();
        let b = json!({"live3D":r["analysis"]["live3D"],"leadOptics":lens,"requestedClipID":K,"sessionID":J,"width":960,"height":540,"teeMM":0,"club":"7 iron","timesSeconds":times(4,42.),"detections":[{"time":42.+1./240.}]});
        let c = json!({"id":K,"mount":"landscape","impactPosition":"Lead side","automatic":{"session":J,"offsetSeconds":2./240.,"reviewOnly":true},"clock":{"seconds":times(6,0.)},"capture":{"demo":false,"width":1920,"height":1080,"fps":240,"iso":800,"exposure":0.0005,"leadOptics":lens}});
        (r, b, c)
    }
    #[test]
    fn missing_companion_does_not_change_launch() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let (mut r, mut b, mut c) = ultra();
        let shot = format!("SwingScope/{K}/shot.json");
        let burst = format!("Strike/{K}/capture.json");
        let clip = format!("FullSwings/{K}/capture.json");
        let check = || {
            review(
                root,
                &format!("a,lead,strike,{K}\nb,lead,strike,\nc,lead,control,"),
            )
        };
        save(root, &burst, &b)?;
        assert_eq!(check()?.0["lead"]["strike"]["unknown"], 1);
        save(root, &shot, &r)?;
        save(root, &clip, &c)?;
        let (report, sheet) = check()?;
        let p = &report["lead"]["strike"];
        assert_eq!(p["attempts"], 2);
        assert_eq!(p["read"], 1);
        assert_eq!(p["ultra_wide"], 1);
        assert_eq!(p["focal_source:format"], 1);
        assert_eq!(sheet[0]["movie"], "missing");
        assert_eq!(sheet[0]["raw_luma"], "missing_or_partial");
        assert_eq!(sheet[1]["result"], "unlinked");
        assert!(sheet.iter().all(|r| r.get("measurement_id").is_none()));
        c["automatic"]["session"] = json!(H);
        save(root, &clip, &c)?;
        assert!(check().is_err());
        fs::remove_file(root.join(clip))?;
        r["analysis"]["live3D"]["issue"] = json!("Uncertain trajectory");
        r["analysis"]["launch"] = Value::Null;
        save(root, &shot, &r)?;
        assert!(check().is_err());
        b["requestedClipID"] = Value::Null;
        b["live3D"] = r["analysis"]["live3D"].clone();
        save(root, &burst, &b)?;
        let (report, sheet) = check()?;
        assert_eq!(report["lead"]["strike"]["no_read"], 1);
        assert_eq!(sheet[0]["movie"], "not_requested");
        Ok(())
    }
    #[test]
    fn last_sighting_anchor_and_movie_gaps() -> Result<()> {
        let (_, b, mut c) = ultra();
        let packets = (0..6)
            .map(|i| json!({"pts":50+i*250,"flags":if i==0{"K_"}else{"__"}}))
            .collect::<Vec<_>>();
        let mut probe = json!({"streams":[{"codec_type":"video","codec_name":"h264","width":1920,"height":1080,"has_b_frames":0,"nb_frames":6,"time_base":"1/60000","bit_rate":"72000000"}],"packets":packets});
        let mut row = json!({});
        let v = recorded::video_clock("lead", &c, &probe, None)?;
        assert_eq!(align(&v, &c, &b, &mut row)?, "aligned");
        assert_eq!(row["matched_frames"], 4);
        probe["packets"].as_array_mut().unwrap().remove(3);
        probe["streams"][0]["nb_frames"] = json!(5);
        assert!(recorded::video_clock("lead", &c, &probe, None).is_err());
        c["clock"]["seconds"].as_array_mut().unwrap().remove(3);
        let v = recorded::video_clock("lead", &c, &probe, None)?;
        assert_eq!(align(&v, &c, &b, &mut row)?, "partial");
        assert_eq!(row["matched_frames"], 3);
        assert_eq!(row["movie_gaps"], 1);
        Ok(())
    }
}
