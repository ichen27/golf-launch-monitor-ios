//! Overlay projected landmarks on one 25-frame landscape window.
use super::*;
use crate::venue::media::{poster, Fonts, Frame};
use render::review::draw::line;
pub fn review(rows: &[Value], clip: &Path, out: &Path) -> Result<()> {
    let fonts = Fonts::load()?;
    if rows.len() != 25 {
        return Err("expected 25 frame centres".into());
    }
    let frames = measure::decoded(clip, [960, 540], rows.len())?;
    let dark = [16, 26, 36];
    let white = [244, 247, 250];
    let grey = [188, 201, 213];
    let ball = [255, 212, 112];
    let club = [113, 246, 210];
    let size = [1440, 738];
    pair::movie(&out.join("Overlay.mp4"), size, 6, 16, |sink| {
        for (i, (row, mut image)) in rows.iter().zip(frames).enumerate() {
            if index(&row["frame"])? != i || number(&row["sample"])? != -1. {
                return Err("unexpected overlay frame order".into());
            }
            let mut plate = Frame::blank(size, dark);
            let stamp = if i == 12 {
                "Impact".into()
            } else {
                format!("{:+0.1} ms", number(&row["t_s"])? * 1000.)
            };
            for (x, s, px, c) in [
                (24, "Dimple    /    7-iron", 30, white),
                (383, "Ball centre", 21, ball),
                (547, "Clubface centre", 21, club),
                (934, stamp.as_str(), 30, white),
                (986, "Camera crop    /    3×", 21, grey),
            ] {
                fonts.write(
                    &mut plate,
                    (x, 38),
                    s,
                    (px, usize::from(px == 30), c),
                    x == 934,
                );
            }
            let pt = |name: &str| -> Result<P> {
                Ok(P::new(
                    number(&row[format!("{name}_u_px")])?,
                    number(&row[format!("{name}_v_px")])?,
                ))
            };
            let center = pt("ball")?;
            let crop = pair::crop(&image, center, [160, 180])?.resize([480, 540]);
            plate.paste(&crop, 960, 78);
            let shaft = [pt("butt")?, pt("hosel")?];
            line(&mut image, &shaft, 4., dark, 1.);
            line(&mut image, &shaft, 2., club, 1.);
            for (p, r, c) in [
                (
                    center,
                    number(&row["ball_diameter_paraxial_px"])? / 2. + 4.,
                    ball,
                ),
                (pt("clubhead")?, 3., club),
            ] {
                let ring: Vec<_> = (0..=48)
                    .map(|j| p + P::from_angle(j as f64 * std::f64::consts::TAU / 48.) * r)
                    .collect();
                line(&mut image, &ring, 4., dark, 1.);
                line(&mut image, &ring, 2., c, 1.);
            }
            plate.paste(&image, 0, 78);
            plate.rect(959, 78, 2, 540, dark);
            for (j, (title, key, unit, color)) in [
                ("Ball speed", "ball_speed_mps", " m/s", ball),
                ("Club speed", "clubhead_speed_mps", " m/s", club),
                ("Club path", "path_deg", "°", white),
                ("Attack", "attack_deg", "°", white),
                ("Face angle", "face_deg", "°", white),
                ("Dynamic loft", "dynamic_loft_deg", "°", white),
            ]
            .into_iter()
            .enumerate()
            {
                let x = 24 + j * 238;
                fonts.write(&mut plate, (x, 654), title, (21, 0, grey), false);
                fonts.write(
                    &mut plate,
                    (x, 697),
                    &format!("{:0.1}{unit}", number(&row[key])?),
                    (32, 1, color),
                    false,
                );
            }
            if i == 12 {
                poster(&out.join("Impact.jpg"), &plate)?
            }
            for _ in 0..if i == 12 { 7 } else { 1 } {
                sink.write_all(plate.pixels.as_flattened()).map_err(error)?;
            }
        }
        Ok(())
    })
}
