use super::{replay, Path, Result};
use crate::venue::read;

pub fn run(args: &[String]) -> Result<()> {
    let [movie, config, speed, elevation, direction] = args else {
        return Err("expected flight-residual MOVIE SETUP.json MPH ELEVATION DIRECTION".into());
    };
    let shot = [speed.parse()?, elevation.parse()?, direction.parse()?];
    let output = replay(Path::new(movie), &read(Path::new(config))?, shot)?;
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
