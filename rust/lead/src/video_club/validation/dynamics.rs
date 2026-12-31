//! Review discontinuities in parent-relative rotations and world-space
//! trajectories. Never measure a step or reversal across clip boundaries.
use super::*;
use std::{array::from_fn, fmt::Write};
mod io;
use io::load;
const METRICS: [&str; 7] = [
    "joint",
    "equipment",
    "shaft",
    "roll",
    "left",
    "right",
    "face",
];
const FLAGS: [&str; 10] = [
    "joint60",
    "equipment75",
    "shaft60",
    "roll40",
    "joint_flip",
    "equipment_flip",
    "shaft_flip",
    "roll_flip",
    "wrist_flip",
    "face_flip",
];
#[derive(Clone)]
struct Frame {
    id: String,
    key: usize,
    top: usize,
    hit: usize,
    fps: f64,
    joints: World,
    club: M,
    pos: [V; 3],
}
impl Frame {
    fn tag(&self) -> String {
        format!("{}/{}", self.id, self.key)
    }
    fn away(&self) -> bool {
        self.key.abs_diff(self.hit) as f64 > (0.1 * self.fps).round_ties_even()
    }
}
#[derive(Default, Clone)]
struct Step {
    values: [f64; 7],
    flags: [bool; 10],
    joint: [f64; 21],
    flip: [bool; 21],
    twist: f64,
}
#[derive(Default)]
struct Delta {
    joint: Body,
    club: V,
    pos: [V; 3],
}
fn rotation(a: M, b: M) -> V {
    rotvec(a * b.transpose()) * (180. / std::f64::consts::PI)
}
fn angle(a: V, b: V) -> f64 {
    a.cross(b).length().atan2(a.dot(b)).to_degrees()
}
fn reverse(a: V, b: V, t: f64) -> bool {
    angle(a, b) >= 120. && a.length().min(b.length()) >= t
}
fn stats(rows: &[Frame]) -> Result<Vec<Step>> {
    let n = rows.len();
    let mut out = vec![Step::default(); n];
    let mut previous = Delta::default();
    for (i, row) in rows.iter().enumerate() {
        if row.key == 0 {
            continue;
        }
        if i == 0 || rows[i - 1].key + 1 != row.key || rows[i - 1].id != row.id {
            return Err("discontinuous motion archive".into());
        }
        let old = &rows[i - 1];
        let q = Q::from_mat3(&(old.club.transpose() * row.club));
        if q.z.hypot(q.w) <= 1e-7 {
            return Err("antipodal shaft axes".into());
        }
        let twist = ((2. * q.z.atan2(q.w)).to_degrees() + 180.).rem_euclid(360.) - 180.;
        let delta = Delta {
            joint: from_fn(|j| rotation(row.joints[j], old.joints[j])),
            club: rotation(row.club, old.club),
            pos: from_fn(|j| (row.pos[j] - old.pos[j]) * 1000.),
        };
        let joint = delta.joint.map(V::length);
        let peak = joint.iter().copied().fold(0., f64::max);
        let shaft = angle(old.club.z_axis, row.club.z_axis);
        let [left, right, face] = delta.pos.map(V::length);
        let equipment = delta.club.length();
        let values = [peak, equipment, shaft, twist.abs(), left, right, face];
        out[i].values = values;
        out[i].flags[..4].copy_from_slice(&[
            peak >= 60.,
            equipment >= 75.,
            shaft >= 60.,
            twist.abs() >= 40.,
        ]);
        out[i].joint = joint;
        out[i].twist = twist;
        if old.key > 0 {
            let prev = &mut out[i - 1];
            let [a, b, c] = [&rows[i - 2], old, row].map(|p| -p.club.z_axis);
            let inward = a.dot(b) * b - a;
            let outward = c - b.dot(c) * b;
            prev.flip = from_fn(|j| reverse(previous.joint[j], delta.joint[j], 15.));
            prev.flags[4..].copy_from_slice(&[
                prev.flip.contains(&true),
                reverse(previous.club, delta.club, 15.),
                angle(inward, outward) >= 120. && prev.values[2].min(shaft) >= 15.,
                prev.twist * twist < 0. && prev.twist.abs().min(twist.abs()) >= 15.,
                (0..2).any(|j| reverse(previous.pos[j], delta.pos[j], 40.)),
                reverse(previous.pos[2], delta.pos[2], 120.),
            ]);
        }
        previous = delta;
    }
    Ok(out)
}

