use super::*;
pub(super) const SKY: [u8; 3] = [132, 199, 255];
pub(super) fn title(name: &str) -> String {
    name.split('-')
        .map(|s| {
            let mut chars = s.chars();
            chars
                .next()
                .map(|c| c.to_ascii_uppercase().to_string() + chars.as_str())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}
fn stamp(i: usize) -> String {
    if i == 12 {
        "Estimated strike".into()
    } else {
        format!("{:+0.1} ms", 1000. * time(i))
    }
}
pub(super) fn export(
    real: &[Frame],
    synthetic: &[Frame],
    meta: &Value,
    name: &str,
    out: &Path,
) -> Result<()> {
    let fonts = Fonts::load()?;
    let tag = format!("Range   /   {}", title(name));
    let sources = [
        (real, "iPhone   /   Indoor", SKY),
        (synthetic, tag.as_str(), MINT),
    ];
    let size = [1288, 876];
    pair::movie(&out.join("Reference.mp4"), size, 30, 15, |sink| {
        for i in 0..25 {
            let mut frame = Frame::blank(size, BG);
            for (j, (data, label, color)) in sources.into_iter().enumerate() {
                let x = j * 648;
                fonts.write(
                    &mut frame,
                    (if j == 0 { 24 } else { 1264 }, 32),
                    label,
                    (28, 1, color),
                    j == 1,
                );
                let photo = &data[i];
                frame.paste(&pair::crop(photo, P::new(320., 300.), [640, 480])?, x, 67);
                frame.paste(
                    &pair::crop(photo, P::new(520., 406.), [213, 71])?.resize([639, 213]),
                    x,
                    592,
                );
                fonts.write(
                    &mut frame,
                    (x + 24, 569),
                    "IMPACT AREA   /   3×",
                    (17, 1, GREY),
                    false,
                );
                let ms = 1000.
                    * if j == 0 {
                        number(&meta["seconds"][i])?
                    } else {
                        time(i)
                    };
                fonts.write(
                    &mut frame,
                    (x + 616, 569),
                    &format!("{ms:+0.2} ms"),
                    (18, 1, color),
                    true,
                );
            }
            frame.rect(0, 806, (1287 * i + 12) / 24, 4, MINT);
            fonts.write(
                &mut frame,
                (if i == 12 { 543 } else { 590 }, 32),
                &stamp(i),
                (25, 1, WHITE),
                false,
            );
            fonts.write(
                &mut frame,
                (24, 843),
                "7-iron    /    240 fps",
                (20, 1, WHITE),
                false,
            );
            fonts.write(
                &mut frame,
                (426, 843),
                "Different swings aligned at estimated impact",
                (20, 1, GREY),
                false,
            );
            fonts.write(&mut frame, (1264, 843), "64× slower", (20, 1, WHITE), true);
            for _ in 0..8 {
                sink.write_all(frame.pixels.as_flattened()).map_err(error)?
            }
        }
        Ok(())
    })?;
    let mut sheet = Frame::blank([1488, 864], BG);
    for (j, i) in [10, 12, 14].into_iter().enumerate() {
        let x = 16 + 488 * j;
        fonts.write(
            &mut sheet,
            (x + if i == 12 { 145 } else { 188 }, 33),
            &stamp(i),
            (24, 1, WHITE),
            false,
        );
        for (k, (data, label, color)) in sources.into_iter().enumerate() {
            let y = 65 + 380 * k;
            sheet.paste(
                &pair::crop(&data[i], P::new(480., 395.), [320, 240])?.resize([480, 360]),
                x,
                y,
            );
            sheet.rect(x, y, 11 * label.len() + 32, 36, BG);
            fonts.write(&mut sheet, (x + 16, y + 17), label, (19, 1, color), false);
        }
    }
    fonts.write(
        &mut sheet,
        (16, 836),
        "7-iron    /    240 fps    /    1.5× detail",
        (20, 0, GREY),
        false,
    );
    fonts.write(
        &mut sheet,
        (1472, 836),
        "Different swings aligned at estimated impact",
        (20, 0, GREY),
        true,
    );
    poster(&out.join("Reference.jpg"), &sheet).map_err(error)
}
