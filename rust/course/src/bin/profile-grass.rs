//! Compare registered Unity stills to matching no-close-grass controls.
//! Rows are measured downwards from the top of the 1920 × 1080 frame.
use dimple_course::Result;
use std::{fs::File, io::BufReader, path::Path};

const KEYS: [&str; 5] = ["0404", "0413", "0414", "0406", "0420"];
const BAND: usize = 54;
const STEP: usize = 27;
const WIDTH: usize = 1152;
const HEIGHT: usize = 540;

fn read(folder: &str, key: &str) -> Result<Vec<[u8; 3]>> {
    let path = Path::new(folder).join(format!("{key}.png"));
    let mut decoder = png::Decoder::new(BufReader::new(File::open(&path)?));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info()?;
    if reader.info().size() != (1920, 1080) {
        return Err(format!("Expected a 1920x1080 still: {}", path.display()).into());
    }
    let mut data = vec![0; reader.output_buffer_size().ok_or("Oversized frame")?];
    let frame = reader.next_frame(&mut data)?;
    let channels = frame.color_type.samples();
    let mut out = Vec::with_capacity(HEIGHT * WIDTH);
    for line in data.chunks_exact(frame.line_size).take(HEIGHT) {
        for pixel in line[384 * channels..1536 * channels].chunks_exact(channels) {
            out.push(if channels < 3 {
                [pixel[0]; 3]
            } else {
                [pixel[0], pixel[1], pixel[2]]
            });
        }
    }
    Ok(out)
}
fn contrast(row: &[[u8; 3]]) -> f32 {
    let luma = |p: &[u8; 3]| p[0] as f32 * 0.2126 + p[1] as f32 * 0.7152 + p[2] as f32 * 0.0722;
    row.windows(2)
        .map(|p| (luma(&p[1]) - luma(&p[0])).abs() as f64)
        .sum::<f64>() as f32
        / (row.len() - 1) as f32
}
fn profiles(frame: &[[u8; 3]], control: &[[u8; 3]], tol: u8) -> [Vec<f64>; 2] {
    let mut coverage = Vec::with_capacity(HEIGHT);
    let mut detail = Vec::with_capacity(HEIGHT);
    for (a, b) in frame
        .as_chunks::<WIDTH>()
        .0
        .iter()
        .zip(control.as_chunks::<WIDTH>().0)
    {
        let changed = a
            .iter()
            .zip(b)
            .filter(|(p, q)| (0..3).any(|i| p[i].abs_diff(q[i]) > tol))
            .count();
        coverage.push(100. * (changed as f64 / WIDTH as f64));
        detail.push((contrast(a) - contrast(b)) as f64);
    }
    [coverage, detail]
}
fn jumps(profile: &[f64]) -> (Vec<f64>, usize) {
    let mut integral = Vec::with_capacity(profile.len() + 1);
    integral.push(0.);
    for value in profile {
        integral.push(integral.last().unwrap() + value);
    }
    let changes: Vec<_> = integral
        .windows(2 * STEP + 1)
        .map(|s| (s[2 * STEP] - 2. * s[STEP] + s[0]) / STEP as f64)
        .collect();
    let peak = (0..changes.len()).fold(0, |best, i| {
        if changes[i].abs() > changes[best].abs() {
            i
        } else {
            best
        }
    });
    (changes, peak)
}
fn mean(row: &[f64]) -> f64 {
    row.iter().sum::<f64>() / row.len() as f64
}
fn run(args: &[String]) -> Result<Vec<[f64; 2]>> {
    let [previous, revised, control, rest @ ..] = args else {
        return Err("profile-grass PREVIOUS REVISED CONTROL [--new-control PATH] [--keys STEM ...] [--tol 0..254] [--check]".into());
    };
    let mut rest = rest;
    let mut new_control = None;
    let mut keys = KEYS.to_vec();
    let mut tol = 3;
    let mut check = false;
    while let Some((arg, next)) = rest.split_first() {
        rest = next;
        match arg.as_str() {
            "--check" => check = true,
            "--keys" => {
                let count = rest.iter().take_while(|k| !k.starts_with("--")).count();
                if count == 0 {
                    return Err("--keys needs at least one stem".into());
                }
                keys = rest[..count].iter().map(String::as_str).collect();
                rest = &rest[count..];
            }
            "--new-control" | "--tol" => {
                let (value, next) = rest.split_first().ok_or("Missing option argument")?;
                rest = next;
                if arg == "--tol" {
                    tol = value.parse::<u8>()?;
                    if tol == 255 {
                        return Err("--tol must be in 0..254".into());
                    }
                } else {
                    new_control = Some(value.as_str())
                }
            }
            _ => return Err(format!("Unknown option {arg}").into()),
        }
    }
    if check && (keys != KEYS || tol != 3) {
        return Err("--check requires the default poses and tolerance".into());
    }
    let mut failures = Vec::new();
    let mut peaks = Vec::new();
    println!("cover = % of pixels differing by >{tol}/255 in any RGB channel vs control");
    println!("detail = mean horizontal luma contrast above control (8-bit units)");
    println!("x=384..1535, y=0..539. Each column ends at given % of screen height.");
    println!("Peak = largest absolute change from {STEP}px above to {STEP}px below row y.");
    println!("Old y = change at previous peak. Positive values rise toward foreground.");
    let labels = (1..=10)
        .map(|i| format!("{:5}%", 5 * i))
        .collect::<String>();
    println!("view metric version {labels}     peak @ y   old y");
    for key in keys {
        let mut base = read(control, key)?;
        let before = profiles(&read(previous, key)?, &base, tol);
        if let Some(new) = new_control {
            let other = read(new, key)?;
            if check && base != other {
                failures.push(format!("{key} control mismatch"))
            }
            base = other;
        }
        let after = profiles(&read(revised, key)?, &base, tol);
        if check {
            if mean(&after[0][..270]) < mean(&before[0][..270]) + 5. {
                failures.push(format!("{key} no increase in background coverage"))
            }
            if mean(&after[1][HEIGHT - BAND..]) < 0.90 * mean(&before[1][HEIGHT - BAND..]) {
                failures.push(format!("{key} lost foreground detail"))
            }
        }
        for (i, metric) in ["cover", "detail"].iter().enumerate() {
            let mut previous_peak = 0;
            let mut pair = [0.; 2];
            for (j, (version, profile)) in [("old", &before[i]), ("new", &after[i])]
                .into_iter()
                .enumerate()
            {
                let (changes, peak) = jumps(profile);
                if j == 0 {
                    previous_peak = peak;
                }
                pair[j] = changes[peak].abs();
                let values = profile
                    .as_chunks::<BAND>()
                    .0
                    .iter()
                    .map(|v| format!("{:6.1}", mean(v)))
                    .collect::<String>();
                println!(
                    "{key} {metric:6} {version:7} {values} {:+7.2} @{:3} {:+7.2}",
                    changes[peak],
                    peak + STEP,
                    changes[previous_peak]
                );
            }
            if i == 0 {
                peaks.push(pair);
            }
        }
    }
    if check {
        let [previous, revised] = [0, 1].map(|i| {
            let mut sorted: Vec<_> = peaks.iter().map(|p| p[i]).collect();
            sorted.sort_by(f64::total_cmp);
            sorted[2]
        });
        println!("Median peak change in coverage, {previous:.1} to {revised:.1} percentage points");
        if revised > 0.65 * previous {
            failures.push("median background transition is still too abrupt".into())
        }
        if !failures.is_empty() {
            return Err(failures.join(", ").into());
        }
        println!("Matched grass transition checks passed")
    }
    println!("Curved edges are averaged. These measures do not test motion or frame time.");
    Ok(peaks)
}
fn main() -> Result<()> {
    run(&std::env::args().skip(1).collect::<Vec<_>>()).map(|_| ())
}

