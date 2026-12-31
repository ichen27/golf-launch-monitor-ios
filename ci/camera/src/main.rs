//! Dimple's trusted local push hook, camera queue and hosted result selector.
//! Only the isolated, installed hook may enqueue work. No remote code is fetched.
use serde_json::{json, Value};
use std::{
    env,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

mod controller;
mod export;
mod install;
mod status;
#[cfg(test)]
mod tests;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const REPO: &str = "ichen27/physics-informed-ml-golf-sim";
const CONTEXT: &str = "Camera / Mini";
const PATH: &str = "/opt/homebrew/bin:/usr/bin:/bin:/usr/sbin:/sbin";
const DEVELOPER: &str = "/Applications/Xcode.app/Contents/Developer";
const CLI: &str = "dimple-camera-ci";
const TOOLS: &str = "dimple-camera-tools";

fn sha(value: &str) -> bool {
    value.len() == 40
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && value != "0000000000000000000000000000000000000000"
}

fn text(path: &Path) -> Result<&str> {
    path.to_str()
        .filter(|s| !s.contains(['\n', '\r']))
        .ok_or_else(|| "expected a UTF-8 camera path".into())
}

fn private_dir(path: &Path, create: bool) -> Result<()> {
    if create {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(path)?;
    }
    let m = path.symlink_metadata()?;
    // SAFETY: geteuid has no input or memory effects.
    if !m.is_dir() || m.uid() != unsafe { libc::geteuid() } || m.mode() & 0o077 != 0 {
        return Err("expected a private directory owned by this user".into());
    }
    Ok(())
}

fn append(path: &Path) -> Result<File> {
    let f = OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?;
    if !f.metadata()?.is_file() {
        return Err("expected a regular camera state file".into());
    }
    Ok(f)
}

fn read(path: &Path) -> Result<Vec<u8>> {
    let mut f = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?;
    if !f.metadata()?.is_file() {
        return Err("expected a regular camera state file".into());
    }
    let mut b = Vec::new();
    f.read_to_end(&mut b)?;
    Ok(b)
}

fn write_file(path: &Path, bytes: &[u8], mode: u32, replace: bool) -> Result<()> {
    let tmp = path.with_extension(format!(
        "{}.{}.new",
        std::process::id(),
        path.extension().unwrap_or_default().to_string_lossy()
    ));
    let mut f = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(mode)
        .open(&tmp)?;
    let publish = || -> Result<()> {
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        if replace {
            fs::rename(&tmp, path)?;
        } else {
            fs::hard_link(&tmp, path)?;
        }
        Ok(())
    };
    let result = publish();
    let _ = fs::remove_file(&tmp);
    result
}

// Drain stdout while the subprocess runs so a multi-page status response or
// simctl inventory cannot fill a pipe and wait for its own timeout.
fn output(cmd: &mut Command, seconds: u64) -> Result<String> {
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).spawn()?;
    let pipe = child.stdout.take().ok_or("missing response pipe")?;
    let reader = thread::spawn(move || -> std::io::Result<Vec<u8>> {
        let mut b = Vec::new();
        pipe.take(16 * 1024 * 1024 + 1).read_to_end(&mut b)?;
        Ok(b)
    });
    let deadline = Instant::now() + Duration::from_secs(seconds);
    loop {
        if let Some(status) = child.try_wait()? {
            let buf = reader
                .join()
                .map_err(|_| "failed reading command output")??;
            if !status.success() {
                return Err(
                    format!("{} failed: {status}", cmd.get_program().to_string_lossy()).into(),
                );
            }
            if buf.len() > 16 * 1024 * 1024 {
                return Err("oversized result".into());
            }
            return Ok(String::from_utf8(buf)?.trim().into());
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("{} timed out", cmd.get_program().to_string_lossy()).into());
        }
        thread::sleep(Duration::from_millis(25));
    }
}

fn github(api: &str) -> Command {
    let mut c = Command::new("gh");
    c.args([
        "api",
        "--hostname",
        "github.com",
        &format!("repos/{REPO}/{api}"),
    ])
    .env("GH_PROMPT_DISABLED", "1")
    .env("GH_NO_UPDATE_NOTIFIER", "1");
    c
}

fn main() -> Result<()> {
    // SAFETY: establish owner-only defaults before starting any threads.
    unsafe {
        libc::umask(0o077);
    }
    let args: Vec<_> = env::args().skip(1).collect();
    let usage = "expected status, install --state DIR --mbq FILE [--migrate], pre-push REMOTE URL, or drain";
    match args.as_slice() {
        [op] if op == "status" => status::run(),
        [op, rest @ ..] if op == "install" => install::run(rest),
        [op, remote, url] if op == "pre-push" => controller::submit(remote, url),
        [op] if op == "drain" => controller::drain(),
        _ => Err(usage.into()),
    }
}
