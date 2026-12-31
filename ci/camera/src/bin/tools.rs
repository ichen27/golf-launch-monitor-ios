//! JSON checks shared by the hosted and local runs of ci/mat-scan.sh.
//! This executable has no access to the controller or its GitHub credentials.
use serde_json::{json, Value};
use std::io::{self, Read};

fn check(args: &[String], data: &Value) -> Result<String, String> {
    match args {
        [op] if op == "summary" => {
            let passed = data["passedTests"].as_u64().ok_or("missing pass count")?;
            if passed < 100
                || data["totalTestCount"].as_u64() != Some(passed)
                || ["failedTests", "skippedTests"]
                    .iter()
                    .any(|k| data.get(k).is_some_and(|x| x.as_u64() != Some(0)))
            {
                return Err(format!(
                    "expected at least 100 passes, no skips or failures, got {passed} passes"
                ));
            }
            Ok(format!("Camera tests passed: {passed}"))
        }
        [op, id, view] if op == "check-extractor" => {
            if !matches!(view.as_str(), "lead" | "trail" | "close")
                || data != &json!({"id":id,"position":view})
            {
                return Err(
                    "missing video invented features or changed its identifier or position".into(),
                );
            }
            Ok(String::new())
        }
        [op] if op == "device" => {
            // simctl lists runtimes in installation order. Preserve its JSON key order.
            let mut fallback = None;
            for (runtime, list) in data["devices"]
                .as_object()
                .ok_or("missing simulators")?
                .iter()
                .rev()
            {
                if !runtime.contains(".iOS-") {
                    continue;
                }
                for d in list.as_array().ok_or("invalid simulator list")? {
                    let Some(name) = d["name"].as_str().filter(|s| s.starts_with("iPhone")) else {
                        continue;
                    };
                    let id = d["udid"]
                        .as_str()
                        .filter(|s| {
                            !s.is_empty()
                                && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                        })
                        .ok_or("invalid simulator ID")?;
                    if name == "iPhone 17" {
                        return Ok(id.to_owned());
                    }
                    fallback.get_or_insert(id);
                }
            }
            fallback
                .map(str::to_owned)
                .ok_or_else(|| "install an iOS runtime with an iPhone simulator".into())
        }
        _ => Err("expected summary, device, or check-extractor ID POSITION".into()),
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if let [mode, root, resources] = args.as_slice() {
        if mode == "stage" {
            let env = std::env::vars_os()
                .filter_map(|(k, v)| Some((k.into_string().ok()?, std::path::PathBuf::from(v))))
                .collect();
            return dimple_camera_ci::models::stage(
                std::path::Path::new(root),
                std::path::Path::new(resources),
                &env,
            );
        }
    }
    let mut data = Vec::new();
    io::stdin()
        .lock()
        .take(8 * 1024 * 1024 + 1)
        .read_to_end(&mut data)?;
    if data.len() > 8 * 1024 * 1024 {
        return Err("oversized camera result".into());
    }
    let line = check(&args, &serde_json::from_slice(&data)?)?;
    if !line.is_empty() {
        println!("{line}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn summary_requires_complete_suite() {
        let args = ["summary".into()];
        for data in [
            json!({"passedTests":99,"totalTestCount":99}),
            json!({"passedTests":101,"totalTestCount":102}),
            json!({"passedTests":100,"totalTestCount":100,"skippedTests":1}),
            json!({"passedTests":100,"totalTestCount":100,"failedTests":1}),
            json!({}),
        ] {
            assert!(check(&args, &data).is_err());
        }
        assert_eq!(
            check(&args, &json!({"passedTests":103,"totalTestCount":103})).unwrap(),
            "Camera tests passed: 103"
        );
    }
    #[test]
    fn no_features_or_changed_identity_for_missing_movies() {
        for name in ["lead", "trail", "close"] {
            let args = ["check-extractor".into(), "id".into(), name.into()];
            assert!(check(&args, &json!({"id":"id","position":name})).is_ok());
            assert!(check(&args, &json!({"id":"id","position":name,"feature":[] })).is_err());
            assert!(check(&args, &json!({"id":"other","position":name})).is_err());
        }
    }
    #[test]
    fn prefer_exact_model_then_first_iphone_in_last_runtime() {
        let args = ["device".into()];
        let mut rows = json!({"devices":{"sim.iOS-Z":[{"name":"iPhone 17","udid":"old"}],
            "sim.iOS-A":[{"name":"iPad"},{"name":"iPhone 16","udid":"new"}],
            "sim.watchOS":[{"name":"iPhone 17","udid":"bad"}]}});
        assert_eq!(check(&args, &rows).unwrap(), "old");
        rows["devices"]["sim.iOS-Z"][0]["name"] = json!("iPhone 15");
        assert_eq!(check(&args, &rows).unwrap(), "new");
        assert!(check(&args, &json!({"devices":{}})).is_err());
    }
}
