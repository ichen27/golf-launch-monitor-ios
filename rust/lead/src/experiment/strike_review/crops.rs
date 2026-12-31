//! Private review of the full-resolution luma at and around each marked event.
//! Raw crops have no drawn-in contacts. Frame zero is a marker, not a known hit.
use super::*;
use lead::camera_main::{HEIGHT, WIDTH};
const AREA: usize = WIDTH * HEIGHT;
const START: &str = r##"<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>Strike review · Dimple</title>
<style>
*{box-sizing:border-box}body{background:#f5f5f0;font:16px/1.48 system-ui,sans-serif;color:#18322a;margin:0 auto;max-width:1260px;padding:32px clamp(14px,4vw,60px)}
header{margin:14px 0 32px}h1{letter-spacing:-.05em;font-size:clamp(32px,5vw,54px);margin:0}h2{font-size:21px;margin:0}small{letter-spacing:.15em;font-weight:bold}p{max-width:790px}a{color:#096858;text-underline-offset:3px}nav{display:flex;flex-wrap:wrap;gap:10px}nav a{background:#105b4d;color:white;text-decoration:none;border-radius:24px;padding:9px 17px}
section{background:white;border-radius:18px;margin:0 0 23px;padding:17px}.label{color:#557068;margin:4px 0 14px}
.gallery{display:grid;grid-template-columns:repeat(5,1fr);overflow:auto;gap:8px}figure{min-width:151px;margin:0}img{width:100%;display:block;border-radius:7px}figcaption{margin-top:4px;font-size:14px;font-variant-numeric:tabular-nums}
summary{cursor:pointer;font-weight:600}details{margin:20px 0}footer{padding:15px 0}#index{display:flex;flex-wrap:wrap;gap:7px}#index a{text-decoration:none;border:1px solid #abbbb4;min-width:34px;text-align:center;border-radius:6px;padding:5px}
@media print{section{break-inside:avoid}figure{min-width:0}}
</style>
<header id="top"><small>DIMPLE &nbsp; / &nbsp; LEAD MAIN · 1×</small>
<h1>Strike review</h1><p>Full-resolution crops from each marked swing. Times are relative to the departure marker. The collision may occur between frames. Select a frame for the original pixel detail.</p>
<p>Estimates use millimeters from face center. Positive x points toward the toe and positive y points up. A line crossing the ball in the image does not establish shaft contact.</p>
<nav><a href="strikes.svg">Estimated locations</a><a href="notes.csv" download>Download notes</a><a href="review.json" download>View evidence</a></nav>
<details><summary>Record a strike</summary><p>Keep the shot ID and file hash. Enter a source, then fill only what you know. Use paired toe_mm and high_mm coordinates for a known position. For a shaft mark, along_shaft_mm measures from the socket toward the grip. Leave unknown coordinates blank.</p>
<p><b>Source</b> · impact_mark, video_review, player_report, monitor, other<br>
<b>Surface</b> · face, leading_edge, heel_edge, toe_edge, top_edge, crown, sole, back, hosel, shaft, grip<br>
<b>Outcome</b> · normal, top, thin, sky, shank, whiff, other</p>
<p>Save your edited CSV separately. Nothing on this page sends evidence back to the model.</p></details>"##;
fn bounds(x: f64, y: f64, d: f64) -> [usize; 4] {
    let clamp = |n: f64, max: usize| n.round().clamp(0., max as f64) as usize;
    [
        clamp(x - 6. * d, WIDTH),
        clamp(y - 10. * d, HEIGHT),
        clamp(x + 6. * d, WIDTH),
        clamp(y + 6. * d, HEIGHT),
    ]
}
fn crop(image: &[u8], [left, top, right, bottom]: [usize; 4], path: &Path) -> Result<()> {
    if image.len() != AREA || right <= left || bottom <= top || right > WIDTH || bottom > HEIGHT {
        return Err("invalid review crop".into());
    }
    let mut data = Vec::with_capacity((right - left) * (bottom - top));
    for y in top..bottom {
        data.extend_from_slice(&image[y * WIDTH + left..y * WIDTH + right]);
    }
    let mut encoder = png::Encoder::new(
        std::io::BufWriter::new(fs::File::create_new(path)?),
        (right - left) as u32,
        (bottom - top) as u32,
    );
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&data)?;
    writer.finish()?;
    Ok(())
}

pub fn frames(field_root: &Path, input: &Path, out: &Path) -> Result<()> {
    let bytes = fs::read(input)?;
    let data: Value = serde_json::from_slice(&bytes)?;
    let ids = field::main_ids(field_root)?;
    if data["shots"].as_object().map(|s| s.len()) != Some(ids.len()) {
        return Err("expected the complete historical Main replay".into());
    }
    let shots = rows(&data, &sha(&bytes))?;
    run(input, out, None)?;
    let mut html = START.to_owned();
    html.push_str("<div id=\"index\">");
    for id in &ids {
        write!(html, r##"<a href="#s{id}">{id}</a>"##)?;
    }
    html.push_str("</div></header>");
    for id in ids {
        let w = field::main_load(field_root, &id)?
            .pop()
            .ok_or("missing clip")?;
        let p = &data["shots"][&id]["marked"];
        if p["trigger_s"] != w.trigger_s
            || p["address"] != json!(w.address)
            || p["observations"]["setup"]["frame_times_s"] != json!(w.times)
            || p["observations"]["setup"]["camera"] != w.camera
        {
            return Err("mismatched shot, setup or trigger".into());
        }
        let row = shots
            .iter()
            .find(|r| r.note.shot == id)
            .ok_or("missing review shot")?;
        let ij = w
            .times
            .iter()
            .position(|&t| t == 0.)
            .filter(|&i| i >= 3 && i + 1 < w.times.len())
            .ok_or("incomplete marked window")?;
        let [x, y, d] = w.address;
        let roi = bounds(x, y, d);
        let label = row.model.map_or_else(
            || "No location estimate".to_owned(),
            |[x, y]| format!("Estimated (x, y) · {x:+.1}, {y:+.1} mm"),
        );
        write!(
            html,
            r#"<section id="s{id}"><h2>Shot {id}</h2><div class="label">{label} &nbsp; · &nbsp; Physical surface unconfirmed</div><div class="gallery">"#
        )?;
        for i in ij - 3..=ij + 1 {
            let name = format!("shot-{id}-{i}.png");
            crop(&w.frames[i * AREA..(i + 1) * AREA], roi, &out.join(&name))?;
            let time = 1000. * w.times[i];
            write!(
                html,
                r#"<figure><a href="{name}"><img loading="lazy" src="{name}" alt="Shot {id} at {time:+.2} ms"></a><figcaption>{time:+.2} ms</figcaption></figure>"#
            )?;
        }
        html.push_str("</div></section>");
    }
    html.push_str("<footer><a href=\"#top\">Back to shot list</a></footer></html>");
    fs::write(out.join("index.html"), html)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_the_search_window_and_clips_only_at_the_sensor() {
        assert_eq!(bounds(490., 480., 40.), [250, 80, 730, 720]);
        assert_eq!(bounds(120., 300., 50.), [0, 0, 420, 600]);
    }
}