#[test]
fn known_edge_and_control_threshold() {
    let mut profile = vec![0.; HEIGHT];
    profile[128..].fill(30.);
    let (change, peak) = jumps(&profile);
    assert_eq!((change[peak], peak + STEP), (30., 128));
    let mut row = vec![[3, 3, 3]; WIDTH];
    row[WIDTH / 2..].fill([3, 3, 4]);
    let [coverage, detail] = profiles(&row, &[[0; 3]; WIDTH], 3);
    assert_eq!(coverage, [50.]);
    assert!(detail[0] > 0.);
    for arg in ["255", "-1", "0"] {
        assert!(
            run(&["a", "b", "c", "--check", "--tol", arg].map(String::from))
                .unwrap_err()
                .to_string()
                .contains("tol")
                || arg == "-1"
        );
    }
}
#[test]
#[ignore = "requires original paired Unity stills"]
fn archived_poses() -> Result<()> {
    let root = std::env::var("LEAD_GRASS")?;
    let paths = [
        "reference",
        "latest",
        "control",
        "--new-control",
        "bgControl",
        "--check",
    ]
    .map(|s| {
        if s.starts_with("--") {
            s.to_owned()
        } else {
            format!("{root}/{s}")
        }
    });
    let observed = run(&paths)?;
    for (key, obs) in KEYS.iter().zip(&observed) {
        let want = match *key {
            "0414" => [25.3, 2.5],  // Fescue
            "0413" => [26.7, 11.2], // Deep rough
            "0404" => [21.0, 19.9], // Rough
            "0406" => [21.1, 3.3],  // Bank
            "0420" => [26.4, 13.3], // Slope
            _ => panic!("Unexpected camera {key}"),
        };
        for i in 0..2 {
            assert!((obs[i] - want[i]).abs() < 0.05, "{obs:?} vs {want:?}")
        }
    }
    let mut unchanged = paths.clone();
    unchanged[1] = paths[0].clone();
    assert!(run(&unchanged)
        .unwrap_err()
        .to_string()
        .contains("no increase in background coverage"));
    Ok(())
}
