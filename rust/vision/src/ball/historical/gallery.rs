//! The grid viewer includes only two synthetic driver and iron examples.
//! Each atlas stores 15 half-resolution frames in five columns.
use super::*;
use lead::spin_evidence::simulation::images::{
    library::{GRID_ANGLES, GRID_HEIGHTS},
    motion::report::image,
};

fn gallery() -> Result<Vec<String>> {
    let renderer = Renderer::new(960, 540, true)?;
    let shots = [
        [145., 11., -1., 2300., 3.],
        [104., 20., 1., 5200., 6.],
        [71., 33., 4., 7350., 4.],
    ];
    let mut images = Vec::new();
    for (i, shot) in shots.into_iter().enumerate() {
        let swing = Swing::inferred(shot, Air::default(), false, true)?;
        let mut views = vec![(
            V::new(0.25, 0.121, 0.111),
            V::new(-0.06, 0., 0.04),
            -0.00165,
        )];
        if i == 0 {
            views.insert(
                0,
                (
                    V::new(0.119, 0.06, 0.066),
                    V::new(0., 0., swing.origin.z),
                    -0.005,
                ),
            );
        }
        for (eye, aim, t) in views {
            let cam = Lens::new(eye, aim, 1030., 0., 0.)?;
            let pixels = renderer.frame(
                &cam.camera,
                &swing,
                t,
                Frame {
                    seed: 902001,
                    exposure: 0.,
                    samples: 1,
                    ..Frame::default()
                },
            )?;
            let rgb = pixels
                .iter()
                .flat_map(|p| [p[0], p[1], p[2]])
                .collect::<Vec<_>>();
            images.push(image(&rgb, 960, 540, 93)?);
        }
    }
    Ok(images)
}
fn sheet(frames: &[Vec<u8>]) -> Result<Vec<u8>> {
    if frames.len() < 15 {
        return Err("placement report requires 15 frames".into());
    }
    let mut atlas = vec![0; 2400 * 810 * 3];
    for (i, rgb) in frames.iter().take(15).enumerate() {
        let small = crate::trajectory::half(rgb, 960, 540)?;
        for (j, row) in small.as_chunks::<{ 480 * 3 }>().0.iter().enumerate() {
            let x = 480 * (i % 5);
            let y = 270 * (i / 5) + j;
            let start = 3 * (y * 2400 + x);
            atlas[start..start + row.len()].copy_from_slice(row);
        }
    }
    Ok(atlas)
}
fn render(data: &Value) -> Result<String> {
    let payload = serde_json::to_string(data)?.replace('<', "\\u003c");
    Ok(include_str!("report.html").replace("/*DATA*/", &payload))
}
pub fn report(root: &Path, out: &Path) -> Result<()> {
    let mut clips = json!({});
    for index in [0, 3] {
        for h in GRID_HEIGHTS {
            for a in GRID_ANGLES {
                let (name, clip) = grid_clip(root, index, h, a)?;
                clips[name] = json!({"image":image(&sheet(&clip.frames)?,2400,810,80)?,"offset":offset(&clip.info)?});
            }
        }
    }
    let rows = read(&root.join("grid.json"))?;
    for row in rows.as_array().ok_or("missing grid predictions")? {
        let name = row["clip"].as_str().ok_or("missing clip")?;
        if let Some(clip) = clips.get_mut(name) {
            for (to, from) in [
                ("track", "tracks"),
                ("estimate", "estimate"),
                ("actual", "actual"),
            ] {
                clip[to] = row.get(from).ok_or("incomplete grid row")?.clone();
            }
        }
    }
    if clips
        .as_object()
        .unwrap()
        .values()
        .any(|v| v.get("track").is_none())
    {
        return Err("incomplete placement results".into());
    }
    let data = json!({"clips":clips,"gallery":gallery()?,"grid":read(&root.join("grid.summary.json"))?,
        "confirm":read(&root.join("confirm.summary.json"))?,"stress":read(&root.join("stress.json"))?});
    fs::write(out, render(&data)?)?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn atlas_fills_five_columns_in_frame_order() -> Result<()> {
        let frames = (0u8..15)
            .map(|j| vec![j; 960 * 540 * 3])
            .collect::<Vec<_>>();
        let atlas = sheet(&frames)?;
        assert_eq!(atlas.len(), 2400 * 810 * 3);
        for j in 0..15 {
            for (x, y) in [(0, 0), (479, 269)] {
                let p = (2400 * (270 * (j / 5) + y) + 480 * (j % 5) + x) * 3;
                assert_eq!(&atlas[p..p + 3], &[j as u8; 3]);
            }
        }
        Ok(())
    }
    #[test]
    fn script_boundary_and_missing_frames() -> Result<()> {
        let page = render(&json!({"clip":"</script><script>alert(1)</script>"}))?;
        assert!(!page.contains("/*DATA*/"));
        assert!(!page.contains("<script>alert(1)"));
        assert!(sheet(&[]).is_err());
        Ok(())
    }
    #[test]
    #[ignore = "macOS OpenGL and cwebp"]
    fn synthetic_gallery() -> Result<()> {
        let images = gallery()?;
        assert_eq!(images.len(), 4);
        assert!(images
            .iter()
            .all(|s| s.starts_with("data:image/webp;base64,UklGR")));
        assert!(images.windows(2).all(|p| p[0] != p[1]));
        Ok(())
    }
}
