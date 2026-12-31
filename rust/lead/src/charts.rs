//! Rebuild the three published figures from versioned public summaries.
use serde::{
    de::{DeserializeOwned, MapAccess, Visitor},
    Deserialize, Deserializer,
};
use serde_json::Value;
use std::{
    collections::BTreeSet,
    fmt::{self, Write},
    fs,
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const MINT: &str = "#abeb67";
const BLUE: &str = "#72d8d4";
const MUTED: &str = "#a3b9bc";
const WHITE: &str = "#f1f8f5";
const BG: &str = "#0b191d";

fn load<T: DeserializeOwned>(root: &Path, name: &str) -> Result<T> {
    let data = fs::read(root.join(name)).map_err(|e| format!("{name}: {e}"))?;
    serde_json::from_slice(&data).map_err(|e| format!("{name}: {e}").into())
}

fn escape(label: &str) -> String {
    label
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#x27;")
}

struct Figure(String);

struct Bar {
    label: String,
    value: f64,
    caption: String,
    color: &'static str,
}

impl Bar {
    fn count(label: String, n: u64, total: u64, color: &'static str) -> Self {
        Self {
            label,
            value: n as f64,
            caption: format!("{n} / {total}"),
            color,
        }
    }

    fn yards(label: String, value: f64, color: &'static str) -> Self {
        Self {
            label,
            value,
            caption: format!("{value:.2} yd"),
            color,
        }
    }
}

impl Figure {
    fn new(title: &str, subtitle: &str, height: usize) -> Self {
        let mut fig = Self(format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="1040" height="{height}" viewBox="0 0 1040 {height}" role="img"><title>{}</title><desc>{}</desc>
<rect width="1040" height="{height}" rx="18" fill="{BG}"/>
"#,
            escape(title),
            escape(subtitle)
        ));
        fig.text(38, 48, title, (29, WHITE, 700, "start"));
        fig.text(38, 81, subtitle, (18, MUTED, 400, "start"));
        fig
    }

    fn text(
        &mut self,
        x: usize,
        y: usize,
        label: &str,
        (size, color, weight, align): (usize, &str, usize, &str),
    ) {
        writeln!(self.0,r#"<text x="{x}" y="{y}" font-family="Helvetica, Arial, sans-serif" font-size="{size}" font-weight="{weight}" fill="{color}" text-anchor="{align}">{}</text>"#,escape(label)).unwrap();
    }

    fn rect(&mut self, x: usize, y: usize, width: f64, height: usize, color: &str) {
        writeln!(
            self.0,
            r#"<rect x="{x}" y="{y}" width="{width:.2}" height="{height}" rx="5" fill="{color}"/>"#
        )
        .unwrap();
    }

    fn bars(&mut self, y: usize, heading: &str, rows: Vec<Bar>, limit: f64) {
        self.text(38, y, heading, (17, BLUE, 700, "start"));
        for (i, row) in rows.into_iter().enumerate() {
            let cy = y + (i + 1) * 35;
            self.text(38, cy, &row.label, (18, WHITE, 400, "start"));
            self.rect(354, cy - 14, 519., 14, "#21353a");
            self.rect(354, cy - 14, 519. * row.value / limit, 14, row.color);
            self.text(999, cy, &row.caption, (18, WHITE, 700, "end"));
        }
    }

    fn note(&mut self, y: usize, text: &str) {
        self.text(38, y, text, (17, MUTED, 400, "start"));
    }

    fn finish(self) -> String {
        self.0 + "</svg>\n"
    }
}

#[derive(Deserialize)]
struct Placement {
    cm: i32,
    angle: i32,
    all: Counts,
}

#[derive(Deserialize)]
struct Counts {
    within_all: u64,
    hits: u64,
}

fn placement(root: &Path) -> Result<String> {
    let grid: Vec<Placement> = load(root, "placement/grid.summary.json")?;
    let mut confirm: Vec<Placement> = load(root, "placement/confirm.summary.json")?;
    let heights: BTreeSet<_> = grid.iter().map(|r| r.cm).collect();
    let angles: BTreeSet<_> = grid.iter().map(|r| r.angle).collect();
    let poses: BTreeSet<_> = grid.iter().map(|r| (r.cm, r.angle)).collect();
    if heights.len() != 6
        || angles.len() != 6
        || grid.len() != 36
        || poses.len() != 36
        || confirm.len() != 7
        || grid
            .iter()
            .any(|r| r.all.hits != 54 || r.all.within_all > 54)
        || confirm
            .iter()
            .any(|r| r.all.hits != 126 || r.all.within_all > 126)
    {
        return Err("expected the complete 54-strike grid and 126-strike confirmation".into());
    }
    let mut fig = Figure::new(
        "Where does the camera see launch best?",
        "Synthetic strikes within 3 mph and 1.5° on both angles. Missed readings count against each view.",
        800,
    );
    fig.text(
        38,
        129,
        "GRID    /    Passes per 54 strikes",
        (17, BLUE, 700, "start"),
    );
    fig.text(
        999,
        129,
        "Angle from directly behind",
        (17, MUTED, 400, "end"),
    );
    for (i, h) in heights.iter().enumerate() {
        fig.text(
            38,
            204 + 44 * i,
            &format!("{h} cm"),
            (18, WHITE, 600, "start"),
        );
    }
    for (j, a) in angles.iter().enumerate() {
        fig.text(
            209 + 144 * j,
            164,
            &format!("{a}°"),
            (18, WHITE, 600, "middle"),
        );
    }
    for r in grid {
        let x = 144 + 144 * angles.range(..r.angle).count();
        let y = 179 + 44 * heights.range(..r.cm).count();
        let n = r.all.within_all;
        let index = [30, 40, 48, 52].partition_point(|&t| t <= n);
        let color = ["#244047", "#30635d", "#408168", "#76bd78", "#abe776"][index];
        fig.rect(x, y, 130., 37, color);
        fig.text(
            x + 65,
            y + 25,
            &n.to_string(),
            (19, if n >= 48 { BG } else { WHITE }, 700, "middle"),
        );
    }
    confirm.sort_by_key(|r| (std::cmp::Reverse(r.all.within_all), r.angle));
    let rows = confirm
        .into_iter()
        .map(|r| {
            Bar::count(
                format!("{} cm   /   {}°", r.cm, r.angle),
                r.all.within_all,
                r.all.hits,
                if r.angle == 45 { MINT } else { BLUE },
            )
        })
        .collect();
    fig.bars(
        490,
        "CONFIRMATION    /    Seven positions tested on 126 new strikes",
        rows,
        126.,
    );
    fig.note(774,"Each position saw the same shots within its study. One extra pass does not establish a better height.");
    Ok(fig.finish())
}

fn carry(root: &Path) -> Result<String> {
    let flight: Value = load(root, "analytics/flight.json")?;
    let foam: Value = load(root, "motion/foam.json")?;
    let mut fig = Figure::new(
        "How far off is the carry estimate?",
        "Mean absolute error in yards. Shorter bars are better. The two studies use different reference targets.",
        556,
    );
    let mut rows = Vec::new();
    for (label, k) in [
        ("Original flight · recorded spin", "initial"),
        ("Fitted flight · recorded spin", "calibrated"),
        ("Fitted flight · estimated spin", "estimated_spin"),
        ("Fitted flight · median spin", "median_spin"),
    ] {
        let n = flight["pooled"][k]["carry_yd"]["mean_abs"]
            .as_f64()
            .ok_or("missing carry error")?;
        rows.push(Bar::yards(label.into(), n, BLUE));
    }
    let shots = flight["shots"].as_u64().ok_or("missing flight count")?;
    fig.bars(
        133,
        &format!("REGULATION    /    {shots} normalized launches held out by date"),
        rows,
        22.,
    );
    if foam["error_order"][5] != "carry_yd" {
        return Err("expected carry in the sixth foam column".into());
    }
    let mut rows = Vec::new();
    for (shift, suffix, color) in [("0", "", MINT), ("0.15", " · higher rebound", "#ffb868")] {
        for (key, label) in [("plain", "Plain"), ("optical", "With spin")] {
            let test = &foam["tests"][format!("{key}_rebound_shift_{shift}")];
            if test["attempts"] != 4000 {
                return Err("expected 4,000 synthetic deliveries".into());
            }
            let n = test["mae"][5].as_f64().ok_or("missing foam carry error")?;
            rows.push(Bar::yards(format!("{label}{suffix}"), n, color));
        }
    }
    fig.bars(
        337,
        "FOAM TO REGULATION    /    4,000 synthetic deliveries per condition",
        rows,
        22.,
    );
    fig.note(522,"Foam errors cover returned estimates only. Higher rebound adds 0.15 to the assumed restitution coefficient.");
    Ok(fig.finish())
}

#[derive(Deserialize)]
struct Marker {
    passed: u64,
    attempts: u64,
}

// JSON objects normally sort by key in serde_json. The published marking
// comparison uses the study's original ordering, so read the entries directly.
struct Markers(Vec<Bar>);
impl<'de> Deserialize<'de> for Markers {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct Ordered;
        impl<'de> Visitor<'de> for Ordered {
            type Value = Markers;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a map of design names to test counts")
            }
            fn visit_map<A: MapAccess<'de>>(
                self,
                mut map: A,
            ) -> std::result::Result<Markers, A::Error> {
                let mut rows = vec![];
                while let Some((label, marker)) = map.next_entry::<String, Marker>()? {
                    if marker.attempts != 120 || marker.passed > marker.attempts {
                        return Err(serde::de::Error::custom("expected 120 attempts per marker"));
                    }
                    let mut chars = label.chars();
                    let initial = chars
                        .next()
                        .ok_or_else(|| serde::de::Error::custom("empty marker name"))?;
                    let name = format!(
                        "{}{}",
                        initial.to_uppercase(),
                        chars.as_str().to_lowercase()
                    );
                    rows.push(Bar::count(name, marker.passed, marker.attempts, BLUE));
                }
                Ok(Markers(rows))
            }
        }
        d.deserialize_map(Ordered)
    }
}

