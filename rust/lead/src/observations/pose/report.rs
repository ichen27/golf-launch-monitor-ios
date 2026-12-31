use serde_json::{json, Value};
use std::collections::BTreeSet;

fn mean(v: &[f64]) -> Option<f64> {
    (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
}
fn quantile(a: &[f64], p: f64) -> Option<f64> {
    (!a.is_empty()).then(|| a[(p * a.len() as f64).ceil() as usize - 1])
}

fn metrics(name: &str, rows: &[&Value]) -> Value {
    let data: Vec<_> = rows
        .iter()
        .filter(|r| r["name"] == name && r["has_reference"] == true)
        .collect();
    let field = |k: &str| {
        data.iter()
            .filter_map(|r| r[k].as_f64())
            .map(f64::abs)
            .collect::<Vec<_>>()
    };
    let mut errors = field("error_mm");
    errors.sort_by(f64::total_cmp);
    let mut pos = field("position_mm");
    pos.sort_by(f64::total_cmp);
    json!({"name":name,"n":data.len(),"reads":errors.len(),"within":errors.iter().filter(|&&x|x<=5.).count(),
        "mean_mm":mean(&errors),"median_mm":quantile(&errors,0.5),"p90_mm":quantile(&errors,0.9),
        "poses":pos.len(),"position_mm":mean(&pos),"position_p90_mm":quantile(&pos,0.9),
        "rotation_deg":mean(&field("rotation_deg")),"time_mae_ms":mean(&field("timing_error_ms")),
        "sample_position_mm":mean(&field("sample_mm")),"sample_rotation_deg":mean(&field("sample_deg")),
        "depth_mm":mean(&field("depth_mm")),"transverse_mm":mean(&field("transverse_mm")),
        "sample_depth_mm":mean(&field("sample_depth_mm")),"sample_transverse_mm":mean(&field("sample_transverse_mm")),
        "nine_landmarks":data.iter().filter(|r|r["points_last"]==9).count(),
        "surfaces_correct":data.iter().filter(|r|r["surface_match"]==true).count(),
        "two_frame":data.iter().filter(|r|r["frames_fit"]==2).count(),
        "six_landmarks":data.iter().filter(|r|r["points_last"]==6).count()})
}

pub fn summary(mount: &str, cases: &[Value]) -> Value {
    let select = |filter: fn(&Value) -> bool| {
        cases
            .iter()
            .filter(|c| filter(c))
            .flat_map(|c| c["trials"].as_array().into_iter().flatten())
            .collect::<Vec<_>>()
    };
    let all = select(|_| true);
    let table = |rows: &[&Value]| {
        [
            "aligned",
            "forecast",
            "quarter_pixel",
            "one_pixel",
            "shaft_bands",
            "rim_only",
            "center",
        ]
        .map(|name| metrics(name, rows))
    };
    let lags = (1..=4)
        .map(|lag| {
            let subset = all
                .iter()
                .copied()
                .filter(|r| r["lag"] == lag)
                .collect::<Vec<_>>();
            json!({"ms_before":lag as f64/0.96,"forecast":metrics("forecast",&subset)})
        })
        .collect::<Vec<_>>();
    let distinct = |k: &str| {
        cases
            .iter()
            .filter_map(|c| c["case"][k].as_str())
            .collect::<BTreeSet<_>>()
            .len()
    };
    json!({"schema":"lead-pose-summary-v1","synthetic_only":true,"mount":mount,
        "scenes":cases.len(),"groups":distinct("source_group"),"motions":distinct("motion"),
        "no_reference":cases.iter().filter(|c|c["surface"].is_null()).count(),
        "rows":table(&all),"phases":lags,
        "dev":table(&select(|c|c["case"]["split"]=="dev"&&c["case"]["diagnostic"]==false)),
        "diagnostic":table(&select(|c|c["case"]["diagnostic"]==true)),
        "edge":metrics("forecast",&select(|c|!c["surface"].is_null()&&c["surface"]!="face")),
        "iron":metrics("forecast",&select(|c|c["case"]["head"]=="pro241")),
        "wood":metrics("forecast",&select(|c|c["case"]["head"]!="pro241"))})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missed_strikes_count_but_unresolved_references_do_not() {
        let a = json!({"name":"test","has_reference":true,"error_mm":5.});
        let b = json!({"name":"test","has_reference":true,"position_mm":0.42});
        let c = json!({"name":"test","has_reference":false,"error_mm":0.});
        let r = metrics("test", &[&a, &b, &c]);
        assert_eq!(r["n"], 2);
        assert_eq!(r["within"], 1);
        assert_eq!(r["reads"], 1);
        assert_eq!(r["position_mm"], 0.42);
        assert!(r["rotation_deg"].is_null());
        assert_eq!(r["mean_mm"], 5.);
        assert!(metrics("absent", &[&a])["p90_mm"].is_null());
    }
}
