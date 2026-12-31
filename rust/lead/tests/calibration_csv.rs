use serde_json::{json, Value};
use std::{fs, process::Command};
#[test]
fn preserve_quoted_cells_and_fail_on_missing_columns() -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let csv = temp.path().join("two shots.csv");
    fs::write(&csv,"\u{feff}id,angle,details,angle\r\n1,12,\"left, then\r\nright\",14\r\n2,11,\"a \"\"quote\"\"\"\r\n3,,,\r\n")?;
    let project = |cols: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_lead"))
            .arg("calibration-csv")
            .arg(&csv)
            .args(cols)
            .output()
    };
    let output = project(&["id", "details", "angle"])?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout)?,
        json!([
            {"id":"1","details":"left, then\r\nright","angle":"14"},
            {"id":"2","details":"a \"quote\"","angle":null},
            {"id":"3","details":"","angle":""}
        ])
    );
    assert!(!project(&["other"])?.status.success());
    assert!(!project(&[])?.status.success());
    Ok(())
}

#[test]
fn course_passes_the_complete_export_schema_to_lead() -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let csv = temp.path().join("launch export.csv");
    fs::write(&csv,concat!("\u{feff}shot_key,activity_date_et,activity,club,player_dexterity,reduced_accuracy,",
        "club_speed_mph,dynamic_loft_deg,attack_angle_deg,face_angle_deg,club_path_deg,impact_offset_mm,",
        "impact_height_mm,ball_speed_mph,launch_angle_deg,launch_direction_deg,spin_rate_rpm,spin_axis_deg,carry_yd,carry_side_yd\n",
        "\"shot,1\",2026-12-25,Virtual range,7i,right,false,83,24,-3,1,2,3,4,116,21,2,6100,-1,165,-4\n"))?;
    let output=Command::new("node")
        .env("DIMPLE_LEAD",env!("CARGO_BIN_EXE_lead"))
        .current_dir(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../course"))
        .args(["--input-type=module","--eval","import {historicalCsv} from './engine/calibrate.js'; console.log(JSON.stringify(historicalCsv(process.argv[1])))"])
        .arg(&csv).output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let rows: Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(rows[0]["shot_key"], "shot,1");
    assert_eq!(rows[0]["carry_side_yd"], "-4");
    assert_eq!(rows[0].as_object().unwrap().len(), 20);
    Ok(())
}
