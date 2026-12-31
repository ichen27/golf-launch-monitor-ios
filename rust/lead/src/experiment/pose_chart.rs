use serde_json::Value;
use std::fmt::Write;

fn count(row: &Value, key: &str) -> Result<u64, String> {
    row[key]
        .as_u64()
        .ok_or_else(|| format!("invalid count {key}"))
}

fn number(row: &Value, key: &str) -> Result<String, String> {
    match row.get(key) {
        Some(Value::Null) => Ok("—".into()),
        Some(v) if v.as_f64().is_some_and(|x| x >= 0. && x.is_finite()) => {
            let x = v.as_f64().unwrap();
            Ok(if x < 0.005 {
                "&lt;0.01".into()
            } else if x >= 10000. {
                format!("{x:.1e}")
            } else {
                format!("{x:.2}")
            })
        }
        _ => Err(format!("invalid error {key}")),
    }
}

pub(super) fn chart(summary: &Value) -> Result<String, String> {
    let mount = match summary["mount"].as_str() {
        Some("main") => "Standard mount",
        Some("main-near") => "Closer mount",
        _ => return Err("unknown Lead mount".into()),
    };
    let scenes = count(summary, "scenes")?;
    let groups = count(summary, "groups")?;
    let rows = summary["rows"].as_array().ok_or("missing results")?;
    let mut svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1270 820" width="1270" height="820" role="img" aria-labelledby="title desc">
<title id="title">Synthetic 1× Lead strike accuracy · {mount}</title>
<desc id="desc">Bars show the fraction of all reference contacts reconstructed within five millimeters, including missed reads in each denominator. Strike and pose errors are shown separately.</desc>
<rect width="1270" height="820" fill="#f6f5f0"/>
<g font-family="Helvetica Neue, Arial, sans-serif" fill="#15332e" font-size="18">
<text x="48" y="49" font-size="15" font-weight="bold" letter-spacing="2.5">DIMPLE   /   SYNTHETIC STUDY   /   1× LEAD</text>
<text x="1222" y="49" text-anchor="end">{mount}   ·   240 fps</text>
<text x="46" y="105" font-size="41" font-weight="bold">How often was the strike within 5 mm?</text>
<text x="48" y="143">{scenes} projected scenes from {groups} source groups. Only scenes with a simulated contact enter the comparison.</text>
<rect x="44" y="172" width="1182" height="461" rx="18" fill="white"/>
<path d="M68 216H778 M803 216H969 M995 216H1201" stroke="#c8d6d0"/>
<g font-weight="bold">
<text x="69" y="202">First contact</text>
<text x="804" y="202">Strike error (mm)</text>
<text x="995" y="202">Mean 3D pose error</text>
</g>
<g font-size="16" fill="#475f58">
<text x="69" y="242">Landmarks or baseline</text>
<text x="285" y="242">Within 5 mm</text>
<g text-anchor="end">
<text x="654" y="242">Hits / trials</text><text x="772" y="242">Reads</text>
<text x="875" y="242">Mean</text><text x="964" y="242">90th pct.</text>
<text x="1101" y="242">Center (mm)</text><text x="1198" y="242">Angle (°)</text>
</g></g>
<rect x="55" y="310" width="1160" height="50" rx="8" fill="#e7f4ed"/>
"##
    );
    for (i, (key, label)) in [
        ("aligned", "Exact at impact"),
        ("forecast", "Exact before impact"),
        ("quarter_pixel", "0.25 px noise"),
        ("shaft_bands", "0.25 px + 3 bands"),
        ("one_pixel", "1 px noise"),
        ("rim_only", "Exact rim only"),
        ("center", "Guess face center"),
    ]
    .iter()
    .enumerate()
    {
        let r = rows
            .iter()
            .find(|v| v["name"] == *key)
            .ok_or_else(|| format!("missing row {key}"))?;
        let n = count(r, "n")?;
        let reads = count(r, "reads")?;
        let within = count(r, "within")?;
        if n == 0 || within > reads || reads > n {
            return Err(format!("invalid trial counts for {key}"));
        }
        let y = 281 + i * 54;
        let p = within as f64 / n as f64;
        let color = if *key == "center" {
            "#937049"
        } else {
            "#15705a"
        };
        writeln!(svg, r##"<g transform="translate(0 {y})">
<text x="69" y="6">{label}</text>
<rect x="285" y="-7" width="154" height="14" rx="4" fill="#e2e9e6"/>
<rect x="285" y="-7" width="{:.2}" height="14" rx="4" fill="{color}"/>
<g text-anchor="end">
<text x="518" y="6" font-weight="bold">{:.1}%</text><text x="654" y="6">{within} / {n}</text><text x="772" y="6">{reads}</text>"##, 154. * p, 100. * p).unwrap();
        for (x, field) in [
            (875, "mean_mm"),
            (964, "p90_mm"),
            (1101, "position_mm"),
            (1198, "rotation_deg"),
        ] {
            writeln!(svg, r#"<text x="{x}" y="6">{}</text>"#, number(r, field)?).unwrap();
        }
        svg.push_str("</g></g>\n");
    }
    svg.push_str(r##"<g font-size="17" fill="#354e46">
<text x="48" y="667">The first row uses a frame aligned to nominal impact. Forecasts reuse each motion at four timings, up to one frame before impact.</text>
<text x="48" y="698">The camera, ball at rest and club shape are known. Noise is the standard deviation per pixel axis. The rim test omits the hosel and shaft.</text>
<text x="48" y="729">The bands are three hypothetical shaft markers, each measured with the same 0.25 px noise when in frame.</text>
<text x="48" y="760">Missed contacts count against the 5 mm score. Strike errors use returned locations. Pose errors use all fitted poses at reference contact.</text>
<text x="48" y="791">These results test geometry with synthetic landmarks. Visibility, motion blur and accuracy on phone footage remain untested here.</text>
</g></g></svg>
"##);
    Ok(svg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn misses_stay_in_denominator_and_unknown_pose_is_blank() {
        let rows = [
            "aligned",
            "forecast",
            "quarter_pixel",
            "shaft_bands",
            "one_pixel",
            "rim_only",
            "center",
        ]
        .map(|name| {
            json!({"name": name, "n":4, "reads":3, "within":2,
                "mean_mm":3.5, "p90_mm":6., "position_mm":null, "rotation_deg":null})
        });
        let mut input = json!({"mount":"main-near","scenes":4,"groups":2,"rows":rows});
        let svg = chart(&input).unwrap();
        assert!(svg.contains("Closer mount"));
        assert!(svg.contains(">50.0%</text>"));
        assert!(svg.contains(">2 / 4</text>"));
        assert!(svg.contains(">—</text>"));
        input["rows"][0]["within"] = json!(4);
        assert!(chart(&input).is_err());
    }
}