fn describe(rows: &[Frame], steps: &[Step]) -> Result<String> {
    let n = rows.len();
    let selected = |test: &dyn Fn(usize) -> bool| (0..n).filter(|&i| test(i)).collect::<Vec<_>>();
    let clips = |v: &[usize]| {
        v.iter()
            .map(|&i| &rows[i].id)
            .collect::<BTreeSet<_>>()
            .len()
    };
    let count = |v: &[usize]| format!("{}/{}", clips(v), v.len());
    let adjacent = selected(&|i| rows[i].key > 0);
    let mut report=format!("OpenUSD motion screen | {} clips, {n} keys, {} adjacent steps\n\nStep size              p50     p95     p99      max  ID/key           away max  ID/key\n",clips(&adjacent),adjacent.len());
    for (j, name) in METRICS.iter().enumerate() {
        let value = |i: usize| steps[i].values[j];
        let best = |away: bool| {
            adjacent
                .iter()
                .copied()
                .filter(|&i| !away || rows[i].away())
                .min_by(|&a, &b| value(b).total_cmp(&value(a)))
        };
        let i = best(false).ok_or("empty motion")?;
        let away = best(true).map_or_else(
            || "      n/a".into(),
            |k| format!("{:9.1}  {}", value(k), rows[k].tag()),
        );
        let pct = |p| percentile(adjacent.iter().copied().map(value).collect(), p);
        writeln!(
            report,
            "{name:20}{:6.1}{:8.1}{:8.1}{:9.1}  {:15}{away}",
            pct(0.50)?,
            pct(0.95)?,
            pct(0.99)?,
            value(i),
            rows[i].tag()
        )
        .unwrap();
    }
    report +=
        "\nReview signals        all clips/keys    away clips/keys    examples away (ID/key)\n";
    for (j, name) in FLAGS.into_iter().chain(["any"]).enumerate() {
        let all = selected(&|i| {
            if j == 10 {
                steps[i].flags.contains(&true)
            } else {
                steps[i].flags[j]
            }
        });
        let away: Vec<_> = all.iter().copied().filter(|&i| rows[i].away()).collect();
        let examples = away
            .iter()
            .take(4)
            .map(|&i| rows[i].tag())
            .collect::<Vec<_>>()
            .join(" ");
        writeln!(
            report,
            "{name:22}{:18}{:19}{examples}",
            count(&all),
            count(&away)
        )
        .unwrap();
    }
    report += "\nJoint                  >=60           reversal        largest step\n";
    for (j, name) in NAMES.iter().enumerate() {
        let high = selected(&|i| steps[i].joint[j] >= 60.);
        let rev = selected(&|i| steps[i].flip[j]);
        if high.is_empty() && rev.is_empty() {
            continue;
        }
        let i = (0..n)
            .min_by(|&a, &b| steps[b].joint[j].total_cmp(&steps[a].joint[j]))
            .unwrap();
        writeln!(
            report,
            "{name:22}{:15}{:14}{:6.1}  {}",
            count(&high),
            count(&rev),
            steps[i].joint[j],
            rows[i].tag()
        )
        .unwrap();
    }
    report += "\nReversal context\nChannel                at top    near strike    other keys\n";
    for (j, name) in FLAGS.iter().enumerate().skip(4) {
        let mut counts = [0; 3];
        for (i, r) in rows.iter().enumerate() {
            if steps[i].flags[j] {
                counts[if r.key == r.top {
                    0
                } else if !r.away() {
                    1
                } else {
                    2
                }] += 1;
            }
        }
        writeln!(
            report,
            "{name:22}{:7}{:15}{:14}",
            counts[0], counts[1], counts[2]
        )
        .unwrap();
    }
    let flips = selected(&|i| steps[i].flags[7]);
    if !flips.is_empty() {
        report += "\nOpposing roll steps in degrees (ID/key, strike offset, in and out)\n";
        for i in flips.into_iter().take(12) {
            writeln!(
                report,
                "{:12} {:+3}   {:+7.1}   {:+7.1}",
                rows[i].tag(),
                rows[i].key as i64 - rows[i].hit as i64,
                steps[i].twist,
                steps[i + 1].twist
            )
            .unwrap();
        }
    }
    Ok(report)
}

