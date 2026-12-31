use super::*;
use crate::video_club::{assets::make_character, export::write, rig::positions};
use glam::DMat3;

#[test]
fn inclusive_ranges_and_relative_milliseconds() {
    let clock = Clock { hit: 20, fps: 200. };
    assert!(clock.runs(&BTreeSet::new()).is_empty());
    let result = clock.runs(&BTreeSet::from([23, 17, 21, 20, 20]));
    assert_eq!(
        result
            .iter()
            .map(|r| r["keys"].as_u64().unwrap())
            .collect::<Vec<_>>(),
        [1, 2, 1]
    );
    assert_eq!(result[0]["first"], json!({"key":17,"ms":-15.}));
    assert_eq!(result[1]["last"], json!({"key":21,"ms":5.}));
}

#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "requires native OpenUSD")]
fn crossings_are_findings_but_clock_mismatch_is_fatal() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    let model = dir.join("body.usdc");
    make_character(&model, "blue", false)?;
    let tool = dir.join("tool.usda");
    let triangle = |name: &str, z: f64| {
        format!(
            r#"        def Mesh "{name}"
        {{
            point3f[] points = [(0,-0.06,{}),(0,0.06,{}),(0,0,{})]
            int[] faceVertexCounts = [3]
            int[] faceVertexIndices = [0,1,2]
        }}"#,
            z - 0.08,
            z - 0.08,
            z + 0.08
        )
    };
    fs::write(
        &tool,
        format!(
            r#"#usda 1.0
(
    defaultPrim = "Equipment"
)
def Xform "Equipment"
{{
    def Xform "Head"
    {{
{}
    }}
    def Xform "Shaft"
    {{
{}
{}
    }}
}}
"#,
            triangle("Face", -0.8),
            triangle("Hosel", -0.8),
            triangle("Butt", 0.1)
        ),
    )?;
    let world = [[DMat3::IDENTITY; 21]; 29];
    let joints: [crate::video_club::Body; 29] = std::array::from_fn(|k| {
        positions(V::new(if k == 28 { 0.01 } else { 0. }, 0.94, 0.), &world[k])
    });
    let mut centers = [V::new(2.7, 0.8, 0.9); 29];
    centers[23..25].fill(V::new(0.005, 1.23, 0.3));
    centers[13] = V::new(0.098, 0.55, 0.3);
    centers[26..].fill(V::new(3., 0.41, 0.9));
    write(
        &dir.join("animated/Iron.usdc"),
        &model,
        &tool,
        240.,
        &joints,
        &world,
        &centers,
        &[DMat3::IDENTITY; 29],
    )?;
    let shot =
        json!({"fps":240,"impact":26,"ball_m":[3.021335,0.41,0.1],"velocity_mps":[36.,12.8,0.]});
    fs::write(dir.join("shot.json"), serde_json::to_vec(&shot)?)?;
    let report = audit(dir)?;
    assert_eq!(report["keys"], 29);
    assert_eq!(report["shaft"]["exposed"]["keys"], 3);
    assert_eq!(
        report["shaft"]["by_region"]["torso"]["exposed"][0]["keys"],
        2
    );
    assert_eq!(
        report["shaft"]["by_region"]["legs"]["exposed"][0]["first"]["key"],
        13
    );
    assert!(
        report["wrist_offset"]["lead"]["max"]["mm"]
            .as_f64()
            .unwrap()
            > 1000.
    );
    let foot = &report["feet"]["lead"];
    for (metric, key) in [
        ("ankle_drift", "max"),
        ("toe_tip_horizontal_drift", "finish"),
    ] {
        assert!((foot[metric][key]["mm"].as_f64().unwrap() - 10.).abs() < 0.0005);
    }
    assert!((report["club_sole_floor"]["min"]["mm"].as_f64().unwrap() - 350.).abs() < 0.0005);
    assert_eq!(report["club_sole_floor"]["min"]["key"], 26);
    let ball = &report["contact"];
    assert_eq!(ball["tangent_at_strike"], true);
    assert!(ball["strike_gap_mm"].as_f64().unwrap().abs() < 1e-5);
    assert!(ball["before_min_mm"].as_f64().unwrap() > 0.);
    assert!(ball["after_min_mm"].as_f64().unwrap() > 0.);
    assert_eq!(ball["overlaps"], json!([]));
    fs::write(dir.join("shot.json"), br#"{"fps":30,"impact":26}"#)?;
    assert!(audit(dir).unwrap_err().to_string().contains("timing"));
    Ok(())
}

