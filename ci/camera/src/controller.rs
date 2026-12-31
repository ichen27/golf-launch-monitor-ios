//! The queue protocol uses one file per immutable SHA. An admitted request
//! cannot be re-executed after an interruption or failed status publication.
use super::*;
use std::{collections::HashMap, os::unix::process::CommandExt, process::Child, time::SystemTime};

pub(crate) const LABEL: &str = "Camera ";
const ADMISSION: Duration = Duration::from_secs(30);
const MAX: Duration = Duration::from_secs(35 * 60);

fn state() -> Result<PathBuf> {
    let exe = env::current_exe()?;
    let version = exe.parent().ok_or("missing installed controller")?;
    if !version
        .file_name()
        .and_then(|s| s.to_str())
        .is_some_and(sha)
        || version
            .parent()
            .and_then(Path::file_name)
            .is_none_or(|s| s != "bin")
    {
        return Err("use the installed camera controller".into());
    }
    private_dir(version, false)?;
    let state = version
        .ancestors()
        .nth(2)
        .ok_or("missing camera state")?
        .to_owned();
    private_dir(&state, false)?;
    private_dir(&state.join("pending"), false)?;
    Ok(state)
}

fn branch(name: &str) -> bool {
    name.strip_prefix("refs/heads/").is_some_and(|s| {
        !s.is_empty()
            && s != "main"
            && !s.bytes().any(|b| b.is_ascii_control() || b == b' ')
            && !s.split('/').any(|part| matches!(part, "" | "." | ".."))
    })
}

pub(crate) fn admission<'a>(
    remote: &str,
    url: &str,
    lines: &'a str,
    head: &str,
    event: &str,
) -> Option<(&'a str, &'a str)> {
    if remote != "origin"
        || url != format!("https://github.com/{REPO}.git")
        || !(event.starts_with("commit:") || event.starts_with("commit ("))
    {
        return None;
    }
    lines.lines().find_map(|line| {
        let fields = line.split_ascii_whitespace().collect::<Vec<_>>();
        let [source, id, target, old] = fields.as_slice() else {
            return None;
        };
        ((*source == "HEAD" || source.starts_with("refs/heads/"))
            && sha(id)
            && *id == head
            && id != old
            && branch(target))
        .then_some((*id, *target))
    })
}

pub(crate) fn worker(state: &Path, home: &Path) -> Result<Command> {
    let mut cmd = Command::new(env::current_exe()?);
    let log = append(&state.join("controller.log"))?;
    cmd.arg("drain")
        .current_dir(state)
        .env_clear()
        .env("PATH", PATH)
        .env("HOME", home)
        .env("LANG", "en_US.UTF-8")
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);
    // SAFETY: setsid is async-signal-safe and runs only in the detached child.
    unsafe {
        cmd.pre_exec(|| {
            if libc::setsid() == -1 {
                Err(std::io::Error::last_os_error())
            } else {
                Ok(())
            }
        });
    }
    Ok(cmd)
}

pub(crate) fn enqueue(state: &Path, id: &str, reference: &str) -> Result<()> {
    if !sha(id) || !branch(reference) {
        return Err("invalid camera request".into());
    }
    let lock = append(&state.join("admission.lock"))?;
    lock.lock()?;
    let ticket = state.join("pending").join(format!("{id}.request"));
    if !ticket.try_exists()? {
        write_file(&ticket, reference.as_bytes(), 0o600, false)?;
    }
    Ok(())
}

pub(crate) fn submit(remote: &str, url: &str) -> Result<()> {
    let state = state()?;
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input)?;
    let head = output(Command::new("git").args(["rev-parse", "HEAD"]), 25)?;
    let event = output(
        Command::new("git").args(["reflog", "-1", "--format=%gs", "HEAD"]),
        25,
    )?;
    let Some((rev, reference)) = admission(remote, url, &input, &head, &event) else {
        return Ok(());
    };
    let config = Config::load(&state)?;
    let common = output(
        Command::new("git").args(["rev-parse", "--path-format=absolute", "--git-common-dir"]),
        25,
    )?;
    if Path::new(&common).canonicalize()? != config.repo.join(".git") {
        return Err("camera hook belongs to another repository".into());
    }
    if !qualified(&config.repo, rev)? {
        return Ok(());
    }
    enqueue(&state, rev, reference)?;
    let home = PathBuf::from(env::var_os("HOME").ok_or("missing home directory")?);
    // The worker must outlive this synchronous pre-push hook. Its detached
    // session and redirected streams prevent it from retaining any Git pipe.
    let _worker = worker(&state, &home)?.spawn()?;
    eprintln!("Camera validation requested for {} after push.", &rev[..10]);
    Ok(())
}

