//! Archived color chart. Each displayed cell always uses the first
//! scheduled replicate, even if the model missed the ball.
use super::*;
use lead::{
    spin_evidence::simulation::curriculum::{COLORS, LIGHTS},
    venue::media::{Fonts, Frame, Rgb},
};

const BG: Rgb = [11, 25, 30];
const PANEL: Rgb = [20, 41, 48];
const MINT: Rgb = [115, 241, 194];
const WHITE: Rgb = [244, 247, 246];
const GOLD: Rgb = [255, 203, 117];
const MUTED: Rgb = [164, 187, 194];

fn title(word: &str) -> String {
    format!("{}{}", word[..1].to_ascii_uppercase(), &word[1..])
}
fn count(row: &Value, key: &str) -> Result<u64> {
    row[key]
        .as_u64()
        .ok_or_else(|| format!("missing {key} count").into())
}
fn ratio(row: &Value) -> Result<String> {
    Ok(format!(
        "{} / {}",
        count(row, "tracked")?,
        count(row, "strikes")?
    ))
}

pub fn color(root: &Path, summary: &Value) -> Result<Frame> {
    let rows = &summary["confirm"];
    let total = &rows["all"];
    let fonts = Fonts::load()?;
    let mut page = Frame::blank([1192, 994], BG);
    let center = |page: &mut Frame, x: usize, y, label: &str, size, color| {
        let w = fonts.width(label, size, 1);
        fonts.write(
            page,
            (x.saturating_sub(w / 2), y),
            label,
            (size, 1, color),
            false,
        );
    };
    fonts.write(
        &mut page,
        (44, 42),
        "SWINGSCOPE     /     SYNTHETIC CAMERA TEST",
        (19, 1, MINT),
        false,
    );
    fonts.write(
        &mut page,
        (43, 94),
        "Tracking foam balls across six lighting conditions",
        (38, 1, WHITE),
        false,
    );
    fonts.write(
        &mut page,
        (44, 143),
        &format!(
            "{} of {} shots tracked     •     9 g foam     •     Indoor and outdoor scenes",
            count(total, "tracked")?,
            count(total, "strikes")?
        ),
        (23, 0, MUTED),
        false,
    );
    for (i, light) in LIGHTS.into_iter().enumerate() {
        center(&mut page, 236 + i * 128, 203, &title(light), 21, WHITE);
    }
    center(&mut page, 1043, 203, "Tracked", 21, MINT);
    for (i, color) in COLORS.into_iter().enumerate() {
        let y = 231 + i * 109;
        for k in 0..103 {
            let d = 9usize.saturating_sub(k.min(102 - k)) as f64;
            let pad = (9. - (81. - d * d).sqrt()).round() as usize;
            page.rect(34 + pad, y + k, 1125 - 2 * pad, 1, PANEL);
        }
        fonts.write(
            &mut page,
            (53, y + 50),
            &title(color),
            (22, 1, WHITE),
            false,
        );
        for (j, light) in LIGHTS.into_iter().enumerate() {
            let id = 3500000 + (i * LIGHTS.len() + j) * 2 + (i + j) % 2;
            let clip = Clip::read(&root.join(format!("confirm/{id}.npz")))?;
            if clip.info["color"] != color || clip.info["light"] != light {
                return Err("unexpected evaluation layout".into());
            }
            let (pixels, w, h) = decode(&clip.frames[0])?;
            let [x, cy, _, _, _] = clip.truth[0].map(|v| v.round_ties_even() as usize);
            if x < 30 || cy < 23 || x > w.saturating_sub(30) || cy > h.saturating_sub(23) {
                return Err("incomplete resting crop".into());
            }
            let src = pixels.as_chunks::<3>().0;
            for r in 0..92 {
                for k in 0..120 {
                    page.pixels[(y + 5 + r) * 1192 + 176 + j * 128 + k] =
                        src[(cy - 23 + r / 2) * w + (x - 30 + k / 2)];
                }
            }
        }
        center(
            &mut page,
            1043,
            y + 50,
            &ratio(&rows["color"][color])?,
            26,
            MINT,
        );
    }
    fonts.write(&mut page, (53, 912), "Tracked", (20, 1, GOLD), false);
    for (j, light) in LIGHTS.into_iter().enumerate() {
        center(
            &mut page,
            236 + j * 128,
            912,
            &ratio(&rows["light"][light])?,
            21,
            GOLD,
        );
    }
    fonts.write(&mut page,(44,961),"Each crop shows one resting ball. A track requires five flight centers within 3 pixels of the simulated path.",(19,0,MUTED),false);
    Ok(page)
}

#[test]
#[ignore = "archived 36-color crop examples and score summary"]
fn chart_examples() -> Result<()> {
    let root = std::path::PathBuf::from(std::env::var("LEAD_ROUNDS")?).join("colors");
    let scores: Value = serde_json::from_slice(&std::fs::read(root.join("score.json"))?)?;
    let page = color(&root.join("data"), &scores["summary"])?;
    let old =
        Frame::read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/color/foam.png"))?;
    assert_eq!(page.size(), old.size());
    for i in 0..6 {
        for j in 0..6 {
            let mut sum = 0;
            for row in 0..92 {
                let start = (236 + i * 109 + row) * 1192 + 176 + j * 128;
                let tile = |p: &Frame| p.pixels[start..start + 120].to_vec();
                let (a, b) = (tile(&page), tile(&old));
                sum += a
                    .as_flattened()
                    .iter()
                    .zip(b.as_flattened())
                    .map(|(x, y)| x.abs_diff(*y) as u64)
                    .sum::<u64>();
            }
            assert!(
                (sum as f64) / (120. * 92. * 3.) < 0.05,
                "cell {i} {j} RGB distance {sum}"
            );
        }
    }
    Ok(())
}
