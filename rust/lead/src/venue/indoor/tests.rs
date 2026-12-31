use super::*;
use motion::Frame;
const ORANGE: [u8; 3] = [230, 76, 31];
const WHITE: [u8; 3] = [235; 3];
fn dot(frame: &mut Frame, pos: [i32; 2], r: [i32; 2], color: &[u8]) {
    let [x, y] = pos;
    let [a, b] = r;
    for j in (y - b).max(0)..=(y + b).min(frame.height as i32 - 1) {
        for i in (x - a).max(0)..=(x + a).min(frame.width as i32 - 1) {
            if (i - x).pow(2) * b * b + (j - y).pow(2) * a * a <= a * a * b * b {
                let start = (j as usize * frame.width + i as usize) * color.len();
                frame.bytes[start..start + color.len()].copy_from_slice(color)
            }
        }
    }
}
fn clip(rgb: bool, d: [i32; 2], radius: [i32; 2], offset: i32) -> Vec<Frame> {
    let (w, h, n) = if rgb { (220, 220, 3) } else { (270, 200, 1) };
    let (x, y) = if rgb { (100, 196) } else { (74, 170) };
    (0..22)
        .map(|i| {
            let mut f = Frame {
                width: w,
                height: h,
                bytes: vec![if rgb { 105 } else { 89 }; w * h * n],
            };
            let spare = if rgb { [167, 171] } else { [222, 148] };
            dot(&mut f, spare, [5, 5], &WHITE[..n]);
            let color = if rgb { &ORANGE[..] } else { &WHITE[..1] };
            if i < 8 {
                dot(&mut f, [x, y], [if rgb { 7 } else { 5 }; 2], color)
            } else if i < 15 && d != [0, 0] {
                dot(
                    &mut f,
                    [x + offset + d[0] * (i - 7), y + d[1] * (i - 7)],
                    radius,
                    color,
                )
            }
            f
        })
        .collect()
}
fn check(frames: Vec<Frame>, view: &str, rgb: bool, slow: bool) -> Result<Value> {
    let points = if rgb {
        json!({"a":[100,196],"same":[100,196],"near":[102,194],"spare":[167,171],"unknown":null})
    } else {
        json!({"a":[74,170],"same":[74,170],"near":[76,168],"spare":[222,148],"unknown":null})
    };
    let r = motion::track(frames.into_iter().map(Ok), view, &points, rgb, slow)?;
    assert_eq!(r["a"], r["same"]);
    assert_eq!(r["unknown"]["reason"], "no_address");
    assert!(r["spare"]["frame"].is_null());
    Ok(r["a"].clone())
}
#[test]
fn observed_centres_and_skipped_frames() -> Result<()> {
    for (v, d, r, rgb) in [
        ("behind", [-4, -20], [4, 5], false),
        ("trail", [6, -21], [5, 7], false),
        ("lead", [25, -9], [10, 5], false),
        ("lead", [25, -4], [10, 5], false),
        ("trail", [4, -24], [5, 10], true),
    ] {
        let frames = clip(rgb, d, r, 0);
        let hit = check(frames[2..].to_vec(), v, rgb, false)?;
        assert_eq!(hit["frame"], 6);
        for q in list(&hit["path"])? {
            let i = q[0].as_i64().unwrap() - 5;
            let (x, y) = if rgb { (100, 196) } else { (74, 170) };
            assert!(
                (num(&q[1])? - (x + i * d[0] as i64) as f64).abs() <= 2.
                    && (num(&q[2])? - (y + i * d[1] as i64) as f64).abs() <= 2.
            )
        }
    }
    for rgb in [true, false] {
        let mut frames = clip(rgb, [3, -18], [5, 5], 0);
        frames[10].bytes.fill(101);
        let r = check(frames.clone(), "trail", rgb, false)?;
        let ticks = list(&r["path"])?
            .iter()
            .map(|p| p[0].as_i64().unwrap())
            .collect::<Vec<_>>();
        assert!(ticks.contains(&9) && !ticks.contains(&10) && ticks.contains(&11));
        for f in &mut frames[11..] {
            f.bytes.fill(105)
        }
        assert!(check(frames, "trail", rgb, false)?["frame"].is_null());
    }
    Ok(())
}
#[test]
fn unsupported_motion_abstains() -> Result<()> {
    for rgb in [false, true] {
        for (d, r, off) in [
            ([0, 0], [5, 5], 0),
            ([5, -19], [10, 2], 0),
            ([13, 0], [5, 5], 0),
            ([0, -3], [5, 5], 0),
            ([0, -19], [5, 5], 25),
        ] {
            let out = check(clip(rgb, d, r, off), "trail", rgb, false)?;
            assert!(out["frame"].is_null(), "{out}")
        }
        let mut covered = clip(rgb, [5, -20], [5, 5], 0);
        let rest = covered[0].clone();
        covered[12..].fill(rest);
        assert_eq!(
            check(covered, "trail", rgb, false)?["reason"],
            "no_sustained_loss"
        );
    }
    let mut flashes = clip(false, [0, 0], [5, 5], 0);
    for (i, p) in [[74, 150], [74, 128], [58, 101], [112, 83], [100, 66]]
        .into_iter()
        .enumerate()
    {
        dot(&mut flashes[i + 8], p, [5, 5], &[232])
    }
    assert!(check(flashes, "trail", false, false)?["frame"].is_null());
    Ok(())
}
#[test]
fn low_contrast_orange_and_overlapping_slow_discs() -> Result<()> {
    let film = clip(true, [1, -4], [6, 6], 0);
    let r = check(film, "trail", true, true)?;
    assert_eq!(r["frame"], 8);
    assert_eq!(r["reason"], "compact_orange_path");
    for q in list(&r["path"])? {
        let i = num(&q[0])? - 7.;
        assert_eq!(num(&q[1])?, 100. + i);
        assert_eq!(num(&q[2])?, 196. - 4. * i)
    }
    let mut film = clip(true, [4, -24], [5, 10], 0);
    for f in &mut film[8..] {
        for p in f.bytes.as_chunks_mut::<3>().0 {
            if *p == ORANGE {
                *p = [145, 90, 80]
            }
        }
        dot(f, [100, 196], [8, 8], &WHITE)
    }
    assert_eq!(check(film, "trail", true, false)?["frame"], 8);
    Ok(())
}
#[test]
fn invalid_inputs_and_short_context() -> Result<()> {
    assert!(motion::track([], "above", &json!({}), false, false).is_err());
    assert!(motion::track([], "trail", &json!({"p":[null,1]}), true, false).is_err());
    for rgb in [false, true] {
        let mut f = clip(rgb, [4, -20], [5, 5], 0);
        assert_eq!(
            check(f[..9].to_vec(), "trail", rgb, false)?["reason"],
            "insufficient_frames"
        );
        f[2].bytes.pop();
        assert!(check(f, "trail", rgb, false).is_err());
        let r = motion::track(
            clip(rgb, [0, 0], [5, 5], 0).into_iter().map(Ok),
            "trail",
            &json!({"edge":[1,1]}),
            rgb,
            false,
        )?;
        assert_eq!(r["edge"]["reason"], "invalid_address");
    }
    Ok(())
}
#[test]
fn loss_only_uses_absolute_clock_and_rest_contrast() -> Result<()> {
    let mut values = vec![220.; 72];
    values[3..7].fill(0.);
    values[30..].fill(80.);
    assert_eq!(departure::onset(&values, &[90.; 34]), Some(30));
    assert_eq!(departure::onset(&values, &[210.; 34]), None);
    let f = clip(false, [0, 0], [5, 5], 0);
    let point = json!({"point":[74,170],"score":0.9});
    let predicted = json!({"phone":point,"raw":null,"finished":point});
    assert_eq!(
        departure::times(f.clone().into_iter().map(Ok), &predicted, 380)?,
        json!({"phone":388,"raw":null,"finished":388})
    );
    let v = departure::replay(
        f.into_iter().map(Ok),
        "trail",
        &json!({"real":point,"simple":point,"indoor":point}),
    )?;
    assert_eq!(v["loss_only"]["frame"], 68);
    assert!(v["indoor"]["frame"].is_null());
    Ok(())
}
