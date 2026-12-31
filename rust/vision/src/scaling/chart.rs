//! Render the released comparison from its JSON tables.
use super::*;
use serde_json::Value;
const INK: &str = "#163332";
const MUTED: &str = "#496362";
const GREEN: &str = "#08786b";
const AMBER: &str = "#d79436";
const GRAY: &str = "#cedcdb";
const LABELS: [(&str, &str); 10] = [
    ("baseline", "BallNet"),
    ("A", "A · Multiscale"),
    ("B", "B · Residual"),
    ("C1", "C1 · Repeated"),
    ("C", "C · Five frames"),
    ("D", "D · Hybrid"),
    ("E", "E · Transformer"),
    ("F", "F · Transformer"),
    ("ensemble", "Ensemble"),
    ("student", "Student"),
];
fn text(x: i32, y: i32, label: &str, color: &str, size: u8, end: bool, weight: u16) -> String {
    let anchor = if end { "end" } else { "start" };
    format!(
        r#"<text x="{x}" y="{y}" fill="{color}" font-size="{size}" text-anchor="{anchor}" font-weight="{weight}">{label}</text>"#
    )
}
fn rect(x: f64, y: i32, w: f64, h: u8, fill: &str) -> String {
    format!(r#"<rect x="{x:.2}" y="{y}" width="{w:.2}" height="{h}" fill="{fill}"/>"#)
}
pub fn render(results: &Value, training: &Value, benchmark: &Value) -> Result<String> {
    let total = results["baseline"]["summary"]["total"]
        .as_u64()
        .filter(|n| *n != 0)
        .ok_or("missing baseline count")?;
    let mut out=vec![r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1120 688" role="img">
<title>Launch accuracy on fresh synthetic regulation strikes</title>
<rect width="1120" height="688" fill="#fcfdfb"/>
<g font-family="Arial, sans-serif" font-size="16">"##.to_owned(),
        text(32,42,"Launch accuracy on fresh synthetic shots",INK,28,false,700),
        text(32,73,&format!("{total} regulation strikes   /   Limits are ±3 mph in speed and ±1.5° in each launch angle."),MUTED,16,false,400)];
    for (x, c, label) in [
        (32, GREEN, "Within limits"),
        (190, AMBER, "Outside limits"),
        (360, GRAY, "No reading"),
    ] {
        out.push(rect(x as f64, 98, 14., 14, c));
        out.push(text(x + 22, 111, label, INK, 16, false, 400));
    }
    out.push(text(32, 156, "Model", MUTED, 15, false, 700));
    for (x, label) in [
        (264, "Added params"),
        (713, "Pass"),
        (804, "Missed"),
        (942, "P90 mph"),
        (1080, "Time, ms"),
    ] {
        out.push(text(x, 156, label, MUTED, 15, true, 700));
    }
    out.push(rect(32., 167, 1050., 1, GRAY));
    let params = |key: &str| {
        training[key]["parameters"]
            .as_u64()
            .ok_or("missing parameter count")
    };
    for (i, (name, label)) in LABELS.into_iter().enumerate() {
        let r = &results[name]["summary"];
        let passed = r["passed"].as_u64().ok_or("missing pass count")?;
        let missed = r["no_read"].as_u64().ok_or("missing missed count")?;
        let outside = total
            .checked_sub(passed)
            .and_then(|n| n.checked_sub(missed))
            .ok_or("mismatched shot count")?;
        if r["total"] != total {
            return Err("mismatched shot count".into());
        }
        let y = 196 + i as i32 * 42;
        if matches!(name, "A" | "ensemble") {
            out.push(rect(32., y - 27, 1050., 1, GRAY))
        }
        out.push(text(32, y, label, INK, 16, false, 600));
        let count = match name {
            "baseline" => 0,
            "ensemble" => {
                serde_json::from_value::<Vec<String>>(training["student"]["teachers"].clone())?
                    .iter()
                    .map(|m| params(m))
                    .sum::<std::result::Result<u64, _>>()?
            }
            key => params(key)?,
        };
        let count = if count == 0 {
            "—".to_owned()
        } else {
            format!("{:.1}M", count as f64 / 1e6)
        };
        out.push(text(264, y, &count, MUTED, 16, true, 400));
        let mut start = 292.;
        for (n, c) in [(passed, GREEN), (outside, AMBER), (missed, GRAY)] {
            let width = n as f64 * 337. / total as f64;
            out.push(rect(start, y - 15, width, 17, c));
            start += width;
        }
        out.push(text(
            713,
            y,
            &format!("{:.1}%", passed as f64 / total as f64 * 100.),
            GREEN,
            17,
            true,
            700,
        ));
        out.push(text(804, y, &missed.to_string(), INK, 16, true, 400));
        let number = |v: &Value| {
            v.as_f64()
                .map_or_else(|| "—".to_owned(), |x| format!("{x:.2}"))
        };
        out.push(text(
            942,
            y,
            &number(&r["speed_percentiles"][1]),
            INK,
            16,
            true,
            400,
        ));
        out.push(text(
            1080,
            y,
            &number(&benchmark[name]["median_ms"]),
            INK,
            16,
            true,
            400,
        ));
    }
    out.push(rect(32., 594, 1050., 1, GRAY));
    out.push(text(32,625,"Missed shots had no reading. P90 is the 90th percentile of absolute speed error among returned readings.",MUTED,15,false,400));
    out.push(text(32,651,"Time is median added inference for 20 crops on an M4. It excludes detection, tracking, video decoding and network time.",MUTED,15,false,400));
    out.push("</g></svg>\n".to_owned());
    Ok(out.join("\n"))
}
