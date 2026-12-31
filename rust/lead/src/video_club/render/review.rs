//! Match the two studio views at a shared USD key. Header, overlays and
//! histories all use the motion's clock, independent of slow-motion holds.
use super::*;
use crate::venue::{
    media::{Fonts, Frame, Rgb},
    variants::orbit::{measures, phases, unit, Guide},
};
pub(crate) mod draw;
use draw::{dashed, dot, line, plane_fill, segment, Align::*, Labels};
const SIZE: usize = 800;
const HEADER: usize = 112;
const FRAME: [usize; 2] = [2 * SIZE, 1136];
const DARK: Rgb = [13, 22, 31];
const EDGE: Rgb = [42, 60, 75];
const WHITE: Rgb = [243, 248, 254];
const LABEL: Rgb = [179, 198, 213];
const MINT: Rgb = [101, 245, 206];
const BLUE: Rgb = [153, 212, 255];
const GOLD: Rgb = [255, 194, 120];
const METRICS: [(&str, &str, Rgb); 8] = [
    ("Shoulder turn", "shoulders_deg", BLUE),
    ("Pelvis turn", "pelvis_deg", BLUE),
    ("Hip shift", "shift_cm", BLUE),
    ("Spine lean", "spine_deg", WHITE),
    ("Lead elbow", "lead_deg", BLUE),
    ("Trail elbow", "trail_deg", BLUE),
    ("Shaft angle", "shaft_deg", MINT),
    ("Plane offset", "plane_cm", GOLD),
];
const HOLDS: [(usize, &str, usize); 4] = [
    (0, "Address", 45),
    (3, "Top of backswing", 57),
    (6, "Impact", 84),
    (9, "Finish", 60),
];
pub fn playback(keys: &[usize], events: [usize; 10], fps: f64) -> Result<Vec<(usize, usize)>> {
    if keys.is_empty() || keys.windows(2).any(|w| w[0] >= w[1]) || !fps.is_finite() || fps <= 0. {
        return Err("expected increasing capture keys and a positive clock".into());
    }
    if events.windows(2).any(|w| w[0] >= w[1])
        || events.iter().any(|k| !keys.contains(k))
        || keys[0] != events[0]
        || keys.last() != Some(&events[9])
    {
        return Err("capture must include all ten positions".into());
    }
    let radius = (fps * 0.08).round_ties_even().max(1.) as usize;
    let i = keys.binary_search(&events[6]).unwrap();
    if radius > i || radius >= keys.len() - i || keys[i + radius] - keys[i - radius] != 2 * radius {
        return Err("missing full-rate capture near impact".into());
    }
    Ok(keys
        .iter()
        .map(|&k| {
            (
                k,
                HOLDS
                    .iter()
                    .find(|(i, _, _)| events[*i] == k)
                    .map_or(2, |h| h.2),
            )
        })
        .collect())
}
pub fn display(name: &str, v: f64) -> String {
    let val = format!("{:.1}", v.abs());
    let signed = matches!(
        name,
        "shoulders_deg" | "pelvis_deg" | "plane_cm" | "shift_cm"
    );
    let prefix = if val == "0.0" {
        ""
    } else if v < 0. {
        "−"
    } else if signed {
        "+"
    } else {
        ""
    };
    let suffix = if name.ends_with("_cm") { " cm" } else { "°" };
    format!("{prefix}{val}{suffix}")
}
fn plane(g: &Guide) -> [V; 2] {
    let [_, y, z] = g.normal;
    let rise = V::new(0., z, -y);
    let base = V::from_array(g.origin) - rise * g.origin[1] / z;
    [base, base + rise * (2.22 / z)]
}
struct Data {
    capture: Value,
    events: [usize; 10],
    fps: f64,
    joints: Vec<Body>,
    club: Vec<[V; 4]>,
    guide: Guide,
}
impl Data {
    fn load(folder: &Path) -> Result<Self> {
        let capture = read(&folder.join("capture.json"))?;
        let shot = read(&folder.join("shot.json"))?;
        let file = folder.join("animated/Iron.usdc");
        let src = usdcat(&file, Some("/Equipment/Shaft"))?;
        let nodes = prims(&src)?;
        let tool = Club::open(&file)?;
        let n = tool.track.len();
        let events = phases(&read(&folder.join("events.json"))?, n)?;
        let fps = tool.fps;
        if !src.contains("upAxis = \"Y\"")
            || clock(&src, "metersPerUnit")? != 1.
            || fps != number(&shot["fps"])?
            || events[6] != index(&shot["impact"])?
            || events[3] != index(&shot["top"])?
        {
            return Err("study unit or shot clock mismatch".into());
        }
        let (joints, _) = export::read_body(&file)?;
        let end = |suffix: &str, op: fn(f64, f64) -> f64| {
            let p = nodes
                .iter()
                .find(|p| p.path == format!("/Equipment/Shaft/{suffix}"))
                .ok_or("missing shaft mesh")?;
            crate::local::geometry::numbers::<f64>(p.get("points")?)?
                .as_chunks::<3>()
                .0
                .iter()
                .map(|v| v[2])
                .reduce(op)
                .ok_or_else(|| "empty shaft".to_string())
        };
        let butt = end("Butt", f64::max)?;
        let hosel = end("Hosel", f64::min)?;
        let face = tool.grooves.iter().sum::<V>() / tool.grooves.len() as f64;
        let shaft: Vec<_> = tool.track.iter().map(|(_, m)| m.z_axis).collect();
        let head: Vec<_> = tool.track.iter().map(|(p, m)| *p + *m * face).collect();
        let club = tool
            .track
            .iter()
            .enumerate()
            .map(|(i, &(p, _))| [p + shaft[i] * butt, p, p + shaft[i] * hosel, head[i]])
            .collect();
        let guide = measures(&joints, &shaft, &head, events[0], events[6])?;
        Ok(Self {
            capture,
            events,
            fps,
            joints,
            club,
            guide,
        })
    }
    fn reference(&self, f: &mut Frame, mode: &str) -> Result<()> {
        if mode == "front" {
            return Ok(());
        }
        let view = &self.capture["views"][mode];
        let uv = |p| stage::project(p, view, SIZE as f64);
        let [base, top] = plane(&self.guide);
        if mode == "angle" {
            let d = V::X * 1.40;
            let points = [uv(base - d)?, uv(top - d)?, uv(top + d)?, uv(base + d)?];
            plane_fill(f, points);
            for i in -4..=4 {
                let v = d * (i as f64 * 0.2);
                line(f, &[uv(base + v)?, uv(top + v)?], 1., GOLD, 0.145);
            }
            for i in 1..8 {
                let mid = base.lerp(top, i as f64 / 8.);
                line(f, &[uv(mid - d)?, uv(mid + d)?], 1., GOLD, 0.145);
            }
            line(
                f,
                &[points[0], points[1], points[2], points[3], points[0]],
                1.5,
                GOLD,
                0.67,
            )
        } else {
            line(f, &[uv(base)?, uv(top)?], 2., GOLD, 0.92);
            line(f, &[uv(base)?, uv(base - V::Z * 0.49)?], 1.5, GOLD, 0.91);
            let arc = (0..54)
                .map(|i| {
                    let (s, c) = (self.guide.angle.to_radians() * i as f64 / 53.).sin_cos();
                    uv(base + V::new(0., s, -c) * 0.22)
                })
                .collect::<Result<Vec<_>>>()?;
            line(f, &arc, 1.5, GOLD, 1.)
        }
        Ok(())
    }
    fn graphics(&self, f: &mut Frame, mode: &str, key: usize) -> Result<()> {
        self.reference(f, mode)?;
        let view = &self.capture["views"][mode];
        let uv = |p| stage::project(p, view, SIZE as f64);
        let start = self.events[0];
        let j = self.joints[key]
            .into_iter()
            .map(uv)
            .collect::<Result<Vec<_>>>()?;
        let trace = self.club[start..=key]
            .iter()
            .map(|c| uv(c[3]))
            .collect::<Result<Vec<_>>>()?;
        let head = *trace.last().ok_or("empty head path")?;
        let count = (0.05 * self.fps).round_ties_even().max(2.) as usize;
        segment(f, &trace, 2.4, MINT, 0.86);
        line(
            f,
            &trace[trace.len().saturating_sub(count)..],
            3.,
            [203, 255, 238],
            1.,
        );
        if mode != "front" {
            let offset = self.guide.series["plane_cm"][key] * 0.01;
            let foot = uv(self.club[key][3] - offset * V::from_array(self.guide.normal))?;
            if foot.distance(head) > 13. {
                dashed(f, [head, foot], 1.5, GOLD, 4., 3.);
                dot(f, foot, 3., DARK);
                dot(f, foot, 2., GOLD)
            }
        }
        let shoulder = |i: usize| (self.joints[i][6] + self.joints[i][10]) * 0.5;
        let hip = self.joints[start][0];
        let axis = unit(shoulder(start) - hip)?;
        let fixed = [uv(hip - axis * 0.23)?, uv(hip + axis * 0.98)?];
        dashed(f, fixed, 4., [10, 27, 46], 7., 5.);
        dashed(f, fixed, 2., WHITE, 7., 5.);
        for i in [17, 13, 10, 6] {
            segment(f, &j[i..i + 3], 1.9, BLUE, 0.91)
        }
        for [a, b] in [[6, 10], [13, 17]] {
            segment(f, &[j[a], j[b]], 3.7, BLUE, 1.)
        }
        segment(f, &[j[0], uv(shoulder(key))?], 2.5, WHITE, 1.);
        for i in [4, 6, 7, 8, 10, 11, 12, 13, 14, 15, 17, 18, 19, 0] {
            dot(f, j[i], 4.2, DARK);
            dot(f, j[i], 3.2, if i == 0 || i == 4 { WHITE } else { BLUE })
        }
        let club = self.club[key]
            .into_iter()
            .map(uv)
            .collect::<Result<Vec<_>>>()?;
        segment(f, &club, 2.4, [205, 253, 243], 1.);
        for &p in &club[..3] {
            dot(f, p, 3., DARK);
            dot(f, p, 2., MINT)
        }
        dot(f, head, 9., MINT);
        dot(f, head, 7., [10, 42, 45]);
        dot(f, head, 4., MINT);
        Ok(())
    }
    fn header(&self, f: &mut Frame, labels: &Labels, k: usize) {
        let idx = self.events.partition_point(|&v| v <= k).saturating_sub(1);
        let fraction = if idx < 9 {
            (k - self.events[idx]) as f64 / (self.events[idx + 1] - self.events[idx]) as f64
        } else {
            0.
        };
        let intervals = [
            "Takeaway",
            "Backswing",
            "Backswing",
            "Transition",
            "Downswing",
            "Delivery",
            "Release",
            "Follow-through",
            "Follow-through",
        ];
        let phase = HOLDS
            .iter()
            .find(|(i, _, _)| self.events[*i] == k)
            .map_or(intervals[idx.min(8)], |h| h.1);
        labels.write(
            f,
            (34, 30),
            "DIMPLE    /    7-IRON    /    RIGHT-HANDED",
            (17, true, MINT),
            Left,
        );
        labels.write(f, (32, 72), phase, (40, true, WHITE), Left);
        labels.write(f, (1565, 30), "TIME FROM IMPACT", (17, true, LABEL), Right);
        let ms = ((k as f64 - self.events[6] as f64) * 1000. / self.fps).round_ties_even() as i64;
        let sign = match ms.signum() {
            -1 => "−",
            1 => "+",
            _ => "",
        };
        labels.write(
            f,
            (1566, 72),
            &format!("{sign}{} ms", ms.abs()),
            (38, true, WHITE),
            Right,
        );
        let pos = 529. + 72. * (idx as f64 + fraction);
        f.rect(529, 69, 648, 3, EDGE);
        f.rect(529, 69, (pos - 529.) as usize, 3, MINT);
        for i in 0..10 {
            let x = 529 + i * 72;
            let color = if i <= idx { MINT } else { LABEL };
            labels.write(
                f,
                (x, 35),
                &format!("P{}", i + 1),
                (18, i == idx, color),
                Center,
            );
            dot(
                f,
                P::new(x as f64, 70.),
                5.,
                if i <= idx { MINT } else { [86, 111, 130] },
            )
        }
        for (r, c) in [(10., MINT), (8., DARK), (5., MINT)] {
            dot(f, P::new(pos, 70.), r, c)
        }
    }
    fn footer(&self, f: &mut Frame, labels: &Labels, k: usize) {
        let legend = [
            (37, "Clubhead path", MINT),
            (326, "Body joints", BLUE),
            (587, "Spine", WHITE),
            (797, "Setup axis", WHITE),
            (
                1065,
                &format!("Impact plane   {:.1}°", self.guide.angle),
                GOLD,
            ),
        ];
        for (i, (x, title, c)) in legend.into_iter().enumerate() {
            let ends = [P::new(x as f64, 944.), P::new((x + 39) as f64, 944.)];
            if i == 3 {
                dashed(f, ends, 2., c, 6., 5.)
            } else {
                line(f, &ends, 3., c, 1.)
            }
            if i < 2 {
                dot(f, P::new((x + 20) as f64, 944.), 6., c)
            }
            labels.write(f, (x + 53, 944), title, (21, false, WHITE), Left);
        }
        labels.write(f, (1565, 944), "3D MODEL", (16, true, LABEL), Right);
        f.rect(32, 977, 1536, 1, EDGE);
        for (i, (title, name, color)) in METRICS.into_iter().enumerate() {
            let x = 100 + i * 200;
            if i > 0 {
                f.rect(x - 100, 999, 1, 109, EDGE)
            }
            let v = &self.guide.series[name];
            labels.write(f, (x, 1009), title, (21, false, LABEL), Center);
            labels.write(
                f,
                (x, 1052),
                &display(name, v[k]),
                (34, true, color),
                Center,
            );
            let lo = v.iter().copied().fold(f64::INFINITY, f64::min);
            let hi = v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            let path = v
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    P::new(
                        x as f64 - 70. + 140. * i as f64 / (v.len() - 1) as f64,
                        1108.5 - 24. * (s - lo) / (hi - lo).max(0.01),
                    )
                })
                .collect::<Vec<_>>();
            line(f, &path, 1.5, color, 0.35);
            line(f, &path[..=k], 1.5, color, 0.79);
            dot(f, path[k], 4., color)
        }
    }
    fn compose(&self, root: &Path, views: [&str; 2], key: usize, labels: &Labels) -> Result<Frame> {
        let mut frame = Frame::blank(FRAME, DARK);
        self.header(&mut frame, labels, key);
        self.footer(&mut frame, labels, key);
        for (i, name) in views.into_iter().enumerate() {
            let mut image = Frame::read(&root.join(format!("{name}/{key:04}.png")))?;
            if image.width != image.height {
                return Err("expected square RTX plates".into());
            }
            if image.width != SIZE {
                image = image.resize([SIZE, SIZE])
            }
            self.graphics(&mut image, name, key)?;
            let title = match name {
                "front" => "Face on",
                "line" => "Down the line",
                "angle" => "Three-quarter",
                _ => return Err("invalid studio camera".into()),
            };
            labels.write(&mut image, (30, 33), title, (23, true, WHITE), Left);
            if name == "line" {
                let base = stage::project(
                    plane(&self.guide)[0],
                    &self.capture["views"][name],
                    SIZE as f64,
                )?;
                labels.write(
                    &mut image,
                    ((base.x - 75.) as usize, (base.y + 27.) as usize),
                    &format!("{:.1}°", self.guide.angle),
                    (22, true, GOLD),
                    Center,
                );
            }
            frame.paste(&image, SIZE * i, HEADER);
        }
        frame.rect(SIZE - 2, HEADER, 3, SIZE, DARK);
        Ok(frame)
    }
    fn render(
        &self,
        root: &Path,
        out: &Path,
        views: [&str; 2],
        still: Option<usize>,
    ) -> Result<()> {
        let cameras = &self.capture["views"];
        if views[0] == views[1]
            || views
                .iter()
                .any(|&v| !matches!(v, "front" | "line" | "angle") || cameras[v].is_null())
        {
            return Err("choose two distinct captured views".into());
        }
        let report = root.join("complete.json");
        if report.is_file() {
            let report = read(&report)?;
            if number(&report["fps"])? != self.fps
                || views.iter().any(|&v| report["views"][v] != cameras[v])
            {
                return Err("camera or timebase mismatch".into());
            }
        }
        let labels = Labels(Fonts::load().ok());
        let keys: Vec<usize> = parse(&self.capture["keys"])?;
        let ext = out.extension().and_then(|s| s.to_str()).unwrap_or("");
        let protected = out.canonicalize().ok();
        if let Some(k) = still {
            if !keys.contains(&k)
                || k < self.events[0]
                || k > self.events[9]
                || !ext.eq_ignore_ascii_case("png")
            {
                return Err("use a captured USD key and PNG path".into());
            }
            if let Some(dest) = protected {
                for mode in ["line", "front", "angle"] {
                    if root
                        .join(format!("{mode}/{k:04}.png"))
                        .canonicalize()
                        .is_ok_and(|p| p == dest)
                    {
                        return Err("keep the analysis separate from the source frame".into());
                    }
                }
            }
            let frame = self.compose(root, views, k, &labels)?;
            return pair::png(out, &frame);
        }
        if !ext.eq_ignore_ascii_case("mp4") || out.exists() {
            return Err("use a fresh MP4 output path".into());
        }
        let plan = playback(&keys, self.events, self.fps)?;
        for (k, _) in &plan {
            for view in views {
                if !root.join(format!("{view}/{k:04}.png")).is_file() {
                    return Err(format!("missing {view} plate at {k}"));
                }
            }
        }
        film::pipe(
            out,
            &[
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgb24",
                "-s",
                "1600x1136",
                "-r",
                "60",
                "-i",
                "pipe:0",
            ],
            |sink| {
                for (key, repeats) in plan {
                    let frame = self.compose(root, views, key, &labels)?;
                    for _ in 0..repeats {
                        sink.write_all(frame.pixels.as_flattened()).map_err(error)?
                    }
                }
                Ok(())
            },
        )
    }
}
pub fn run(args: &[String]) -> Result<()> {
    let [study, source, out, param @ ..] = args else {
        return Err("swing-review STUDY CAPTURES OUTPUT [--views front line] [--still KEY]".into());
    };
    let mut tail = param;
    let mut views = None;
    let mut still = None;
    while !tail.is_empty() {
        match tail {
            [opt, a, b, rest @ ..] if opt == "--views" && views.is_none() => {
                views = Some([a.as_str(), b.as_str()]);
                tail = rest
            }
            [opt, k, rest @ ..] if opt == "--still" && still.is_none() => {
                still = Some(k.parse().map_err(error)?);
                tail = rest
            }
            _ => return Err("invalid or duplicate swing-review option".into()),
        }
    }
    Data::load(Path::new(study))?.render(
        Path::new(source),
        Path::new(out),
        views.unwrap_or(["front", "line"]),
        still,
    )
}

#[cfg(test)]
mod tests;