fn compare(rows: &[Frame], s: &[Step], path: &Path) -> Result<String> {
    let old = if path.is_dir() {
        load(path)?
    } else {
        io::archive(path)?
    };
    if old.len() != rows.len()
        || rows.iter().zip(&old).any(|(a, b)| {
            a.id != b.id || a.key != b.key || a.hit != b.hit || a.top != b.top || a.fps != b.fps
        })
    {
        return Err("comparison mismatch in IDs or source clock".into());
    }
    let b = stats(&old)?;
    let mut text="\nCompared with previous solution at matched IDs and keys\nStep or reversal      previous  current     added  resolved  added away\n".to_owned();
    let mut examples = String::new();
    for (j, name) in FLAGS.iter().enumerate() {
        let mut counts = [0; 5];
        let mut tags = vec![];
        for (i, r) in rows.iter().enumerate() {
            let (x, y) = (b[i].flags[j], s[i].flags[j]);
            for (c, test) in counts
                .iter_mut()
                .zip([x, y, !x && y, x && !y, !x && y && r.away()])
            {
                *c += usize::from(test);
            }
            if !x && y && r.away() && tags.len() < 10 {
                tags.push(r.tag());
            }
        }
        writeln!(
            text,
            "{name:22}{:8}{:9}{:10}{:10}{:12}",
            counts[0], counts[1], counts[2], counts[3], counts[4]
        )
        .unwrap();
        if !tags.is_empty() {
            writeln!(examples, "{name:22}{}", tags.join(" ")).unwrap();
        }
    }
    text += "\nChange in pose      >0.01   p95 changed     worst   strike max    ID/key\n";
    let diffs: Vec<_> = rows
        .iter()
        .zip(&old)
        .map(|(a, b)| {
            let joint = a
                .joints
                .iter()
                .zip(b.joints)
                .map(|(&x, y)| rotation(x, y).length())
                .fold(0., f64::max);
            let [left, right, face] = from_fn(|j| a.pos[j].distance(b.pos[j]) * 1000.);
            [
                joint,
                rotation(a.club, b.club).length(),
                angle(a.club.z_axis, b.club.z_axis),
                left,
                right,
                face,
            ]
        })
        .collect();
    for (j, name) in ["joint", "equipment", "shaft", "left", "right", "face"]
        .iter()
        .enumerate()
    {
        let changed: Vec<_> = diffs.iter().map(|v| v[j]).filter(|&v| v > 0.01).collect();
        let i = (0..diffs.len())
            .min_by(|&a, &b| diffs[b][j].total_cmp(&diffs[a][j]))
            .ok_or("empty study")?;
        let strike = rows
            .iter()
            .zip(&diffs)
            .filter(|(r, _)| r.key == r.hit)
            .map(|(_, d)| d[j])
            .fold(0., f64::max);
        let count = changed.len();
        let p95 = if count > 0 {
            percentile(changed, 0.95)?
        } else {
            0.
        };
        writeln!(
            text,
            "{name:18}{count:7}{p95:14.3}{:10.3}{strike:13.3}    {}",
            diffs[i][j],
            rows[i].tag()
        )
        .unwrap();
    }
    writeln!(
        text,
        "\nNew review flags away from strike, up to ten examples per category\n{examples}"
    )
    .unwrap();
    Ok(text)
}

const NOTES: &str = "
Rotation steps use degrees. Wrist and groove-centre displacement use millimetres.
The largest parent-relative step among 21 joints defines the joint score.
Equipment tracks the club's world rotation. Shaft measures a direction change.
Roll isolates twist about local +Z after the shortest shaft turn. Steps belong
to the ending key. Reversals belong to the centre key. Away excludes the 0.10 s
either side of indexed strike, rounded to the nearest whole key.