fn spin(root: &Path) -> Result<String> {
    let mut fig = Figure::new(
        "What makes rotation visible?",
        "Synthetic dots on the same 120 deliveries per design. A pass requires both ±300 rpm and ±5° axis tilt.",
        618,
    );
    let markers: Markers = load(root, "motion/markers.json")?;
    let motion: Value = load(root, "motion/varied.json")?;
    let report = &motion["varied"];
    let strikes = report["strikes"]
        .as_u64()
        .filter(|&n| n > 0)
        .ok_or("missing varied strikes")?;
    fig.bars(
        132,
        "SINGLE WINDOW    /    1080p at 240 fps with simulated tracking error",
        markers.0,
        120.,
    );
    let mut rows = vec![];
    for (label, count) in [
        ("Clubhead speed within 3 mph", &report["club"]["passed"]),
        ("Spin rate and axis", &report["spin"]["passed"]),
        ("All three measures", &report["all_passed"]),
    ] {
        let n = count
            .as_u64()
            .filter(|&n| n <= strikes)
            .ok_or("invalid pass count")?;
        rows.push(Bar::count(label.into(), n, strikes, MINT));
    }
    fig.bars(
        406,
        "FULL FRAMES    /    Separate dotted-ball test with automatic tracking",
        rows,
        strikes as f64,
    );
    fig.note(565,"A missed reading counts as a failure. This comparison uses rendered markings and short exposures.");
    fig.note(
        591,
        "Real marker ink and physical phone footage still need testing.",
    );
    Ok(fig.finish())
}

