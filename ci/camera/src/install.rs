//! Build only reviewed, committed sources. Versioned binaries leave a prior
//! installation usable until the single pre-push hook switch succeeds.
use super::*;
use std::os::unix::fs::PermissionsExt;

pub(crate) struct Destination {
    pub state: PathBuf,
    pub hook: PathBuf,
    pub repo: PathBuf,
    pub mbq: PathBuf,
}

fn quote(path: &Path) -> Result<String> {
    let s = text(path)?;
    if s.bytes()
        .all(|c| c.is_ascii_alphanumeric() || b"_@%+=:,./-".contains(&c))
    {
        return Ok(s.into());
    }
    Ok(format!("'{}'", s.replace('\'', "'\"'\"'")))
}

fn existing(path: &Path) -> Result<Option<Vec<u8>>> {
    match path.symlink_metadata() {
        Ok(meta) if meta.is_file() => Ok(Some(read(path)?)),
        Ok(_) => Err(format!("refusing unrecognized file: {}", path.display()).into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

impl Destination {
    fn config(&self) -> Value {
        json!({"repo":self.repo,"mbq":self.mbq})
    }
    pub fn script(&self, rev: &str) -> Result<Vec<u8>> {
        if !sha(rev) {
            return Err("invalid installer revision".into());
        }
        Ok(format!(
            "#!/bin/sh\nexec {} pre-push \"$@\"\n",
            quote(&self.state.join("bin").join(rev).join(CLI))?
        )
        .into_bytes())
    }
    pub fn verify(&self, migrate: bool) -> Result<bool> {
        let config = existing(&self.state.join("config.json"))?;
        if let Some(bytes) = &config {
            if serde_json::from_slice::<Value>(bytes)? != self.config() {
                return Err("unrecognized camera configuration".into());
            }
        }
        let Some(hook) = existing(&self.hook)? else {
            return Ok(false);
        };
        if config.is_none() {
            return Err("unrecognized pre-push hook".into());
        }
        let bin = self.state.join("bin");
        if bin.try_exists()? {
            private_dir(&bin, false)?;
            for entry in fs::read_dir(&bin)? {
                let entry = entry?;
                let name = entry.file_name();
                if let Some(id) = name.to_str().filter(|s| sha(s)) {
                    if entry.file_type()?.is_dir() && self.script(id)? == hook {
                        return Ok(true);
                    }
                }
            }
        }
        // Compare the retired installer bytes only. Never execute this script.
        if migrate {
            let legacy = self.state.join("camera_mini.py");
            let previous_target = hook
                .strip_prefix(b"#!/bin/sh\nexec /opt/homebrew/bin/python3.13 -I ")
                .and_then(|s| s.strip_suffix(b" pre-push \"$@\"\n"));
            if previous_target == Some(quote(&legacy)?.as_bytes())
                && legacy.symlink_metadata()?.is_file()
                && output(
                    Command::new("git")
                        .args(["hash-object", "--no-filters"])
                        .arg(&legacy),
                    25,
                )? == "4babcea6aba2e6333f41c988201b2fd2ccb36dcb"
            {
                return Ok(true);
            }
        }
        Err("refusing to replace an unrecognized pre-push hook".into())
    }

    pub fn idle(&self) -> Result<(File, File)> {
        let admission = append(&self.state.join("admission.lock"))?;
        admission
            .try_lock()
            .map_err(|_| "camera admission in progress")?;
        let drain = append(&self.state.join("drain.lock"))?;
        drain
            .try_lock()
            .map_err(|_| "camera controller is active")?;
        let pending = self.state.join("pending");
        private_dir(&pending, true)?;
        if fs::read_dir(pending)?.next().is_some()
            || fs::read_dir(&self.state)?.any(|e| {
                e.map_or(true, |e| {
                    e.file_name().to_string_lossy().starts_with("job-")
                })
            })
        {
            return Err("finish pending camera work before upgrading".into());
        }
        Ok((admission, drain))
    }

    pub fn switch(&self, rev: &str, compiled: &Path, migrate: bool) -> Result<()> {
        let script = self.script(rev)?;
        let replace = self.verify(migrate)?;
        let dir = self.state.join("bin").join(rev);
        private_dir(&self.state.join("bin"), true)?;
        private_dir(&dir, true)?;
        for name in [CLI, TOOLS] {
            let executable = dir.join(name);
            let src = read(&compiled.join(name))?;
            if src.is_empty() {
                return Err("empty controller executable".into());
            }
            match existing(&executable)? {
                None => write_file(&executable, &src, 0o700, false)?,
                Some(b)
                    if b == src && executable.metadata()?.permissions().mode() & 0o777 == 0o700 => {
                }
                Some(_) => {
                    return Err("refusing to replace existing versioned camera binaries".into())
                }
            }
        }
        let config = self.state.join("config.json");
        if existing(&config)?.is_none() {
            write_file(&config, &serde_json::to_vec(&self.config())?, 0o600, false)?;
        }
        let hooks = self.hook.parent().ok_or("missing hooks directory")?;
        if !hooks.try_exists()? {
            fs::create_dir(hooks)?;
        }
        if !hooks.symlink_metadata()?.is_dir() {
            return Err("refusing linked hooks directory".into());
        }
        if self.verify(migrate)? != replace {
            return Err("pre-push hook changed during installation".into());
        }
        write_file(&self.hook, &script, 0o700, replace)?;
        Ok(())
    }
}

fn build(dst: &Destination, stage: &Path, rev: &str) -> Result<()> {
    export::tracked(&dst.repo, rev, stage, &["ci/camera"])?;
    let mut cmd = if env::var_os("MBQ_PARENT").is_none() {
        let mut c = Command::new(&dst.mbq);
        c.args([
            "run",
            "--project",
            "Dimple",
            "--agent",
            "CameraInstall",
            "--label",
            "Build reviewed camera controller",
            "--",
            "cargo",
        ]);
        c
    } else {
        Command::new("cargo")
    };
    let result = cmd
        .current_dir(stage)
        .args([
            "build",
            "--offline",
            "--locked",
            "--release",
            "--bins",
            "-j2",
            "--manifest-path",
            "ci/camera/Cargo.toml",
            "--target-dir",
            "out",
        ])
        .status()?;
    if !result.success() {
        return Err("could not build reviewed camera controller".into());
    }
    Ok(())
}

pub(crate) fn run(args: &[String]) -> Result<()> {
    if !cfg!(target_os = "macos") {
        return Err("install the camera bridge on macOS".into());
    }
    let [state_flag, state, mbq_flag, mbq, rest @ ..] = args else {
        return Err("expected install --state DIR --mbq FILE [--migrate]".into());
    };
    if state_flag != "--state" || mbq_flag != "--mbq" || !(rest.is_empty() || rest == ["--migrate"])
    {
        return Err("invalid installer arguments".into());
    }
    let migrate = !rest.is_empty();
    let (state, mbq) = (PathBuf::from(state), PathBuf::from(mbq));
    if !state.is_absolute()
        || !mbq.is_absolute()
        || !mbq.is_file()
        || mbq.metadata()?.permissions().mode() & 0o111 == 0
    {
        return Err("expected absolute private state and executable MBQ paths".into());
    }
    if Command::new("git")
        .args(["config", "--get", "core.hooksPath"])
        .output()?
        .status
        .code()
        != Some(1)
    {
        return Err("resolve existing core.hooksPath before installing".into());
    }
    let common = PathBuf::from(output(
        Command::new("git").args(["rev-parse", "--path-format=absolute", "--git-common-dir"]),
        25,
    )?)
    .canonicalize()?;
    let repo = common
        .parent()
        .ok_or("invalid shared Git directory")?
        .to_path_buf();
    if common != repo.join(".git")
        || output(
            Command::new("git").args(["remote", "get-url", "origin"]),
            25,
        )? != format!("https://github.com/{REPO}.git")
    {
        return Err("expected the canonical Dimple Git repository and HTTPS origin".into());
    }
    let rev = output(Command::new("git").args(["rev-parse", "HEAD"]), 25)?;
    if !controller::qualified(&repo, &rev)? {
        return Err("reviewed HEAD must include the native camera workflow and helpers".into());
    }
    let worktrees = output(
        Command::new("git").args(["worktree", "list", "--porcelain", "-z"]),
        25,
    )?;
    let outside = |path: &Path| {
        !worktrees
            .split('\0')
            .filter_map(|line| line.strip_prefix("worktree "))
            .any(|root| path.starts_with(root))
    };
    if !outside(&state) {
        return Err("camera state must be outside all worktrees".into());
    }
    private_dir(&state, true)?;
    let state = state.canonicalize()?;
    if !outside(&state) {
        return Err("camera state resolved inside a worktree".into());
    }
    if existing(&state.join("config.json"))?.is_none() && fs::read_dir(&state)?.next().is_some() {
        return Err("expected empty directory for new camera state".into());
    }
    let dst = Destination {
        state,
        hook: common.join("hooks/pre-push"),
        repo,
        mbq,
    };
    dst.verify(migrate)?;
    let stage = dst.state.join(format!("install-{}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&stage)?;
    let result = (|| -> Result<()> {
        build(&dst, &stage, &rev)?;
        let _locks = dst.idle()?;
        if controller::queued(&dst.mbq, None)? {
            return Err("camera work is still active in MBQ".into());
        }
        if output(Command::new("git").args(["rev-parse", "HEAD"]), 25)? != rev {
            return Err("reviewed HEAD changed while building".into());
        }
        dst.switch(&rev, &stage.join("out/release"), migrate)
    })();
    fs::remove_dir_all(stage)?;
    result?;
    println!("Installed reviewed camera controller for {rev}");
    Ok(())
}
