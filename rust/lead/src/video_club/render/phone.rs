//! Historical private indoor review. The one-shot gravity-only room builder
//! is retained as a reproducibility API. The CLI admits only recorded-frame
//! checks, assembly from existing renders and geometric contact reports.
use super::*;
use crate::venue::{
    media::{poster, Frame, Rgb},
    omni_stage::{self, geometry::transform},
};
use glam::DMat4;
use pair::{display, linear, Event, Layout, CROP, NATIVE, PANEL};
use std::{array::from_fn, collections::BTreeSet, fmt::Write};

pub const MAPS: [&str; 3] = [
    "Grass005_1K-JPG_Color.jpg",
    "Grass001_1K-JPG_NormalGL.jpg",
    "wood.jpg",
];
pub fn build_room(device: &Value, maps: &Path, folder: &Path, hit: usize) -> Result<Value> {
    let camera = &device["camera"];
    let phone = &device["phone"];
    let exposure = number(&phone["exposure_s"])?;
    if camera["width"] != 960
        || camera["height"] != 540
        || number(&phone["fps"])? != 240.
        || number(&phone["readout_s"])? != 0.
        || exposure <= 0.
        || exposure >= 1. / 240.
        || hit < 1
    {
        return Err("expected the reviewed indoor 240 Hz capture and strike key".into());
    }
    let dest = folder.join("maps");
    fs::create_dir_all(&dest).map_err(error)?;
    for name in MAPS {
        let p = maps.join(name);
        let q = dest.join(name);
        if p.canonicalize().map_err(error)? != dest.canonicalize().map_err(error)?.join(name) {
            fs::copy(&p, &q).map_err(error)?;
        }
        if fs::metadata(q).map_err(error)?.len() == 0 {
            return Err("empty map".into());
        }
    }
    let mut s = omni_stage::build_layer(
        &json!({"room_only":true,"room":true,"camera":camera,
        "scene":{"ball":"orange","finish":"satin","disturbance":"none","environment":"simulator"},
        "club":"7i","tee":0.,"length":0.92627146}),
        &[],
    )?;
    for (i, (x, y, angle, scale)) in [
        (0.04, 1.775, 12_f64, [0.91, 0.65, 0.56]),
        (0.23, 1.756, -31., [0.66, 0.81, 0.43]),
        (0.18, 1.648, 6., [0.78, 0.43, 0.37]),
    ]
    .into_iter()
    .enumerate()
    {
        let m = DMat4::from_scale_rotation_translation(
            V::from_array(scale),
            Q::from_rotation_z(angle.to_radians()),
            V::new(x, y, 0.680 + 0.003 * i as f64),
        ) * DMat4::from_translation(V::new(-2.63, -0.439, -0.724));
        writeln!(s.world,"def Mesh \"DeskFold{i}\" (prepend references = </World/Sweater>) {{\nrel material:binding = </World/Looks/Denim>\n{}\n}}",transform(m)).unwrap();
    }
    for (i, color) in ["Denim", "FlaskOrange", "Vinyl"].into_iter().enumerate() {
        s.cuboid(
            &format!("CartonStripe{i}"),
            [2.288, -0.343, 0.201 - i as f64 * 0.039],
            [0.004, 0.183, 0.034],
            color,
        );
    }
    s.cuboid(
        "ContentsLabel",
        [2.288, 0.053, 0.144],
        [0.004, 0.208, 0.175],
        "Enamel",
    );
    for i in 0..17 {
        s.cuboid(
            &format!("PackageBars{i}"),
            [2.285, 0.002 + 0.006 * i as f64, 0.142],
            [0.002, 0.002 + 0.001 * (i % 3) as f64, 0.069],
            "Vinyl",
        );
    }
    s.rotated_box(
        "MatPatch",
        [0.080, -0.193, 0.0029],
        [0.024, 0.048, 0.0005],
        "Denim",
        Some(("Z", -3.)),
    );
    for i in 0..3 {
        s.rotated_box(
            &format!("MatStitch{i}"),
            [0.077 + 0.004 * i as f64, -0.193, 0.00325],
            [0.001, 0.029, 0.0002],
            "Enamel",
            Some(("Z", -3.)),
        );
    }
    export::save(&folder.join("room.usdc"), &s.finish(0., 0.))?;
    let shot = json!({"impact":hit,"launch_mps":[26.,-1.,11.],"exposure_s":exposure,"frame_size":NATIVE,"map_count":MAPS.len(),"experimental":true});
    save_json(&folder.join("shot.json"), &shot)?;
    Ok(shot)
}
pub fn integrate(images: [&[u8]; 3], exposure: f64, fps: f64) -> Result<Vec<u8>> {
    let w = (fps * exposure / TAP).powi(2) / 24.;
    if !(w > 0. && w < 0.5 && exposure > 0. && fps > 0.)
        || images.iter().any(|p| p.len() != images[0].len())
    {
        return Err("expected three equal probes bracketing a compatible shutter".into());
    }
    let lut: [f64; 256] = from_fn(|i| linear(i as f64));
    let [a, b, c] = images;
    Ok((0..b.len())
        .map(|i| {
            display(
                w * (lut[a[i] as usize] + lut[c[i] as usize]) + (1. - 2. * w) * lut[b[i] as usize],
            )
        })
        .collect())
}
pub fn check_captures(manifest: &Value, rows: &[Value], hit: usize) -> Result<Value> {
    let captures = list(&manifest["captures"])?;
    let mut actual = vec![];
    let mut expected = vec![];
    let mut ids = BTreeSet::new();
    for row in rows {
        let k = index(&row["tick"])?;
        if (hit.saturating_sub(4)..=hit + 2).contains(&k) {
            expected.extend([(k, k as f64 - TAP), (k, k as f64 + TAP)]);
        }
        expected.push((k, k as f64));
    }
    for row in captures {
        ids.insert(text(&row["key"])?);
        actual.push((index(&row["frame"])?, number(&row["sample"])?));
    }
    for v in [&mut actual, &mut expected] {
        v.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)));
    }
    if manifest["venue"] != "phone"
        || manifest["width"] != 1920
        || manifest["height"] != 1080
        || ids.len() != 1
        || actual.len() != expected.len()
        || actual
            .iter()
            .zip(expected)
            .any(|(&(i, a), (j, b))| i != j || (a - b).abs() > 1e-8)
    {
        return Err("expected a complete phone pass with both shutter probes".into());
    }
    Ok(
        json!({"clip":ids.first(),"captures":actual.len(),"renderer":manifest["renderer"],"samples_per_pixel":manifest["spp"]}),
    )
}
fn sensor_image(dir: &Path, key: usize, hit: usize, exposure: f64, fps: f64) -> Result<Frame> {
    let load = |sub: &str| -> Result<Frame> {
        let frame = Frame::read(&dir.join(sub).join(format!("{key:04}.png")))?;
        if frame.size() != NATIVE {
            return Err("expected a 1920 x 1080 panel".into());
        }
        Ok(pair::crop(frame))
    };
    let mut middle = load("")?;
    if (hit - 4..=hit + 2).contains(&key) {
        let before = load("before")?;
        let after = load("after")?;
        let data = integrate(
            [&before, &middle, &after].map(|p| p.pixels.as_flattened()),
            exposure,
            fps,
        )?;
        middle.pixels.as_flattened_mut().copy_from_slice(&data);
    }
    Ok(middle)
}
fn levels(f: &Frame) -> Result<[f64; 3]> {
    if f.size() != CROP {
        return Err("expected full native left crop".into());
    }
    let mut v: Vec<_> = f
        .pixels
        .as_chunks::<1280>()
        .0
        .iter()
        .flat_map(|p| p[..300].iter().chain(&p[980..]))
        .copied()
        .map(pair::luma)
        .collect();
    v.sort_unstable_by(f64::total_cmp);
    Ok([0.05, 0.5, 0.95].map(|q| {
        let t = (v.len() - 1) as f64 * q;
        let a = v[t.floor() as usize];
        let b = v[t.ceil() as usize];
        ((a + (b - a) * t.fract()) * 1000.).round_ties_even() / 1000.
    }))
}
pub fn exposure_curve(observed: [f64; 3], rendered: [f64; 3]) -> Result<([u8; 256], f64)> {
    let a = linear(rendered[1]);
    let b = linear(observed[1]);
    if !(a > 0. && b > 0. && a < 1. && b < 1.) {
        return Err("exposure fitting requires usable midtones".into());
    }
    let ev = (b * (1. - a) / (a * (1. - b))).log2().clamp(-3.5, 3.5);
    let gain = ev.exp2();
    Ok((
        from_fn(|i| {
            let x = linear(i as f64);
            display(gain * x / (1. + (gain - 1.) * x))
        }),
        ev,
    ))
}
pub fn tone_curve(observed: [f64; 3], rendered: [f64; 3]) -> Result<[u8; 256]> {
    let x = [0., rendered[0], rendered[1], rendered[2], 255.];
    if x.windows(2).any(|v| v[0] >= v[1])
        || observed.windows(2).any(|v| v[0] > v[1])
        || observed.iter().chain(&rendered).any(|v| !v.is_finite())
    {
        return Err("need distinct exposure references".into());
    }
    let mut y = x;
    for i in 0..3 {
        y[i + 1] += (observed[i] - rendered[i]).clamp(-16., 16.);
    }
    Ok(from_fn(|i| {
        let k = x.partition_point(|&v| v < i as f64).max(1) - 1;
        (y[k] + (i as f64 - x[k]) * (y[k + 1] - y[k]) / (x[k + 1] - x[k])).round_ties_even() as u8
    }))
}
pub fn review_frames(hit: usize) -> Vec<Event> {
    let first = hit - 45;
    let last = hit + 2;
    let mut rows = vec![(first, "Address", false, 18)];
    rows.extend((first..=last).map(|i| (i, "1× speed", false, 1)));
    rows.push((last, "Follow-through", false, 9));
    rows.extend((first..=last).map(|i| (i, "¼ speed", false, 4)));
    for k in hit - 5..=last {
        rows.push((k, "⅛ speed", true, 8));
        if k == hit {
            rows.push((k, "Strike estimate", true, 32));
        }
    }
    rows.push((last, "Follow-through", false, 14));
    rows
}
fn corrected(f: &Frame, lut: &[u8; 256]) -> Frame {
    let mut result = f.clone();
    for c in result.pixels.as_flattened_mut() {
        *c = lut[*c as usize];
    }
    result
}
fn half_tile(f: &Frame) -> Vec<Rgb> {
    let mut pixels = vec![];
    for y in 402..435 {
        for x in 520..553 {
            let i = 2 * y * f.width + 2 * x;
            pixels.push(from_fn(|j| {
                (([i, i + 1, i + f.width, i + f.width + 1]
                    .map(|v| f.pixels[v][j] as u32)
                    .iter()
                    .sum::<u32>()
                    + 2)
                    / 4) as u8
            }));
        }
    }
    pixels
}
fn orange_check(tiles: &[Vec<Rgb>]) -> Result<Value> {
    let mut out = vec![];
    for threshold in [30, 50, 70] {
        let mut results = vec![];
        for tile in tiles {
            let mut sum = P::ZERO;
            let mut n = 0;
            for (i, &[r, g, b]) in tile.iter().enumerate() {
                if r as i16 - g.max(b) as i16 > threshold {
                    sum += P::new((i % 33) as f64, (i / 33) as f64);
                    n += 1;
                }
            }
            if (60..=320).contains(&n) {
                let mean = sum / n as f64 + P::new(520., 402.);
                results.push([
                    mean.x,
                    mean.y,
                    2. * (n as f64 / std::f64::consts::PI).sqrt(),
                ]);
            }
        }
        if !results.is_empty() {
            let med = |j: usize| percentile(results.iter().map(|v| v[j]).collect(), 0.5);
            let p = P::new(med(0)?, med(1)?);
            out.push(json!({"chroma_threshold":threshold,"frames":results.len(),"center_px":p.to_array(),"area_diameter_px":med(2)?,"offset_px":p.distance(P::new(536.,418.))}));
        }
    }
    Ok(json!(out))
}
fn assemble(
    movie: &Path,
    dev: &Value,
    rows: &[Value],
    dir: &Path,
    out: &Path,
    fps: f64,
    hit: usize,
) -> Result<()> {
    let first = hit - 45;
    let exposure = number(&dev["phone"]["exposure_s"])?;
    let mut report = json!({"pairs":rows,"strike_key":hit,"fps":fps,"frame_size":NATIVE,"crop":CROP,"exposure_s":exposure,
        "shutter_tap_keys":TAP,"integration_keys":(hit-4..=hit+2).collect::<Vec<_>>(),"clock":"nearest recorded PTS",
        "training":false,"ball_model":"illustrative","distortion_measured":false,"readout_measured":false,"render_pass":null});
    let manifest = dir
        .parent()
        .ok_or("missing render directory")?
        .join("complete.json");
    if manifest.is_file() {
        report["render_pass"] = check_captures(&read(&manifest)?, rows, hit)?;
    }
    let mut lut = [0; 256];
    let mut sigma = None;
    let mut observed = vec![];
    let mut simulated = vec![];
    let mut images = vec![];
    pair::recorded(movie, rows, CROP, |k, real| {
        let rgb = sensor_image(dir, k, hit, exposure, fps)?;
        if k == first {
            let obs = levels(&real)?;
            let (gain, ev) = exposure_curve(obs, levels(&rgb)?)?;
            report["display_exposure_ev"] = json!(ev);
            let tone = tone_curve(obs, levels(&corrected(&rgb, &gain))?)?;
            lut = gain.map(|i| tone[i as usize]);
        }
        let toned = corrected(&rgb, &lut);
        if k == first || k == hit {
            let tag = if k == first { "address" } else { "strike" };
            let edge = pair::fit_edges(&real, &toned, sigma)?;
            sigma = Some(number(&edge["sigma_px"])?);
            report[tag] = json!({"edge":edge,"raw_levels":levels(&rgb)?,"corrected_levels":levels(&toned)?,"observed_levels":levels(&real)?});
        }
        let sim = pair::soften(&toned, sigma.ok_or("missing address fit")?);
        if k < first + 4 {
            observed.push(half_tile(&real));
            simulated.push(half_tile(&sim));
        }
        images.push((real.resize(PANEL), sim.resize(PANEL)));
        Ok(())
    })?;
    report["ball_at_half_resolution"] =
        json!({"iphone":orange_check(&observed)?,"render":orange_check(&simulated)?});
    let path = out.join("comparison.mp4");
    let fonts = crate::venue::media::Fonts::load()?;
    let layout = Layout {
        camera: "iPhone 17",
        fonts: &fonts,
        matched: false,
        phone: true,
        hit,
        fps,
    };
    let mut count = 0;
    compare::encode(&path, [30000, 1001], NATIVE, |sink| {
        for e in review_frames(hit) {
            let f = layout.compose(&images[e.0 - first], e);
            if e.1 == "Address" || e.1 == "Strike estimate" {
                poster(
                    &out.join(if e.0 == first {
                        "address.jpg"
                    } else {
                        "strike.jpg"
                    }),
                    &f,
                )?;
            }
            for _ in 0..e.3 {
                sink.write_all(f.pixels.as_flattened()).map_err(error)?;
            }
            count += e.3;
        }
        Ok(())
    })?;
    if pair::frame_times(&path)?.len() != count {
        return Err("incomplete movie".into());
    }
    report["presentation_frames"] = json!(count);
    save_json(&out.join("review.json"), &report)
}
pub fn run(args: &[String]) -> Result<()> {
    if let [cmd, dir, views, out] = args {
        if cmd == "contact" {
            print!(
                "{}",
                contact::library_contact(Path::new(dir), &read(Path::new(views))?, Path::new(out))?
            );
            return Ok(());
        }
    }
    let [device, dest, tail @ ..] = args else {
        return Err("video-detail-phone DEVICE OUT --movie MOVIE [--hit KEY] [--renders DIR] | contact LIBRARY VIEWS OUT".into());
    };
    if tail.iter().any(|v| v == "--maps") {
        return Err("gravity-only phone rendering is retired".into());
    }
    let opts = flags(tail, &["--movie", "--hit", "--renders"])?;
    let hit = opts
        .get("--hit")
        .map_or(Ok(66), |s| s.parse::<usize>().map_err(error))?;
    if !(45..1_000_000).contains(&hit) {
        return Err("invalid strike window".into());
    }
    let movie = Path::new(opts.get("--movie").ok_or("--movie required")?);
    let data = read(Path::new(device))?;
    let fps = 30000. / 1001.;
    let rows = pair::align(
        &pair::frame_times(movie)?,
        &data,
        hit - 45,
        hit,
        hit + 2,
        fps,
    )?;
    pair::publish(Path::new(dest), |out| match opts.get("--renders") {
        Some(dir) => assemble(movie, &data, &rows, Path::new(dir), out, fps, hit),
        None => pair::montage(movie, &rows, out),
    })
}
