//! Encode the browser studio's JPEG timeline, retaining the two standalone loops.
use super::*;
use std::{
    io::Write,
    process::{Command, Stdio},
};
#[derive(serde::Deserialize)]
struct Item {
    name: String,
    repeat: usize,
}
fn plan(data: &Value) -> Result<(Vec<Item>, [usize; 2])> {
    let items: Vec<Item> = parse(data)?;
    let mut counts = [0_usize; 2];
    for item in &items {
        let (section, digits) = item
            .name
            .strip_suffix(".jpg")
            .and_then(|s| s.split_once('-'))
            .ok_or("invalid frame name")?;
        let i = match section {
            "grip" if counts[1] == 0 => 0,
            "swing" => 1,
            _ => return Err("expected grip followed by swing".into()),
        };
        if digits.len() != 4
            || !digits.bytes().all(|c| c.is_ascii_digit())
            || !(1..=120).contains(&item.repeat)
        {
            return Err("invalid frame name or duration".into());
        }
        counts[i] = counts[i]
            .checked_add(item.repeat)
            .ok_or("timeline too long")?;
    }
    if counts.contains(&0) {
        return Err("both grip and swing loops must be present".into());
    }
    Ok((items, counts))
}
pub(super) fn pipe(
    path: &Path,
    args: &[&str],
    write: impl FnOnce(&mut dyn Write) -> Result<()>,
) -> Result<()> {
    let mut process = Command::new("ffmpeg")
        .args(["-v", "error", "-n", "-threads", "2"])
        .args(args)
        .args([
            "-an",
            "-pix_fmt",
            "yuv420p",
            "-vcodec",
            "libx264",
            "-preset",
            "fast",
            "-threads",
            "2",
            "-crf",
            "15",
            "-movflags",
            "+faststart",
        ])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .map_err(error)?;
    let mut input = process.stdin.take().ok_or("missing ffmpeg pipe")?;
    let sent = write(&mut input);
    drop(input);
    let status = process.wait().map_err(error)?;
    sent?;
    if !status.success() {
        return Err(format!("ffmpeg failed encoding {}", path.display()));
    }
    Ok(())
}
pub fn encode(movie: &Path, root: &Path) -> Result<[usize; 2]> {
    let (items, [grip, swing]) = plan(&read(&root.join("timeline.json"))?)?;
    let outputs = [
        movie.to_owned(),
        movie.with_file_name("Grip.gif"),
        movie.with_file_name("Swing.gif"),
    ];
    if !movie
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("mp4"))
        || outputs.iter().any(|p| p.exists())
    {
        return Err("supply fresh MP4 and GIF outputs".into());
    }
    let tmp = tempfile::tempdir_in(
        movie
            .parent()
            .filter(|s| !s.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    )
    .map_err(error)?;
    let path = tmp.path().join("review.mp4");
    pipe(
        &path,
        &[
            "-f",
            "image2pipe",
            "-framerate",
            "30",
            "-vcodec",
            "mjpeg",
            "-i",
            "pipe:0",
        ],
        |sink| {
            for item in items {
                let jpg = fs::read(root.join(item.name)).map_err(error)?;
                for _ in 0..item.repeat {
                    sink.write_all(&jpg).map_err(error)?
                }
            }
            Ok(())
        },
    )?;
    let total = grip + swing;
    let files = [
        path,
        tmp.path().join("Grip.gif"),
        tmp.path().join("Swing.gif"),
    ];
    for (dest, start, end) in [(&files[1], 0, grip), (&files[2], grip, total)] {
        let graph=format!("trim=start_frame={start}:end_frame={end},setpts=PTS-STARTPTS,fps=15,scale=760:-1:flags=lanczos,split[s][p];[p]palettegen=max_colors=172:stats_mode=full[pal];[s][pal]paletteuse=dither=bayer:bayer_scale=4:diff_mode=rectangle");
        let status = Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-n",
                "-threads",
                "2",
                "-filter_complex_threads",
                "2",
                "-i",
            ])
            .arg(&files[0])
            .args(["-filter_complex", &graph, "-loop", "0"])
            .arg(dest)
            .status()
            .map_err(error)?;
        if !status.success() {
            return Err(format!("failed encoding {}", dest.display()));
        }
    }
    for (src, dst) in files.iter().zip(outputs) {
        fs::hard_link(src, dst).map_err(error)?
    }
    Ok([grip, swing])
}
pub fn run(args: &[String]) -> Result<()> {
    let [movie, root] = args else {
        return Err("swing-film OUTPUT.mp4 FRAMES".into());
    };
    let [grip, swing] = encode(Path::new(movie), Path::new(root))?;
    println!("Grip {grip}\nSwing {swing}\nVideo {}", grip + swing);
    Ok(())
}
#[test]
fn timeline_guards() {
    let a = json!([{"name":"grip-0000.jpg","repeat":5},{"name":"swing-0123.jpg","repeat":12}]);
    assert_eq!(plan(&a).unwrap().1, [5, 12]);
    for (key, value) in [
        ("name", json!("../grip-0000.jpg")),
        ("name", json!("grip-123.jpg")),
        ("repeat", json!(121)),
        ("repeat", json!(1.0)),
        ("repeat", json!(0)),
    ] {
        let mut bad = a.clone();
        bad[0][key] = value;
        assert!(plan(&bad).is_err());
    }
}
#[test]
#[ignore = "private browser frames and FFmpeg"]
fn archived_loops() -> Result<()> {
    let root = rig::pose::archive()?
        .0
        .ancestors()
        .nth(3)
        .ok_or("archive root")?
        .join("tmp/dimple-axis-1218");
    let folder = ["film", "film2", "filmtry", "filmtry2"]
        .iter()
        .map(|s| root.join(s))
        .find(|p| p.join("timeline.json").exists())
        .ok_or("missing timeline")?;
    let (items, _) = plan(&read(&folder.join("timeline.json"))?)?;
    let tmp = tempfile::tempdir().map_err(error)?;
    let dir = tmp.path();
    let mut timeline = vec![];
    for prefix in ["grip-", "swing-"] {
        for entry in items.iter().filter(|r| r.name.starts_with(prefix)).take(2) {
            fs::copy(folder.join(&entry.name), dir.join(&entry.name)).map_err(error)?;
            timeline.push(json!({"name":entry.name,"repeat":3}));
        }
    }
    fs::write(dir.join("timeline.json"), json!(timeline).to_string()).map_err(error)?;
    let movie = dir.join("review.mp4");
    assert_eq!(encode(&movie, dir)?, [6, 6]);
    for name in ["Grip.gif", "Swing.gif", "review.mp4"] {
        let command = Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-count_frames",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=nb_read_frames",
                "-of",
                "json",
            ])
            .arg(dir.join(name))
            .output()
            .map_err(error)?;
        if !command.status.success() {
            return Err(String::from_utf8_lossy(&command.stderr).into_owned());
        }
        let metadata: Value = serde_json::from_slice(&command.stdout).map_err(error)?;
        let count = metadata["streams"][0]["nb_read_frames"]
            .as_str()
            .ok_or("missing decoded frame count")?
            .parse::<usize>()
            .map_err(error)?;
        if name.ends_with("gif") {
            assert!((1..=3).contains(&count))
        } else {
            assert_eq!(count, 12)
        }
    }
    assert!(encode(&movie, dir).is_err());
    Ok(())
}
