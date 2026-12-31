use super::*;
use crate::{
    local::geometry::{numbers, vector},
    venue::{check, VIEWS},
};

fn shot() -> Value {
    json!({"fps":240,"impact":324,"ball_m":[0.02,RADIUS,0.79],"velocity_mps":[36.,12.,2.]})
}
#[test]
fn shared_clock_and_range_placement() -> Result<()> {
    let keys = check::ticks(false);
    assert_eq!(keys.len(), 74);
    assert_eq!(keys[40], 324.);
    assert_eq!(keys[73], 588.);
    let p = placement(&shot())?;
    assert!((p.determinant() - 1.).abs() < 1e-12);
    assert_eq!(p.transform_vector3(V::Y), V::X);
    assert_eq!(
        p.transform_point3(RADIUS * V::Z),
        TO_STAGE * point(&shot()["ball_m"])?
    );
    Ok(())
}
#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "requires native OpenUSD")]
fn four_venue_composition_uses_one_actor_and_one_clock() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let shot = shot();
    save(
        &root.join("Rig/Actor.usda"),
        "#usda 1.0\n(\n    defaultPrim = \"PlayerIron\"\n)\ndef Xform \"PlayerIron\"\n{\n}\n",
    )?;
    motion(root, &shot)?;
    for (name, paint) in PAINTS {
        let folder = root.join(name);
        save(&folder.join("Set.usdc"), &world("", false))?;
        let files = compose(root, name, &shot)?;
        for key in ["Rig/Actor.usda", "Motion.usda"] {
            assert!(files.as_array().unwrap().iter().any(|s| s == key));
        }
        let flat = usdcat(&folder.join("Views.usda"), Some("/"))?;
        let nodes = prims(&flat)?;
        let find = |id: &str| {
            nodes
                .iter()
                .find(|n| n.path == id)
                .ok_or_else(|| format!("missing {id}"))
        };
        for key in VIEWS {
            let cam = find(&format!("/World/{key}"))?;
            assert_eq!(cam.kind, "Camera");
            assert_eq!(cam.get("horizontalAperture")?.parse::<f64>()?, 36.);
        }
        let color = vector::<3>(find("/World/BallPaint/Surface")?.get("inputs:diffuseColor")?)?;
        assert!(V::from_array(paint).abs_diff_eq(V::from_array(color), 1e-6));
        let ball = find("/World/ShotBall")?;
        assert_eq!(ball.get("radius")?.parse::<f64>()?, RADIUS);
        assert_eq!(
            ball.samples.contains_key("visibility.timeSamples"),
            matches!(name, "Home" | "Bay")
        );
        for k in [4, 324, 332, 340] {
            let samples = ball.samples["xformOp:translate.timeSamples"];
            let p = samples
                .lines()
                .find_map(|s| {
                    s.trim()
                        .strip_prefix(&format!("{}:", if k < 324 { 0 } else { k }))
                })
                .ok_or("missing ball sample")?;
            let xyz = numbers::<f64>(p)?;
            assert!(V::from_slice(&xyz)
                .abs_diff_eq(TO_STAGE * ball_at(&shot, k as f64, None)?.unwrap(), 1e-8));
        }
    }
    Ok(())
}