#[test]
#[ignore = "requires native OpenUSD and DIMPLE_IRON"]
fn archived_iron_nonblocking_report() -> Result<()> {
    let path = std::path::PathBuf::from(std::env::var("DIMPLE_IRON")?);
    let actual = audit(&path)?;
    let expected = read(&path.join("audit.json"))?;
    for key in [
        "/keys",
        "/impact",
        "/shaft/exposed",
        "/shaft/handle",
        "/shaft/distal",
        "/contact/overlaps",
        "/contact/sample_count",
        "/contact/tangent_at_strike",
    ] {
        assert_eq!(actual.pointer(key), expected.pointer(key), "{key}");
    }
    for key in [
        "/shaft/head_clearance/min/mm",
        "/club_sole_floor/min/mm",
        "/feet/lead/outsole_floor/min/mm",
        "/feet/trail/toe_tip_horizontal_drift/max/mm",
        "/contact/strike_gap_mm",
        "/contact/before_min_mm",
        "/contact/after_min_mm",
        "/forearm_to_palm/lead/max/degrees",
        "/forearm_to_palm/trail/impact_deg",
        "/wrist_offset/lead/max/mm",
        "/wrist_offset/trail/max/mm",
    ] {
        let value = |doc: &Value| doc.pointer(key).and_then(Value::as_f64).unwrap();
        let delta = (value(&actual) - value(&expected)).abs();
        assert!(
            delta < 0.003,
            "{key}: {} vs {}, shift {delta}",
            value(&actual),
            value(&expected)
        );
    }
    Ok(())
}

#[test]
fn palm_excludes_thumb_and_wrist_bend_uses_forearm_direction() -> Result<()> {
    let mut hands = crate::venue::variants::fingers::frame()?;
    let (sockets, axes) = palms(&hands)?;
    let names: Vec<String> = serde_json::from_value(hands["names"].clone())?;
    let index = |name: &str| names.iter().position(|v| v == name).unwrap();
    for (i, side) in ["Left", "Right"].into_iter().enumerate() {
        assert!((axes[i].length() - 1.).abs() < 1e-12 && axes[i].y > 0. && axes[i].z < 0.);
        for digit in ["Index", "Middle", "Ring", "Little"] {
            let at = |label: &str| {
                hands["xyz_m"][index(&format!("{side}{digit}{label}"))][1]
                    .as_f64()
                    .unwrap()
            };
            assert!(sockets[i].y < at("Base") && at("Base") < at("MCP"));
        }
    }
    hands["xyz_m"][index("RightThumbMCP")] = json!([3, 9, 8]);
    assert_eq!(palms(&hands)?, (sockets, axes));
    let angles = [0.27, -0.28, 0.30].map(|length| wrist_bend(axes[0] * length, axes[0]).unwrap());
    let measured = Clock { hit: 1, fps: 240. }.bend(&angles);
    assert_eq!(measured["over_90_keys"], 1);
    assert_eq!(measured["max"]["key"], 1);
    assert_eq!(measured["max"]["ms"], 0.);
    assert!(
        (measured["impact_deg"].as_f64().unwrap() - 180.).abs() < 1e-4
            && measured["finish_deg"].as_f64().unwrap().abs() < 1e-4
    );
    assert!(wrist_bend(V::ZERO, axes[0]).is_err());
    for digit in ["Index", "Middle", "Ring", "Little"] {
        hands["xyz_m"][index(&format!("Left{digit}MCP"))] = hands["xyz_m"][0].clone();
    }
    assert!(palms(&hands).is_err());
    Ok(())
}