fn examples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples")
}

pub fn run(args: &[String]) -> Result<()> {
    let root = match args {
        [] => examples(),
        [dir] => PathBuf::from(dir),
        _ => return Err("expected charts [EXAMPLES]".into()),
    };
    let figures = [
        ("placement.svg", placement(&root)?),
        ("carry.svg", carry(&root)?),
        ("spin.svg", spin(&root)?),
    ];
    for (name, svg) in figures {
        fs::write(root.join("analytics").join(name), svg)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn figures_match_archived_results() -> Result<()> {
        let root = examples();
        let tmp = std::env::temp_dir().join(format!("lead-charts-{}", std::process::id()));
        fs::create_dir(&tmp)?;
        for dir in ["motion", "placement", "analytics"] {
            fs::create_dir(tmp.join(dir))?;
        }
        for name in [
            "motion/foam.json",
            "motion/varied.json",
            "motion/markers.json",
            "placement/grid.summary.json",
            "placement/confirm.summary.json",
            "analytics/flight.json",
        ] {
            fs::copy(root.join(name), tmp.join(name))?;
        }
        let args = [tmp.to_str().unwrap().to_owned()];
        run(&args)?;
        for file in ["placement.svg", "carry.svg", "spin.svg"] {
            let path = Path::new("analytics").join(file);
            let svg = fs::read_to_string(tmp.join(&path))?;
            assert_eq!(svg, fs::read_to_string(root.join(&path))?, "{file}");
        }
        fs::write(
            tmp.join("motion/markers.json"),
            r#"{"a":{"attempts":100,"passed":50}}"#,
        )?;
        fs::write(tmp.join("analytics/placement.svg"), "previous")?;
        assert!(run(&args).is_err());
        assert_eq!(
            fs::read_to_string(tmp.join("analytics/placement.svg"))?,
            "previous"
        );
        fs::remove_dir_all(tmp)?;
        Ok(())
    }

    #[test]
    fn labels_cannot_add_markup() {
        assert_eq!(escape("<a>\"&'"), "&lt;a&gt;&quot;&amp;&#x27;");
    }
}
