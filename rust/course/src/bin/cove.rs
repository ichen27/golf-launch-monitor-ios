//! Build and review the Cypress Cove comparison without changing game assets.
use dimple_course::{
    cove::{
        camera,
        media::{self, Mode, Overlay},
        review,
    },
    Result,
};
use std::path::Path;
const USAGE:&str="cove tracks OUT | review OUT | assemble OUT TRACKS check|movie|export | publish SOURCE OUT TRACKS | encode UNITY UNREAL OUT --finishes DIR [--overlay both|unity] [--check FRAME...|--stills-only]";
fn encode(unity: &str, unreal: &str, out: &str, args: &[String]) -> Result<()> {
    let mut overlay = Overlay::Both;
    let mut mode = Mode::Movie;
    let mut textures = None;
    let mut args = args.iter().map(String::as_str).peekable();
    while let Some(flag) = args.next() {
        match flag {
            "--finishes" => textures = Some(args.next().ok_or(USAGE)?),
            "--overlay" => {
                overlay = match args.next() {
                    Some("both") => Overlay::Both,
                    Some("unity") => Overlay::Unity,
                    _ => return Err(USAGE.into()),
                }
            }
            "--stills-only" if matches!(mode, Mode::Movie) => mode = Mode::Stills,
            "--check" if matches!(mode, Mode::Movie) => {
                let mut ids = vec![];
                while let Some(n) = args.next_if(|s| !s.starts_with("--")) {
                    let n = n.parse::<usize>()?;
                    if n >= camera::COUNT {
                        return Err("Camera frame outside 0..264".into());
                    }
                    ids.push(n);
                }
                if ids.is_empty() {
                    return Err(USAGE.into());
                }
                mode = Mode::Check(ids);
            }
            _ => return Err(USAGE.into()),
        }
    }
    media::encode(
        Path::new(unity),
        Path::new(unreal),
        Path::new(out),
        Path::new(textures.ok_or(USAGE)?),
        overlay,
        mode,
    )
}
fn main() -> Result<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    match args.as_slice() {
        [op] if op == "--help" => {
            println!("{USAGE}");
            Ok(())
        }
        [op, out] if op == "tracks" => camera::write_tracks(Path::new(out)),
        [op, out] if op == "review" => review::inspect(Path::new(out)),
        [op, out, tracks, action] if op == "assemble" => {
            review::assemble(Path::new(out), Path::new(tracks), action)
        }
        [op, source, out, tracks] if op == "publish" => {
            media::deliver(Path::new(source), Path::new(out), Path::new(tracks))
        }
        [op, unity, unreal, out, options @ ..] if op == "encode" => {
            encode(unity, unreal, out, options)
        }
        _ => Err(USAGE.into()),
    }
}
