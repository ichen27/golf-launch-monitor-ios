//! Paired pass-rate differences for the synthetic temporal model study.
use dimple_course::{repo, Result};
use serde_json::Value;
use std::fs;

fn chart(report: &Value) -> Result<String> {
    let mut rows = vec![];
    let mut limit = 1.0_f64;
    for (title, other) in [
        ("Transformer · 4k", "transformer-4000"),
        ("CNN baseline", ""),
        ("TCN · 96k", "tcn-96000"),
        ("Hybrid · 96k", "hybrid-96000"),
    ] {
        for seed in [417, 819] {
            let model = format!("transformer-96000-{seed}");
            let v = if other.is_empty() {
                &report["scores"][model]["core"]["paired_success"]
            } else {
                &report["paired"][format!("{model} vs {other}-{seed}")]["core"]
            };
            let pct = |v: &Value| {
                v.as_f64()
                    .filter(|x| (-1.0..=1.0).contains(x))
                    .map(|x| 100. * x)
                    .ok_or("Missing or invalid paired fraction")
            };
            let values = [
                pct(&v["delta"])?,
                pct(&v["paired95"][0])?,
                pct(&v["paired95"][1])?,
            ];
            for x in values {
                limit = limit.max(x.abs().ceil());
            }
            rows.push((title, seed, values));
        }
    }
    let mut out = vec![
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1000 518" role="img">
<title>96k transformer minus each comparison model, percentage points</title>
<rect width="1000" height="518" fill="#f7f9fa"/>
<g font-family="Helvetica, Arial, sans-serif" fill="#142d3b">"##
            .to_string(),
    ];
    fn text(
        x: impl std::fmt::Display,
        y: usize,
        s: &str,
        size: u32,
        anchor: &str,
        weight: u32,
    ) -> String {
        format!(
            r#"<text x="{x}" y="{y}" text-anchor="{anchor}" font-size="{size}" font-weight="{weight}">{s}</text>"#
        )
    }
    let x = |v: f64| {
        let full = format!("{:.2}", 550. + 210. * v / limit);
        full.strip_suffix('0').unwrap_or(&full).to_string()
    };
    out.extend([
        text(28,39,"Does the 96k transformer pass more shots?",26,"start",700),
        text(28,69,"Difference in pass rate on the same 1,200 synthetic regulation launches, in percentage points.",18,"start",400),
        text(28,112,"Comparison model",16,"start",700),
        text(263,112,"Seed",16,"middle",700),
        text(880,112,"Change  [95% interval]",16,"middle",700),
    ]);
    for y in [130, 290] {
        out.push(format!(
            r##"<rect x="16" y="{y}" width="968" height="80" fill="#eaf0f3"/>"##
        ));
    }
    for tick in -(limit as i32)..=limit as i32 {
        let (color, width, label) = if tick == 0 {
            ("#526b76", 2, "0".to_owned())
        } else {
            ("#ccd8dc", 1, format!("{tick:+}"))
        };
        let pos = x(tick as f64);
        out.push(format!(
            r#"<path d="M{pos} 125v328" stroke="{color}" stroke-width="{width}"/>"#
        ));
        out.push(text(pos, 112, &label, 16, "middle", 400));
    }
    for (i, (title, seed, [delta, lo, hi])) in rows.into_iter().enumerate() {
        let y = 152 + (i / 2) * 80 + 36 * (i % 2);
        if i % 2 == 0 {
            out.push(text(28, y + 24, title, 18, "start", 600));
        }
        out.push(text(263, y + 6, &seed.to_string(), 17, "middle", 400));
        let color = if i % 2 == 0 { "#007965" } else { "#4056ad" };
        out.push(format!(
            r#"<path d="M{} {y}H{}" stroke="{color}" stroke-width="4" stroke-linecap="round"/>"#,
            x(lo),
            x(hi)
        ));
        out.push(format!(
            r#"<circle cx="{}" cy="{y}" r="7" fill="{color}" stroke="white" stroke-width="1.5"/>"#,
            x(delta)
        ));
        out.push(text(
            880,
            y + 6,
            &format!("{delta:+.2}  [{lo:+.2}, {hi:+.2}]"),
            17,
            "middle",
            400,
        ));
    }
    out.push(text(28,492,"Right of zero favors the 96k transformer. Intervals use 10,000 paired draws within shot and setting groups.",16,"start",400));
    out.push("</g></svg>\n".into());
    Ok(out.join("\n"))
}
fn build() -> Result<String> {
    chart(&serde_json::from_slice(&fs::read(
        repo().join("examples/temporal/test.json"),
    )?)?)
}
fn main() -> Result<()> {
    fs::write(repo().join("examples/temporal/paired.svg"), build()?)?;
    Ok(())
}
#[test]
fn exact_published_chart() -> Result<()> {
    assert_eq!(
        build()?,
        fs::read_to_string(repo().join("examples/temporal/paired.svg"))?
    );
    assert!(chart(&Value::Null).is_err());
    Ok(())
}
