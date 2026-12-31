//! USDA overrides keep the native venue and animation assets immutable.
use super::*;
use std::fmt::Write;

fn xyz([x, y, z]: [f64; 3]) -> String {
    format!("({x}, {y}, {z})")
}
fn matrix(m: DMat4) -> String {
    let rows = m
        .to_cols_array_2d()
        .map(|[x, y, z, w]| format!("({x}, {y}, {z}, {w})"));
    format!("({})", rows.join(", "))
}

/// The captured divot belongs to the reference motion. Hold each animated
/// response mesh at its address value instead of replaying that motion.
pub(crate) fn address(package: &Path) -> Result<String> {
    let src = tool::usdcat(
        &package.join("Release/Fairway/Views.usda"),
        Some("/World/Venue/Set/Response"),
    )?;
    let mut out = String::from("over \"Response\" {\n");
    let mut n = 0;
    for part in src.split("def Mesh \"").skip(1) {
        let (name, body) = part.split_once('"').ok_or("invalid turf mesh")?;
        let Some((_, values)) = body.split_once("point3f[] points.timeSamples = {") else {
            continue;
        };
        let (tick, points) = values
            .trim_start()
            .lines()
            .next()
            .and_then(|s| s.split_once(':'))
            .ok_or("missing turf sample")?;
        if tick.parse::<f64>().map_err(err)? < 320.
            || !points.starts_with(" [")
            || !points.ends_with("],")
        {
            return Err("expected address before the first turf change".into());
        }
        writeln!(
            out,
            "over \"{name}\" {{\npoint3f[] points = {}\n}}",
            points.trim_end_matches(',')
        )
        .map_err(err)?;
        n += 1;
    }
    if n != 7 {
        return Err("incomplete fairway response".into());
    }
    out.push_str("}\n");
    Ok(out)
}

// These intensities correspond to the lights in the hash-pinned release.
pub(crate) fn venue(out: &mut String, venue: &str, level: f64, turf: &str) -> Result<()> {
    let lights: &[(&str, f64)] = match venue {
        "Fairway" | "Range" => &[("Sun", 1590.), ("Sky", 5980.)],
        "Bay" => &[
            ("Hitting_spot", 172500.),
            ("Screen_bounce", 2800.),
            ("Camera_fill", 3175.),
            ("Rim_001", 12700.),
        ],
        "Home" => &[
            ("Ceiling_softbox", 16100.),
            ("Ceiling_softbox_001", 11025.),
            ("Ceiling_softbox_002", 8330.),
        ],
        _ => return Err("bad lighting venue".into()),
    };
    out.push_str("over \"Venue\" {\nover \"Set\" {\n");
    if venue == "Fairway" {
        out.push_str(turf);
    }
    let indoor = matches!(venue, "Home" | "Bay");
    if indoor {
        out.push_str("over \"Lights\" {\n");
    }
    for (name, power) in lights {
        writeln!(
            out,
            "over \"{name}\" {{\nfloat inputs:intensity = {}\n}}",
            power * level
        )
        .map_err(err)?;
    }
    if indoor {
        out.push_str("}\n");
    }
    if venue == "Home" {
        writeln!(
            out,
            r#"over "Objects" {{
    def Cube "Padded_practice_wall" {{
        color3f[] primvars:displayColor = [(0.028, 0.07, 0.052)]
        double size = 1
        float3 xformOp:scale = {}
        double3 xformOp:translate = {}
        uniform token[] xformOpOrder = ["xformOp:translate", "xformOp:scale"]
    }}
}}"#,
            xyz(flight::HOME_WALL_SIZE),
            xyz(flight::HOME_WALL_CENTER)
        )
        .map_err(err)?;
    }
    out.push_str("}\n}\n");
    Ok(())
}

