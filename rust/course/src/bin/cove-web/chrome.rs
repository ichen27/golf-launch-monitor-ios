//! Local, one-use Chromium debugging pipe. No browser port, existing browser
//! profile or authenticated page is involved in these captures.
use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::json;
use std::{
    io::{BufRead, BufReader, Read, Write},
    os::unix::{io::AsRawFd, net::UnixStream, process::CommandExt},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
pub(super) struct Chrome {
    process: Child,
    pipe: BufReader<UnixStream>,
    session: Option<String>,
    next: u32,
    _profile: tempfile::TempDir,
}
impl Chrome {
    pub fn launch(url: &str, headless: bool) -> Result<Self> {
        let profile = tempfile::tempdir()?;
        let exe = std::env::var_os("COVE_CHROME").unwrap_or_else(|| {
            if cfg!(target_os = "macos") {
                "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome".into()
            } else {
                "google-chrome".into()
            }
        });
        let mut cmd = Command::new(exe);
        cmd.arg(format!("--user-data-dir={}", profile.path().display()))
            .args([
                "--remote-debugging-pipe",
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-background-networking",
                "--disable-extensions",
                "--disable-sync",
                "--disable-gpu-shader-disk-cache",
                "--disable-component-update",
                "--disable-default-apps",
                "--disk-cache-size=1048576",
                "--disable-renderer-backgrounding",
                "--disable-background-timer-throttling",
                "--disable-backgrounding-occluded-windows",
                "--no-startup-window",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null());
        if headless {
            cmd.arg("--headless=new");
        }
        let (local, remote) = UnixStream::pair()?;
        local.set_read_timeout(Some(Duration::from_secs(90)))?;
        local.set_write_timeout(Some(Duration::from_secs(15)))?;
        let fd = remote.as_raw_fd();
        // SAFETY: the socket lives through spawn. dup2 is async-signal safe.
        // Duplicate through the other slot first to clear CLOEXEC on both
        // descriptors, including when the source itself occupies slot 3 or 4.
        unsafe {
            unsafe extern "C" {
                fn dup2(old: i32, new: i32) -> i32;
            }
            cmd.pre_exec(move || {
                let first = if fd == 3 { 4 } else { 3 };
                if dup2(fd, first) < 0 || dup2(first, 7 - first) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let process = cmd.spawn()?;
        drop(remote);
        let mut chrome = Self {
            process,
            pipe: BufReader::new(local),
            session: None,
            next: 0,
            _profile: profile,
        };
        let page = chrome.call("Target.createTarget", json!({"url":"about:blank"}))?;
        let attached = chrome.call(
            "Target.attachToTarget",
            json!({"targetId":page["targetId"],"flatten":true}),
        )?;
        chrome.session = Some(
            attached["sessionId"]
                .as_str()
                .ok_or("missing capture session")?
                .to_owned(),
        );
        chrome.call(
            "Emulation.setDeviceMetricsOverride",
            json!({"width":1280,"height":720,"deviceScaleFactor":1,"mobile":false}),
        )?;
        chrome.call("Page.enable", json!({}))?;
        let navigation = chrome.call("Page.navigate", json!({"url":url}))?;
        if !navigation["errorText"].is_null() {
            return Err("cannot load the verified player".into());
        }
        let limit = Instant::now() + Duration::from_secs(90);
        loop {
            let result = chrome.eval("typeof window.showCourse === 'function'")?;
            if result == true {
                break;
            }
            if Instant::now() > limit {
                return Err("WebGL bridge did not initialize".into());
            }
            std::thread::sleep(Duration::from_millis(80));
        }
        Ok(chrome)
    }
    fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        self.next += 1;
        let mut req = json!({"id":self.next,"method":method,"params":params});
        if let Some(id) = &self.session {
            req["sessionId"] = json!(id);
        }
        let mut bytes = serde_json::to_vec(&req)?;
        bytes.push(0);
        self.pipe.get_mut().write_all(&bytes)?;
        let deadline = Instant::now() + Duration::from_secs(95);
        loop {
            if Instant::now() > deadline {
                return Err(format!("Chrome timed out during {method}").into());
            }
            let mut bytes = vec![];
            (&mut self.pipe).take(16 << 20).read_until(0, &mut bytes)?;
            if bytes.pop() != Some(0) {
                return Err(format!("Chrome connection interrupted during {method}").into());
            }
            let mut row: Value = serde_json::from_slice(&bytes)?;
            if row["id"] != self.next {
                continue;
            }
            if !row["error"].is_null() {
                return Err(format!("Chrome {method}: {}", row["error"]).into());
            }
            return Ok(row["result"].take());
        }
    }
    fn eval(&mut self, text: &str) -> Result<Value> {
        let mut r = self.call(
            "Runtime.evaluate",
            json!({"expression":text,"returnByValue":true,"awaitPromise":true,"timeout":90000}),
        )?;
        if !r["exceptionDetails"].is_null() {
            return Err(format!("WebGL capture: {}", r["exceptionDetails"]).into());
        }
        Ok(r["result"]["value"].take())
    }
    pub fn go(&mut self, pose: &Value) -> Result<Value> {
        let obs = self.eval(&format!("window.showCourse({pose})"))?;
        validate_pin(&obs, pose)?;
        Ok(obs["pin"].clone())
    }
    pub fn screenshot(&mut self, path: &Path) -> Result<()> {
        let result = self.call(
            "Page.captureScreenshot",
            json!({"format":"jpeg","quality":98,"fromSurface":true}),
        )?;
        let data = STANDARD.decode(result["data"].as_str().ok_or("missing image")?)?;
        let mut decoder = zune_jpeg::JpegDecoder::new(std::io::Cursor::new(&data));
        decoder.decode_headers().map_err(|e| e.to_string())?;
        let info = decoder.info().ok_or("missing JPEG dimensions")?;
        if info.width != 1280 || info.height != 720 {
            return Err("unexpected captured dimensions".into());
        }
        fs::File::create_new(path)?.write_all(&data)?;
        Ok(())
    }
}
impl Drop for Chrome {
    fn drop(&mut self) {
        let _ = self
            .pipe
            .get_mut()
            .write_all(b"{\"id\":0,\"method\":\"Browser.close\"}\0");
        for _ in 0..60 {
            if matches!(self.process.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}