A flip requires a turn of at least 120 degrees between consecutive steps, with
both steps at least 15 degrees, 40 mm for either wrist or 120 mm for the face.
Shaft reversals use great-circle tangents and roll reversals use signed twist.
A release or direction change can cross these thresholds. They are review flags
and do not establish contact, tracking accuracy or smooth playback between keys.
";
pub fn run(args: &[String]) -> Result<()> {
    let opts = flags(args, &["--folder", "--name", "--out", "--compare"])?;
    let folder = Path::new(opts.get("--folder").ok_or("missing --folder")?);
    let dest = Path::new(opts.get("--out").ok_or("missing --out")?);
    let name = opts.get("--name").copied().unwrap_or("rotation");
    if name == "validation"
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        || !name.chars().any(|c| c.is_ascii_alphanumeric())
    {
        return Err("invalid name".into());
    }
    let stem = dest.join(name);
    if stem.with_extension("npz").exists() {
        return Err("choose a new name to preserve the baseline".into());
    }
    let rows = load(folder)?;
    let steps = stats(&rows)?;
    let mut report = describe(&rows, &steps)?;
    if let Some(path) = opts.get("--compare") {
        report += &compare(&rows, &steps, Path::new(path))?;
    }
    report += NOTES;
    fs::create_dir_all(dest).map_err(error)?;
    io::save(&stem, &rows, &steps)?;
    fs::write(stem.with_extension("txt"), &report).map_err(error)?;
    print!("{report}");
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Vec<Frame> {
        let mut rows = vec![];
        for id in ["A", "B"] {
            for key in 0..3 {
                let club = M::from_rotation_y([0_f64, 80., 0.][key].to_radians())
                    * M::from_rotation_z([0_f64, 45., 20.][key].to_radians());
                let mut joints = [M::IDENTITY; 21];
                joints[8] = club;
                rows.push(Frame {
                    id: id.into(),
                    key,
                    top: 1,
                    hit: 2,
                    fps: 30.,
                    joints,
                    club,
                    pos: if key == 1 {
                        [0.03, 0.06, 0.14].map(|x| x * V::X)
                    } else {
                        [V::ZERO; 3]
                    },
                });
            }
        }
        rows
    }
    #[test]
    fn isolate_roll_and_mask_clip_boundaries() -> Result<()> {
        let rows = fixture();
        let s = stats(&rows)?;
        for (i, v) in s.iter().enumerate() {
            assert!((v.twist - [0., 45., -25.][i % 3]).abs() < 1e-8);
            assert!((v.values[2] - [0., 80., 80.][i % 3]).abs() < 1e-8);
            for flag in [6, 7, 8, 9] {
                assert_eq!(v.flags[flag], i % 3 == 1);
            }
        }
        assert!(describe(&rows, &s)?.contains("4 adjacent steps"));
        Ok(())
    }
    #[test]
    fn matched_comparison_requires_identical_clocks() -> Result<()> {
        let mut rows = fixture();
        let s = stats(&rows)?;
        let tmp = tempfile::tempdir().map_err(error)?;
        let stem = tmp.path().join("prior");
        io::save(&stem, &rows, &s)?;
        let file = stem.with_extension("npz");
        assert!(compare(&rows, &s, &file)?.contains("Compared with previous"));
        rows[1].key = 7;
        assert!(compare(&rows, &s, &file)
            .unwrap_err()
            .contains("comparison mismatch"));
        Ok(())
    }
    #[test]
    #[ignore = "requires the private club motion archive"]
    fn archived_reversal_flags() -> Result<()> {
        let (root, _) = rig::pose::archive()?;
        let folder = root.parent().unwrap().join("video-clubs-20261218/checks");
        let rows = io::archive(&folder.join("dynamics.npz"))?;
        let expected = read_csv(&folder.join("dynamics.csv"))?;
        let steps = stats(&rows)?;
        assert_eq!(expected.len(), 9823);
        assert_eq!(expected.len(), rows.len());
        for (i, v) in expected.iter().enumerate() {
            let flags: Vec<_> = FLAGS
                .iter()
                .enumerate()
                .filter_map(|(k, &name)| steps[i].flags[k].then_some(name))
                .collect();
            assert_eq!(v["flags"], flags.join(" "), "{}", rows[i].tag());
            assert!((number(&v["signed_roll_deg"])? - steps[i].twist).abs() < 0.000051);
        }
        eprintln!(
            "{} authored keys, {} adjacent steps, all archived review flags matched",
            rows.len(),
            rows.iter().filter(|v| v.key > 0).count()
        );
        Ok(())
    }
}
