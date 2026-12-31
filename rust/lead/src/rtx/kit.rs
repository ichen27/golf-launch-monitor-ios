//! Explicit local Kit service client. It cannot submit jobs to Farm or send
//! a request to a remote URL. The user supplies a running Kit on this host.
use super::*;
use std::{
    io::Write,
    process::{Command, Stdio},
};

fn request(port: u16, route: &str, data: Option<&Value>) -> Result<Value> {
    let mut command = Command::new("curl");
    command.args([
        "--disable",
        "--noproxy",
        "*",
        "--proto",
        "=http",
        "--silent",
        "--show-error",
        "--fail",
        "--connect-timeout",
        "10",
        "--max-time",
        "3600",
        "--max-filesize",
        "8388608",
        "--header",
        "Accept: application/json",
    ]);
    if data.is_some() {
        command
            .args([
                "--header",
                "Content-Type: application/json",
                "--data-binary",
                "@-",
            ])
            .stdin(Stdio::piped());
    }
    let mut child = command
        .arg(format!("http://127.0.0.1:{port}{route}"))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("native curl: {e}"))?;
    let mut sent = Ok(());
    if let Some(data) = data {
        sent = child
            .stdin
            .take()
            .ok_or("missing Kit request pipe")?
            .write_all(data.to_string().as_bytes());
    }
    let output = child.wait_with_output().map_err(err)?;
    sent.map_err(err)?;
    if !output.status.success() {
        return Err(format!(
            "local Kit {route} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    if output.stdout.is_empty() {
        return Ok(Value::Null);
    }
    serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("invalid Kit response to {route}: {e}"))
}

pub(crate) struct Service {
    port: u16,
    route: String,
}

impl Service {
    pub fn connect(port: u16) -> Result<Self> {
        if port == 0 {
            return Err("expected nonzero Kit port".into());
        }
        let api = request(port, "/openapi.json", None)?;
        let paths = api["paths"]
            .as_object()
            .ok_or("invalid Kit OpenAPI description")?;
        let mut offered = paths.iter().filter(|(k, v)| {
            k.starts_with('/')
                && k.ends_with("/render/run")
                && k.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'/' | b'-' | b'_'))
                && v["post"].is_object()
        });
        let (path, op) = offered
            .next()
            .ok_or("Kit did not advertise POST render.run")?;
        if offered.next().is_some() {
            return Err("ambiguous Kit render service".into());
        }
        let schema = &op["post"]["requestBody"]["content"]["application/json"]["schema"];
        let schema = match schema["$ref"].as_str() {
            Some(s) => s
                .strip_prefix('#')
                .and_then(|p| api.pointer(p))
                .ok_or("unresolved Kit schema")?,
            None => schema,
        };
        let props = &schema["properties"];
        if props.get("usd_file").is_none() || props.get("render_settings").is_none() {
            return Err("incompatible Kit render.run request".into());
        }
        Ok(Self {
            port,
            route: path.clone(),
        })
    }
    pub fn run(&self, args: &Value) -> Result<()> {
        let response = request(self.port, &self.route, Some(args))?;
        if response == false
            || response["success"] == false
            || !response["error"].is_null()
            || response["status"].as_str().is_some_and(|s| {
                matches!(
                    s.to_ascii_lowercase().as_str(),
                    "failed" | "error" | "cancelled"
                )
            })
        {
            return Err("local Kit reported a failed render".into());
        }
        Ok(())
    }
}