pub(crate) fn qualified(repo: &Path, rev: &str) -> Result<bool> {
    // Worktrees share the hook but can point at different generations of
    // the camera workflow. Keep earlier revisions on their own hosted route.
    for (path, marker) in [
        (".github/workflows/checks.yml", "dimple-camera-ci"),
        ("ci/mat-scan.sh", "DIMPLE_CI_TOOLS"),
        ("ci/camera/Cargo.toml", "dimple-camera-tools"),
        ("iOS/Tools/stage-models.sh", "DIMPLE_CI_TOOLS"),
    ] {
        let out = Command::new("git")
            .env("GIT_NO_LAZY_FETCH", "1")
            .arg("-C")
            .arg(repo)
            .args([
                "--no-replace-objects",
                "cat-file",
                "blob",
                &format!("{rev}:{path}"),
            ])
            .stderr(Stdio::null())
            .output()?;
        if !out.status.success() || !String::from_utf8_lossy(&out.stdout).contains(marker) {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(crate) struct Config {
    pub state: PathBuf,
    pub repo: PathBuf,
    pub mbq: PathBuf,
}
impl Config {
    fn load(root: &Path) -> Result<Self> {
        let config: Value = serde_json::from_slice(&read(&root.join("config.json"))?)?;
        let path = |key: &str| -> Result<PathBuf> {
            let p = PathBuf::from(config[key].as_str().ok_or("invalid camera configuration")?);
            if !p.is_absolute() {
                return Err("expected an absolute camera path".into());
            }
            Ok(p)
        };
        Ok(Self {
            state: root.into(),
            repo: path("repo")?,
            mbq: path("mbq")?,
        })
    }

    pub(crate) fn job(&self, rev: &str, folder: &Path) -> Result<Command> {
        let mut cmd = Command::new(&self.mbq);
        let log = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .custom_flags(libc::O_NOFOLLOW)
            .mode(0o600)
            .open(self.state.join(format!("{rev}.log")))?;
        cmd.args([
            "run",
            "--project",
            "Dimple",
            "--agent",
            "Camera",
            "--label",
            &format!("{LABEL}{}", &rev[..12]),
            "--",
            "/bin/bash",
            "ci/mat-scan.sh",
        ])
        .current_dir(folder)
        .env_clear()
        .env("PATH", PATH)
        .env("DEVELOPER_DIR", DEVELOPER)
        .env("HOME", folder.join("home"))
        .env("TMPDIR", format!("{}/tmp/", text(folder)?))
        .env("LANG", "en_US.UTF-8")
        .env("DIMPLE_CI_DEVICE_NAME", format!("Camera-{rev}"))
        .env("DIMPLE_CI_TOOLS", folder.join(TOOLS))
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);
        Ok(cmd)
    }
}

pub(crate) fn queued(mbq: &Path, rev: Option<&str>) -> Result<bool> {
    let jobs: Value = serde_json::from_str(&output(Command::new(mbq).arg("status"), 25)?)?;
    queue_active(&jobs, rev)
}

pub(crate) fn queue_active(jobs: &Value, rev: Option<&str>) -> Result<bool> {
    Ok(jobs["jobs"]
        .as_array()
        .ok_or("invalid queue state")?
        .iter()
        .any(|j| {
            j["project"] == "Dimple"
                && j["agent"] == "Camera"
                && rev.is_none_or(|r| j["label"] == format!("{LABEL}{}", &r[..12]))
                && matches!(
                    j["status"].as_str(),
                    Some("queued" | "running" | "held" | "stopping")
                )
        }))
}

pub(crate) trait Runtime {
    type Process;
    fn now(&self) -> SystemTime;
    fn remote(&mut self, reference: &str) -> Result<String>;
    fn publish(&mut self, rev: &str, state: &str, message: &str) -> Result<()>;
    fn queued(&mut self, rev: &str) -> Result<bool>;
    fn start(&mut self, rev: &str) -> Result<Self::Process>;
    fn poll(&self, proc: &mut Self::Process) -> Result<Option<i32>>;
    fn stop(&self, proc: &mut Self::Process) -> Result<()>;
    fn cleanup(&mut self, rev: &str) -> Result<()>;
}

impl Runtime for Config {
    type Process = Child;
    fn now(&self) -> SystemTime {
        SystemTime::now()
    }
    fn remote(&mut self, reference: &str) -> Result<String> {
        if !branch(reference) {
            return Err("invalid remote branch".into());
        }
        let path = reference["refs/".len()..]
            .bytes()
            .map(|b| match b {
                b'0'..=b'9' | b'a'..=b'z' | b'A'..=b'Z' | b'_' | b'/' | b'.' | b'-' | b'~' => {
                    (b as char).to_string()
                }
                _ => format!("%{b:02X}"),
            })
            .collect::<String>();
        output(
            github(&format!("git/ref/{path}"))
                .args(["--jq", ".object.sha"])
                .stderr(Stdio::null()),
            25,
        )
    }
    fn publish(&mut self, rev: &str, state: &str, message: &str) -> Result<()> {
        output(
            github(&format!("statuses/{rev}")).args([
                "--silent",
                "-X",
                "POST",
                "-f",
                &format!("context={CONTEXT}"),
                "-f",
                &format!("state={state}"),
                "-f",
                &format!("description={message}"),
            ]),
            25,
        )?;
        println!("{} {state} {message}", &rev[..10]);
        Ok(())
    }
    fn queued(&mut self, rev: &str) -> Result<bool> {
        queued(&self.mbq, Some(rev))
    }
    fn start(&mut self, rev: &str) -> Result<Child> {
        let folder = self.state.join(format!("job-{rev}"));
        fs::DirBuilder::new().mode(0o700).create(&folder)?;
        export::tracked(&self.repo, rev, &folder, export::CAMERA_INPUTS)?;
        for dir in ["home", "tmp"] {
            fs::create_dir(folder.join(dir))?;
        }
        write_file(
            &folder.join(TOOLS),
            &read(&env::current_exe()?.with_file_name(TOOLS))?,
            0o700,
            false,
        )?;
        Ok(self.job(rev, &folder)?.spawn()?)
    }
    fn poll(&self, proc: &mut Child) -> Result<Option<i32>> {
        Ok(proc.try_wait()?.map(|s| s.code().unwrap_or(130)))
    }
    fn stop(&self, proc: &mut Child) -> Result<()> {
        // SAFETY: a still-owned, unreaped child PID cannot be reused. SIGTERM
        // lets MBQ stop the entire process group, unlike Child::kill.
        if unsafe { libc::kill(proc.id() as libc::pid_t, libc::SIGTERM) } != 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(())
    }
    fn cleanup(&mut self, rev: &str) -> Result<()> {
        let name = format!("Camera-{rev}");
        let simctl = |args: &[&str]| {
            output(
                Command::new("xcrun")
                    .arg("simctl")
                    .args(args)
                    .env("DEVELOPER_DIR", DEVELOPER),
                25,
            )
        };
        let devices: Value = serde_json::from_str(&simctl(&["list", "devices", "-j"])?)?;
        for list in devices["devices"]
            .as_object()
            .ok_or("invalid simulator list")?
            .values()
        {
            for device in list.as_array().ok_or("invalid runtime")? {
                if device["name"] == name {
                    simctl(&[
                        "delete",
                        device["udid"].as_str().ok_or("missing device ID")?,
                    ])?;
                }
            }
        }
        let folder = self.state.join(format!("job-{rev}"));
        if folder.try_exists()? {
            private_dir(&folder, false)?;
            fs::remove_dir_all(folder)?;
        }
        Ok(())
    }
}

pub(crate) fn verdict(code: i32, log: &str) -> (&'static str, String) {
    match code {
        130 => ("error", "Camera check canceled".into()),
        0 => {
            let n = log.lines().find_map(|line| {
                line.strip_prefix("Camera tests passed: ")
                    .filter(|s| s.bytes().all(|b| b.is_ascii_digit()))
                    .and_then(|x| x.parse::<usize>().ok())
            });
            match n {
                Some(n) if n >= 100 => (
                    "success",
                    format!("{n} camera tests passed on the iPhone simulator"),
                ),
                _ => ("error", "Missing camera test results".into()),
            }
        }
        _ => ("failure", "Camera build or tests failed".into()),
    }
}

fn finish(
    rt: &mut impl Runtime,
    ticket: &Path,
    rev: &str,
    state: &str,
    message: &str,
) -> Result<()> {
    if !matches!(state, "error" | "failure" | "success") {
        return Err("invalid saved camera verdict".into());
    }
    let saved = ticket.with_extension("result");
    write_file(&saved, &serde_json::to_vec(&(state, message))?, 0o600, true)?;
    rt.publish(rev, state, message)?;
    let marker = ticket.with_extension("running");
    if marker.try_exists()? {
        fs::remove_file(marker)?;
    }
    fs::remove_file(ticket)?;
    fs::remove_file(saved)?;
    Ok(())
}

pub(crate) fn tick<R: Runtime>(
    rt: &mut R,
    root: &Path,
    ticket: &Path,
    active: &mut HashMap<String, R::Process>,
) -> Result<()> {
    let Some(rev) = ticket
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| sha(s))
    else {
        return Err("invalid ticket".into());
    };
    let saved = ticket.with_extension("result");
    let marker = ticket.with_extension("running");
    if saved.try_exists()? {
        let (state, message): (String, String) = serde_json::from_slice(&read(&saved)?)?;
        return finish(rt, ticket, rev, &state, &message);
    }
    let created = ticket.symlink_metadata()?.modified()?;
    let age = rt.now().duration_since(created).unwrap_or_default();
    if let Some(proc) = active.get_mut(rev) {
        if let Some(code) = rt.poll(proc)? {
            let (state, message) = match read(&root.join(format!("{rev}.log"))) {
                Ok(log) => verdict(code, &String::from_utf8_lossy(&log)),
                Err(_) => ("error", "Missing camera log".into()),
            };
            rt.cleanup(rev)?;
            active.remove(rev);
            return finish(rt, ticket, rev, state, &message);
        }
        if age > MAX || rt.remote(&String::from_utf8(read(ticket)?)?)? != rev {
            rt.stop(proc)?;
        }
        return Ok(());
    }
    if marker.try_exists()? {
        if rt.queued(rev)? {
            return Ok(());
        }
        rt.cleanup(rev)?;
        return finish(
            rt,
            ticket,
            rev,
            "error",
            "Local camera controller interrupted",
        );
    }
    if age > ADMISSION {
        fs::remove_file(ticket)?;
        return Ok(());
    }
    if rt.remote(&String::from_utf8(read(ticket)?)?)? != rev {
        return Ok(());
    }
    if rt.now().duration_since(created).unwrap_or_default() > ADMISSION {
        fs::remove_file(ticket)?;
        return Ok(());
    }
    rt.publish(
        rev,
        "pending",
        "Waiting for Mini Build Queue and simulator tests",
    )?;
    write_file(&marker, b"", 0o600, false)?;
    active.insert(rev.into(), rt.start(rev)?);
    Ok(())
}

pub(crate) fn drain() -> Result<()> {
    let state = state()?;
    let lock = append(&state.join("drain.lock"))?;
    if let Err(e) = lock.try_lock() {
        if !matches!(e, fs::TryLockError::WouldBlock) {
            return Err(e.into());
        }
        thread::sleep(Duration::from_secs(1));
        match lock.try_lock() {
            Ok(()) => (),
            Err(fs::TryLockError::WouldBlock) => return Ok(()),
            Err(e) => return Err(e.into()),
        }
    }
    let mut config = Config::load(&state)?;
    let mut active = HashMap::new();
    loop {
        let mut tickets = vec![];
        for entry in fs::read_dir(state.join("pending"))? {
            let path = entry?.path();
            if path.extension().is_some_and(|x| x == "request")
                && path.file_stem().and_then(|s| s.to_str()).is_some_and(sha)
            {
                tickets.push((path.symlink_metadata()?.modified()?, path));
            }
        }
        if tickets.is_empty() {
            break;
        }
        tickets.sort_unstable();
        for (_, path) in tickets {
            if let Err(e) = tick(&mut config, &state, &path, &mut active) {
                eprintln!("camera ticket {}: {e}", path.display());
            }
        }
        thread::sleep(Duration::from_secs(10));
    }
    Ok(())
}