impl Scene {
    fn cameras(&self, out: &mut String) -> Result<()> {
        let [right, up, forward] = <[[f64; 3]; 3]>::deserialize(&self.cam["matrix"])
            .map_err(err)?
            .map(V::from_array);
        let eye = V::from_array(self.origin) + vec3(&self.cam["eye"])? * SIGN;
        let m = DMat4::from_cols(
            (right * SIGN).extend(0.),
            (up * SIGN).extend(0.),
            (-forward * SIGN).extend(0.),
            eye.extend(1.),
        );
        for name in ["Behind", "Trail", "Lead"] {
            writeln!(
                out,
                r#"over "{name}" {{
    float focalLength = {}
    float fStop = 0
    float horizontalAperture = 36
    float verticalAperture = 20.25
    matrix4d xformOp:transform = {}
}}"#,
                36. * num(&self.cam["focal"])? / 960.,
                matrix(m)
            )
            .map_err(err)?;
        }
        Ok(())
    }
    fn props(&self, out: &mut String) -> Result<()> {
        let origin = V::from_array(self.origin);
        let tee = num(&self.spec["conditions"]["tee_m"])?;
        out.push_str("def Xform \"PropsClip\" {\n");
        if tee > 0. {
            writeln!(
                out,
                r#"def Cylinder "Tee" {{
    double height = {tee}
    double radius = 0.003
    double3 xformOp:translate = {}
    uniform token[] xformOpOrder = ["xformOp:translate"]
}}"#,
                xyz((origin + V::Z * tee * 0.5).to_array())
            )
            .map_err(err)?;
        }
        for i in 0..self.spec["seed"].as_u64().ok_or("missing seed")? % 3 {
            let pos = origin + V::new(-0.18 - 0.08 * i as f64, -0.18 - 0.05 * i as f64, RADIUS);
            writeln!(
                out,
                r#"def Sphere "Spare{i}" (prepend apiSchemas = ["MaterialBindingAPI"]) {{
    rel material:binding = </World/BallPaint>
    double radius = {RADIUS}
    double3 xformOp:translate = {}
    uniform token[] xformOpOrder = ["xformOp:translate"]
}}"#,
                xyz(pos.to_array())
            )
            .map_err(err)?;
        }
        out.push_str("}\n");
        Ok(())
    }
    fn motion_samples(&self, out: &mut String) -> Result<()> {
        let mut ticks = vec![310.];
        ticks.extend((324..=350).map(f64::from));
        for t in list(&self.path["times_s"])?.iter().map(num).chain(
            list(&self.path["events"])?
                .iter()
                .map(|e| num(&e["time_s"])),
        ) {
            let tick = HIT + t? * FPS;
            if tick > HIT && tick < 350. {
                ticks.push(tick);
            }
        }
        ticks.sort_by(f64::total_cmp);
        ticks.dedup();
        for tick in ticks {
            let ball = V::from_array(self.ball((tick - HIT) / FPS)?);
            writeln!(
                out,
                "    {tick}: {},",
                xyz((V::from_array(self.origin) + SIGN * ball).to_array())
            )
            .map_err(err)?;
        }
        Ok(())
    }
    pub(super) fn layer(&self, pilot: &Pilot, dir: &Path) -> Result<String> {
        let id = archive::identifier(&self.spec["motion_id"])?;
        let place = string(&self.spec["venue"])?;
        let view = package::relative(
            dir,
            &pilot.package.join("Release").join(place).join("Views.usda"),
        )?;
        let motion = package::relative(
            dir,
            &pilot.package.join("Variants").join(format!("{id}.usdc")),
        )?;
        let mut out = format!(
            r#"#usda 1.0
(
    endTimeCode = 350
    framesPerSecond = 240
    metersPerUnit = 1
    startTimeCode = 310
    subLayers = [@{view}@]
    timeCodesPerSecond = 240
    upAxis = "Z"
)
over "World" {{
over "Actor" (active = false) {{}}
over "ShotBall" {{
    token visibility = "inherited"
    double3 xformOp:translate.timeSamples = {{
"#
        );
        self.motion_samples(&mut out)?;
        out.push_str("    }\n}\nover \"BallPaint\" {\nover \"Surface\" {\ncolor3f inputs:diffuseColor = (0.96, 0.96, 0.96)\n}\n}\n");
        self.cameras(&mut out)?;
        venue(&mut out, place, num(&self.spec["level"])?, &pilot.turf)?;
        writeln!(
            out,
            r#"def Xform "PlayerClip" {{
    matrix4d xformOp:transform = {}
    uniform token[] xformOpOrder = ["xformOp:transform"]
    over "Golfer" (prepend references = @{motion}@</Golfer>) {{}}
    over "Equipment" (prepend references = @{motion}@</Equipment>) {{}}
}}"#,
            matrix(self.mount)
        )
        .map_err(err)?;
        self.props(&mut out)?;
        out.push_str("}\n");
        Ok(out)
    }
}
