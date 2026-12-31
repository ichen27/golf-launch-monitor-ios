use super::*;
use crate::motion::{fk, read_body_range};
fn target(size: f64, arm: f64) -> (String, Body) {
    let mut rest = offsets().map(|d| d * size);
    rest[0].y = 0.91 * size;
    rest[8].x *= arm;
    let stage = format!(
        r#"#usda 1.0
(
    defaultPrim = "Actor"
    metersPerUnit = 1
    upAxis = "Y"
)
def SkelRoot "Actor"
{{
    def Skeleton "Body"
    {{
{}
    }}
}}
"#,
        output::skeleton(rest)
    );
    (stage, rest)
}
fn source() -> Result<String> {
    let roots = [V::new(0.1, 0.9, 0.2), V::new(0.2, 1., 0.1)];
    let world = [[M::IDENTITY; 21], [M::from_rotation_z(PI / 2.); 21]];
    output::stage(
        29.97,
        &world,
        &from_fn::<_, 2, _>(|i| positions(roots[i], &world[i])),
        &world.each_ref().map(local),
        &roots,
    )
}
#[test]
fn retarget_preserves_absolute_hips_and_target_proportions() -> Result<()> {
    let src = source()?;
    for (size, arm) in [(1., 1.), (1.18, 0.75)] {
        let (model, mut rest) = target(size, arm);
        let (layer, report) = bind::overlay(&model, &src, "../actor.usdc")?;
        assert_eq!(report["skeleton"], "/Actor/Body");
        assert_eq!(report["frames"], 2);
        assert!((number(&report["root_scale"])? - size).abs() < 1e-12);
        assert!(layer.contains("subLayers = [@../actor.usdc@]"));
        assert!(!layer.contains("/Swing"));
        assert!(layer.contains("timeCodesPerSecond = 29.97"));
        let frames = read_body_range(&layer, 0, 2)?;
        rest[0] = V::ZERO;
        for j in 1..21 {
            rest[j] += rest[PARENT[j]];
        }
        for t in [0., 0.5, 1.] {
            let poses = fk(&from_fn(|j| {
                let a = frames[0][j];
                let b = frames[1][j];
                crate::motion::Pose {
                    p: a.p.lerp(b.p, t),
                    q: a.q.slerp(b.q, t),
                }
            }));
            let hips = size * V::new(0.1 + 0.1 * t, 0.9 + 0.1 * t, 0.2 - 0.1 * t);
            for (v, p) in poses.iter().zip(rest) {
                assert!(v
                    .p
                    .abs_diff_eq(hips + M::from_rotation_z(t * PI / 2.) * p, 1e-6));
            }
        }
        #[cfg(target_os = "macos")]
        {
            let tmp = tempfile::tempdir().map_err(error)?;
            let root = tmp.path();
            let actor = root.join("actor.usdc");
            let motion = root.join("motion.usdc");
            let out = root.join("motion/bound.usdc");
            export::save(&actor, &model)?;
            export::save(&motion, &src)?;
            let saved = fs::read(&actor).map_err(error)?;
            for f in [&actor, &motion] {
                assert!(bind::bind_clip(&actor, &motion, f).is_err());
            }
            bind::bind_clip(&actor, &motion, &out)?;
            assert!(bind::bind_clip(&actor, &motion, &out).is_err());
            assert_eq!(saved, fs::read(&actor).map_err(error)?);
            let check = crate::pilot::tool::usdcat(&out, None)?;
            assert!(check.contains("../actor.usdc"));
        }
    }
    Ok(())
}
#[test]
fn incompatible_character_rejected_before_output() -> Result<()> {
    let src = source()?;
    let (model, mut rest) = target(1., 1.);
    rest[1].y *= -1.;
    let bad = model.replace(&output::skeleton(target(1., 1.).1), &output::skeleton(rest));
    for s in [
        bad,
        model.replace("Hips/Spine/Chest", "Hips/Spine/Order"),
        model.replacen("((1,0,0,0)", "((0,1,0,0)", 1),
        model.replacen("0.91,", "0.95,", 1),
        model.replace("\"Y\"", "\"Z\""),
    ] {
        assert!(bind::overlay(&s, &src, "model.usdc").is_err());
    }
    Ok(())
}
