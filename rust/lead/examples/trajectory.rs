//! Public, unfitted trajectories for checking the event clock and environment.
use lead::flight::{trajectory, Conditions};

fn main() -> Result<(), String> {
    let launch = [158., 12., 0., 2650., 0.];
    for mut conditions in [
        Conditions::default(),
        Conditions {
            elevation_m: 1350.,
            slope: 0.0175,
            wind_mps: [-2., 3.],
            surface: "rough".into(),
            ..Default::default()
        },
        Conditions {
            net_m: Some(3.1),
            surface: "mat".into(),
            ..Default::default()
        },
    ] {
        conditions.tee_m = 0.035;
        let track = trajectory(None, launch, &conditions, 240)?;
        println!("{} {}", conditions.surface, track["summary"]);
        for event in track["events"].as_array().ok_or("missing events")? {
            println!(
                "{} {:.5} s",
                event["kind"],
                event["time_s"].as_f64().ok_or("missing time")?
            );
        }
    }
    Ok(())
}
