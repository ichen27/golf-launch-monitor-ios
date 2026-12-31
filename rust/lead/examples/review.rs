//! Standalone private review with native video controls. No external requests.
use lead::source::Delivery;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt::Write;
use std::{fs, path::Path};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn load(file: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(file)?)?)
}
fn token(v: &Value) -> Result<&str> {
    let s = v.as_str().ok_or("missing text")?;
    if s.is_empty()
        || !s
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    {
        return Err("invalid field".into());
    }
    Ok(s)
}
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [base, raised, review, extra, out] = args.as_slice() else {
        return Err("expected BASE RAISED CAPTURE EXTRA NEW_DIR".into());
    };
    let out = Path::new(out);
    fs::create_dir(out)?;
    fs::create_dir(out.join("clips"))?;
    let mut shots = BTreeMap::new();
    let mut eligible = 0;
    let mut total = 0;
    let mut cards = String::new();
    let mut clips = 0;
    let mut ball = 0;
    let mut club = 0;
    for (dataset, captures) in [(base, review), (raised, extra)] {
        let root = Path::new(dataset);
        let book = load(&root.join("collection.json"))?;
        if book["review_only"] != true {
            return Err("requires review layers".into());
        }
        let mut rows = BTreeMap::new();
        for item in book["cases"].as_array().ok_or("missing cases")? {
            let id = token(&item["id"])?;
            let scene = load(&root.join("scenes").join(id).join("scene.json"))?;
            let d: Delivery = serde_json::from_value(scene["club"]["delivery"].clone())?;
            let driver = item["head"] != "pro241";
            let ok = item["diagnostic"] == false;
            let group = token(&item["source_group"])?;
            let p = shots.entry(group.to_owned()).or_insert((driver, d, false));
            if p.0 != driver || p.1 != d {
                return Err("delivery changed across variants".into());
            }
            p.2 |= ok;
            eligible += usize::from(ok);
            total += 1;
            rows.insert(id, scene);
        }
        let captures = Path::new(captures);
        let audit = load(&captures.join("audit.json"))?;
        for record in audit["clips"].as_array().ok_or("missing audit")? {
            let id = token(&record["id"])?;
            let scene = rows.get(id).ok_or("unknown clip")?;
            let [speed, attack, path, face, loft, toe, high] =
                serde_json::from_value::<Delivery>(record["delivery"].clone())?.values();
            let name = match token(&record["head"])? {
                "tsi3" => "TSi3 driver",
                "stealth_plus" => "Stealth Plus proxy",
                "pro241" => "Pro 241 iron",
                _ => return Err("unknown head".into()),
            };
            let tee = scene["conditions"]["tee_m"].as_f64().ok_or("missing tee")? * 1000.;
            let split = token(&record["split"])?;
            let venue = token(&record["venue"])?;
            let b = record["ball_targets"].as_u64().ok_or("missing targets")?;
            let c = record["club_targets"].as_u64().ok_or("missing targets")?;
            let mph = record["launch"][0].as_f64().ok_or("missing speed")?;
            let rpm = record["launch"][3].as_f64().ok_or("missing spin")?;
            ball += b;
            club += c;
            clips += 1;
            fs::copy(
                captures.join(format!("preview/{id}.mp4")),
                out.join(format!("clips/{id}.mp4")),
            )?;
            let status = std::process::Command::new("ffmpeg")
                .args(["-v", "error", "-nostdin", "-ss", "1", "-i"])
                .arg(out.join(format!("clips/{id}.mp4")))
                .args(["-frames:v", "1", "-threads", "1", "-q:v", "2"])
                .arg(out.join(format!("clips/{id}.jpg")))
                .status()?;
            if !status.success() {
                return Err("could not extract impact poster".into());
            }
            write!(
                cards,
                r#"<article><small>{split} · {venue} · {tee:.0} mm tee gap</small><h3>{name}</h3>
<video src="clips/{id}.mp4" poster="clips/{id}.jpg" controls muted loop playsinline preload="metadata"></video>
<p><b>{speed:.1} mph</b> · loft {loft:.1}° · attack {attack:+.1}°<br>Path {path:+.1}° · face {face:+.1}°<br>Strike {toe:+.1} mm toe · {high:+.1} mm high</p>
<footer>Simulated ball · {mph:.1} mph · {rpm:.0} rpm<br>Targets · {b} ball · {c} clubhead<br>{id}</footer></article>"#
            )?;
        }
    }
    let mut charts = String::new();
    for driver in [true, false] {
        let mut marks = String::new();
        let mut n = 0;
        let mut passed = 0;
        for (is_driver, d, ok) in shots.values() {
            if driver != *is_driver {
                continue;
            }
            n += 1;
            passed += usize::from(*ok);
            let (x, y) = (220. + 3.7 * d.toe_mm, 145. - 3.7 * d.high_mm);
            let color = if *ok { "#147061" } else { "#bc623a" };
            write!(marks,"<circle cx='{x:.2}' cy='{y:.2}' r='3.6' fill='{color}' opacity='.78'><title>{:+.1} mm toe, {:+.1} mm high</title></circle>",d.toe_mm,d.high_mm)?;
        }
        let name = if driver { "Driver" } else { "7-iron" };
        write!(
            charts,
            r##"<article><h3>{name} · {passed} of {n} deliveries</h3><svg viewBox="0 0 440 288" role="img" aria-label="{name} strike map">
<path d="M35 145H405 M220 26V264" stroke="#acc5bc" fill="none"/><g text-anchor="middle" fill="#476962" font-size="13">
<text x="220" y="16">+30 mm high</text><text x="220" y="283">−30 mm</text><text x="48" y="164">Heel</text><text x="396" y="164">Toe</text></g>{marks}</svg></article>"##
        )?;
    }
    let count = shots.len();
    let passed = shots.values().filter(|p| p.2).count();
    let html = format!(
        r#"<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Dimple · Lead horizontal</title><style>
*{{box-sizing:border-box}}body{{background:#f3f5f1;color:#112f2a;margin:0 auto;padding:5vw;max-width:1310px;font:16px/1.58 system-ui}}
h1,h2,h3{{letter-spacing:-.035em;line-height:1.1}}h1{{font-size:clamp(37px,6vw,72px);margin:18px 0}}h2{{margin:44px 0 18px;font-size:32px}}h3{{margin:8px 0 18px;font-size:21px}}
header{{border-top:4px solid #166659;padding-top:22px}}p{{max-width:77ch}}small,footer{{font:13px/1.6 ui-monospace,monospace;color:#476962}}small{{text-transform:uppercase;letter-spacing:.06em}}
section{{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,300px),1fr));gap:17px}}
article{{padding:20px;border-radius:14px;background:white}}svg,video{{width:100%;display:block}}video{{aspect-ratio:16/9;background:#112f2a;border-radius:6px}}footer{{border-top:1px solid #d6e3de;padding-top:13px}}
</style><header><small>Dimple &nbsp; / &nbsp; Lead horizontal &nbsp; / &nbsp; Private study</small><h1>From strike to flight</h1>
<p>Each point comes from a TrackMan delivery. The simulator replays the seven measured values together, then predicts launch and flight. The body motion, club model and tee height are assumptions. The scene does not reproduce your full body motion. The strike coordinates have no independent mark for comparison.</p></header>
<h2>{passed} of {count} deliveries passed in at least one scene</h2>
<p><b style="color:#147061">Green</b> marks a candidate. <b style="color:#bc623a">Orange</b> marks a delivery held for review. The axes show reported offsets from the face origin. Each point appears once across the two tee setups and the two driver models. Hover for millimetres.</p>
<section>{charts}</section>
<p>{eligible} of {total} scenes passed the geometry and motion screens. The synthetic splits keep dates and source motions together. The frozen generation fit includes these dates, so test clips cannot establish accuracy against future TrackMan sessions.</p>
<h2>{clips} Lead camera clips</h2>
<p>Play at 20× slow motion or scrub to 1.00 s for impact. Each sequence contains 37 instantaneous frames sampled at 240 Hz. The separate visibility pass identified {ball} ball and {club} clubhead targets. Storm uses review lighting and a global shutter. Phone and RTX validation remain open.</p>
<section>{cards}</section></html>"#
    );
    fs::write(out.join("Review.html"), html)?;
    Ok(())
}
