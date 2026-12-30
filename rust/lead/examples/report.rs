//! Private, self-contained field report. References never enter training.
use serde_json::Value;
use std::{fmt::Write as _, fs, path::Path};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn num(v: &Value) -> String {
    v.as_f64()
        .map(|x| format!("{x:.2}"))
        .unwrap_or_else(|| "—".to_string())
}
fn esc(x: &str) -> String {
    x.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
fn main() -> Result<()> {
    let root = std::env::args()
        .nth(1)
        .ok_or("expected private report directory")?;
    let root = Path::new(&root);
    let summary: Value = serde_json::from_slice(&fs::read(root.join("report.json"))?)?;
    let train: Value = serde_json::from_slice(&fs::read(root.join("training.json"))?)?;
    if train["sha256"] != summary["weights_sha256"] {
        return Err("mismatched training receipt".into());
    }
    let mut html = String::from(include_str!("report.html"));
    let mut csv=String::from("shot,mode,selected,reference_speed_mph,reference_launch_deg,reference_direction_deg,prior_speed_mph,prior_launch_deg,prior_direction_deg,speed_mph,launch_deg,direction_deg,speed_error_mph,launch_error_deg,direction_error_deg,pass,reference_club_mph,club_mph,reference_rpm,rpm,attack_deg,path_deg,face_deg,loft_deg,toe_mm,high_mm,axis_deg,carry_yd,trigger_vs_departure_ms,impact_vs_departure_ms,warning\n");
    let keys = ["ball_speed_mph", "launch_deg", "direction_deg"];
    let vals = |s: &Value| keys.map(|k| num(&s[k])).join("</td><td>");
    writeln!(html,"<p class='meta'>Frozen at {} · {} rendered training clips · {} development clips · {} projection sequences × 6</p>", &train["sha256"].as_str().ok_or("missing hash")?[..12],train["rendered_train"],train["rendered_dev"],train["projected_train"])?;
    for (lane,title,description) in [
        ("native","Same trigger","Uses the previous detector’s triggers and ball locks. Missed events count against both systems. The Rust decoder and treatment of dropped frames differ."),
        ("auto","Image trigger","Searches each known swing window for a departure using the supplied resting ball. This does not test continuous recording or automatic calibration."),
        ("marked","Known departure","Supplies the filmed departure and resting position to both methods. This isolates estimation from trigger misses.")]{
        let s=&summary["summary"][lane];
        writeln!(html,"<section id='{lane}'><h2>{title}</h2><p>{description}</p><p>{} events out of {} swings. The new system gained {} reads and lost {}.</p>",s["events"],s["attempts"],s["paired"]["gained"],s["paired"]["lost"])?;
        html.push_str("<div><table><tr><th>Method</th><th>Reads</th><th>Pass</th><th>Speed · mph</th><th>Launch · °</th><th>Direction · °</th></tr>");
        for (label,v) in [("Previous",&s["old"]),("Geometry only",&s["raw"]),("Four models",&s["new"]),("Previous · shared",&s["paired"]["old"]),("Four models · shared",&s["paired"]["new"])]{
            writeln!(html,"<tr><td>{label}</td><td>{}</td><td>{}</td><td>{}</td></tr>",v["reads"],v["pass"],keys.map(|k|num(&v[k]["mae"])).join("</td><td>"))?;
        }
        html.push_str("</table></div><details><summary>Errors, tails and label coverage</summary><div><table><tr><th>Quantity</th><th>References</th><th>Compared</th><th>Mean absolute</th><th>Median absolute</th><th>90th percentile</th><th>Bias</th></tr>");
        for (key,name) in [("ball_speed_mph","Ball speed · mph"),("launch_deg","Elevation · °"),("direction_deg","Direction · °"),("club_mph","Club speed · mph"),("attack_deg","Attack · °"),("path_deg","Path · °"),("face_deg","Face · °"),("loft_deg","Dynamic loft · °"),("toe_mm","Toe · mm"),("high_mm","Height · mm"),("spin_rpm","Spin prior · rpm"),("axis_deg","Spin axis prior · °"),("carry_yd","Still-air carry · yd"),("impact_minus_departure_ms","Contact vs departure · ms")]{
            let m=s["new"].get(key).or_else(||s["additional"].get(key)).unwrap_or(&s["timing"][key]);
            writeln!(html,"<tr><td>{name}</td><td>{}</td><td>{}</td><td>{}</td></tr>",m["labels"],m["n"],["mae","median","p90","bias"].map(|field|num(&m[field])).join("</td><td>"))?;
        }
        html.push_str("</table></div><p>Spin and strike are inferred. The reference clock marks filmed departure, which may follow physical contact. Carry measures radial distance at first landing on level ground without wind. Lateral landing error is unavailable.</p></details><details><summary>All 80 swings</summary><div><table><tr><th>Shot</th><th>Selected club</th><th>Speed · mph</th><th>Launch · °</th><th>Direction · °</th><th>Δ mph</th><th>Δ launch · °</th><th>Δ direction · °</th><th>Result</th></tr>");
        for (id,shot) in summary["shots"].as_object().ok_or("shots")?{
            let a=&shot[lane];
            let n=&a["new"];
            let selected=shot["club_selected"].as_str().unwrap_or("");
            if !selected.chars().all(|c|c.is_ascii_alphanumeric()||" -_".contains(c)){return Err("unexpected club label".into());}
            let warn=shot["flags"].as_array().is_some_and(|v|!v.is_empty());
            let status=match n["pass"].as_bool(){Some(true)=>"Pass",Some(false)=>"Miss",None=>"No read"};
            writeln!(html,"<tr><td>{}{}</td><td>{}</td><td>{}</td><td>{}</td><td>{status}</td></tr>",esc(id),if warn{"*"}else{""},esc(selected),vals(&n["estimate"]),vals(&n["error"]))?;
            let value=|v:&Value|v.as_f64().map(|x|format!("{x:.6}")).unwrap_or_default();
            let mut row=vec![id.clone(),lane.into(),selected.into()];
            for src in [&shot["reference"],&a["old"]["estimate"],&n["estimate"],&n["error"]]{row.extend(keys.map(|k|value(&src[k])));}
            row.push(n["pass"].as_bool().map(|v|v.to_string()).unwrap_or_default());
            for key in ["club_mph","spin_rpm"]{row.extend([value(&shot["reference"][key]),value(&n["estimate"][key])]);}
            for k in ["attack_deg","path_deg","face_deg","loft_deg","toe_mm","high_mm","axis_deg","carry_yd"]{row.push(value(&a["additional"][k]["estimate"]));}
            row.extend([value(&a["trigger_minus_departure_ms"]),value(&a["impact_minus_departure_ms"]),warn.to_string()]);
            writeln!(csv,"{}",row.join(","))?;
        }
        html.push_str("</table></div><p>* TrackMan warning. Δ is the new estimate minus TrackMan. A dash indicates a missing estimate.</p></details></section>");
    }
    html.push_str("</main></body></html>");
    fs::write(root.join("Results.html"), html)?;
    fs::write(root.join("Swings.csv"), csv)?;
    Ok(())
}
