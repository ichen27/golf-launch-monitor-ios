//! Evaluate only the newest owner-published commit status on the exact
//! proposed tree. Once admitted, failures cannot fall back to another runner.
use super::*;

pub(crate) trait Service {
    fn read(&mut self, path: &str) -> Result<Value>;
    fn tree(&self) -> Result<String>;
    fn now(&self) -> Duration;
    fn sleep(&mut self, d: Duration);
}

struct Hosted(Instant);
impl Service for Hosted {
    fn read(&mut self, path: &str) -> Result<Value> {
        Ok(serde_json::from_str(&output(&mut github(path), 15)?)?)
    }
    fn tree(&self) -> Result<String> {
        output(Command::new("git").args(["rev-parse", "HEAD^{tree}"]), 15)
    }
    fn now(&self) -> Duration {
        self.0.elapsed()
    }
    fn sleep(&mut self, d: Duration) {
        thread::sleep(d);
    }
}

fn latest(api: &mut impl Service, rev: &str) -> Result<Option<String>> {
    let rows = api.read(&format!("commits/{rev}/statuses?per_page=100"))?;
    rows.as_array()
        .ok_or("invalid statuses")?
        .iter()
        .find(|s| s["context"] == CONTEXT && s["creator"]["login"] == "ichen27")
        .map(|s| {
            s["state"]
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| "invalid camera status".into())
        })
        .transpose()
}

fn tree(v: &Value) -> Result<&str> {
    v["tree"]["sha"]
        .as_str()
        .filter(|s| sha(s))
        .ok_or_else(|| "missing commit tree".into())
}

pub(crate) fn local_pass(api: &mut impl Service, rev: &str, event: &str) -> Result<bool> {
    if !sha(rev) {
        return Err("invalid camera revision".into());
    }
    if event == "push" {
        let merge = api.read(&format!("git/commits/{rev}"))?;
        let [_, second] = merge["parents"]
            .as_array()
            .ok_or("missing parents")?
            .as_slice()
        else {
            return Ok(false);
        };
        let head = second["sha"]
            .as_str()
            .filter(|s| sha(s))
            .ok_or("invalid parent")?;
        let parent = api.read(&format!("git/commits/{head}"))?;
        return Ok(
            tree(&parent)? == tree(&merge)? && latest(api, head)?.as_deref() == Some("success")
        );
    }
    if event != "pull_request" {
        return Ok(false);
    }
    let mut deadline = api.now() + Duration::from_secs(60);
    let mut admitted = false;
    loop {
        match latest(api, rev)?.as_deref() {
            Some("success") => {
                return Ok(tree(&api.read(&format!("git/commits/{rev}"))?)? == api.tree()?)
            }
            Some("pending") => {
                if !admitted {
                    println!("Camera check admitted on the Mini. Waiting for the result.");
                    admitted = true;
                    deadline = api.now() + Duration::from_secs(40 * 60);
                }
            }
            None if !admitted => (),
            _ => return Err(format!("camera check failed or lost its status on {rev}").into()),
        }
        let left = deadline.saturating_sub(api.now());
        if left.is_zero() {
            if admitted {
                return Err(format!("camera check timed out on {rev}").into());
            }
            return Ok(false);
        }
        api.sleep(left.min(Duration::from_secs(if admitted { 20 } else { 5 })));
    }
}

pub(crate) fn run() -> Result<()> {
    if env::var("GITHUB_REPOSITORY")? != REPO {
        return Err("unexpected GitHub repository".into());
    }
    let passed = local_pass(
        &mut Hosted(Instant::now()),
        &env::var("CAMERA_SHA")?,
        &env::var("GITHUB_EVENT_NAME")?,
    )?;
    println!(
        "{}",
        if passed {
            "Verified Mini camera result."
        } else {
            "Requesting hosted macOS."
        }
    );
    writeln!(
        OpenOptions::new()
            .append(true)
            .open(env::var_os("GITHUB_OUTPUT").ok_or("missing GITHUB_OUTPUT")?)?,
        "hosted={}",
        !passed
    )?;
    Ok(())
}
