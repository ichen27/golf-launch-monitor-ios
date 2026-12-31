//! Fixtures never call gh, launch the simulator, install a live hook, or
//! submit work. Even the Git object export uses a disposable test repository.
use super::*;
use std::{
    collections::{HashMap, VecDeque},
    os::unix::fs::{symlink, PermissionsExt},
    sync::atomic::{AtomicUsize, Ordering},
    time::SystemTime,
};

const HEAD: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const OLD: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const REF: &str = "refs/heads/feat/camera";
const ORIGIN: &str = "https://github.com/ichen27/physics-informed-ml-golf-sim.git";

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let root = env::temp_dir().join(format!(
                "camera-tests-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::DirBuilder::new().mode(0o700).create(&root) {
                Ok(()) => return Self(root),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("fixture directory: {e}"),
            }
        }
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Api {
    replies: VecDeque<Value>,
    fallback: Value,
    called: Vec<String>,
    now: Duration,
}
impl Api {
    fn fixture(replies: Vec<Value>) -> Self {
        Self {
            replies: replies.into(),
            fallback: json!([]),
            called: vec![],
            now: Duration::ZERO,
        }
    }
}
impl status::Service for Api {
    fn read(&mut self, path: &str) -> Result<Value> {
        self.called.push(path.into());
        Ok(self
            .replies
            .pop_front()
            .unwrap_or_else(|| self.fallback.clone()))
    }
    fn tree(&self) -> Result<String> {
        Ok(HEAD.into())
    }
    fn now(&self) -> Duration {
        self.now
    }
    fn sleep(&mut self, d: Duration) {
        self.now += d;
    }
}

fn reported(state: &str) -> Value {
    json!({"context":CONTEXT,"creator":{"login":"ichen27"},"state":state})
}
fn commit(tree: &str) -> Value {
    json!({"tree":{"sha":tree}})
}

#[test]
fn owner_context_and_newest_status_are_required() -> Result<()> {
    let mut api = Api::fixture(vec![
        json!([{"context":CONTEXT,"creator":{"login":"other"},"state":"success"},{"context":"test","creator":{"login":"ichen27"},"state":"success"}]),
        json!([reported("pending"), reported("success")]),
        json!([reported("success")]),
        commit(HEAD),
    ]);
    assert!(status::local_pass(&mut api, HEAD, "pull_request")?);
    assert_eq!(api.now.as_secs(), 25);
    assert_eq!(
        api.called[..3],
        vec![format!("commits/{HEAD}/statuses?per_page=100"); 3]
    );
    assert_eq!(api.called[3], format!("git/commits/{HEAD}"));
    Ok(())
}
#[test]
fn different_merge_tree_runs_hosted() -> Result<()> {
    let mut api = Api::fixture(vec![json!([reported("success")]), commit(OLD)]);
    assert!(!status::local_pass(&mut api, HEAD, "pull_request")?);
    Ok(())
}
#[test]
fn no_admission_falls_back_after_sixty_seconds() -> Result<()> {
    let mut api = Api::fixture(vec![]);
    assert!(!status::local_pass(&mut api, HEAD, "pull_request")?);
    assert_eq!(api.now.as_secs(), 60);
    Ok(())
}
#[test]
fn pending_then_failed_or_disappeared_is_terminal() {
    for last in [
        json!([reported("failure"), reported("success")]),
        json!([reported("error")]),
        json!([]),
    ] {
        let mut api = Api::fixture(vec![json!([reported("pending")]), last]);
        assert!(status::local_pass(&mut api, HEAD, "pull_request").is_err());
    }
}
#[test]
fn forty_minutes_includes_all_later_pending_polls() {
    let mut api = Api::fixture(vec![]);
    api.fallback = json!([reported("pending")]);
    assert!(status::local_pass(&mut api, HEAD, "pull_request")
        .unwrap_err()
        .to_string()
        .contains("timed out"));
    assert_eq!(api.now.as_secs(), 2400);
}
#[test]
fn reuse_only_successful_identical_second_parent() -> Result<()> {
    let merge = json!({"parents":[{"sha":HEAD},{"sha":OLD}],"tree":{"sha":HEAD}});
    for (tree, state, want) in [
        (HEAD, "success", true),
        (OLD, "success", false),
        (HEAD, "pending", false),
    ] {
        let mut api = Api::fixture(vec![merge.clone(), commit(tree), json!([reported(state)])]);
        assert_eq!(status::local_pass(&mut api, HEAD, "push")?, want);
        assert_eq!(api.called[1], format!("git/commits/{OLD}"));
        assert_eq!(api.called.len(), if tree == HEAD { 3 } else { 2 });
    }
    let mut api = Api::fixture(vec![json!({"parents":[{"sha":OLD}]})]);
    assert!(!status::local_pass(&mut api, HEAD, "push")?);
    Ok(())
}
#[test]
fn manual_run_never_reads_statuses() -> Result<()> {
    let mut api = Api::fixture(vec![]);
    assert!(!status::local_pass(&mut api, HEAD, "workflow_dispatch")?);
    assert!(api.called.is_empty());
    Ok(())
}
#[test]
fn local_commit_from_head_or_branch() {
    for (source, event) in [("HEAD", "commit (amend): fix"), (REF, "commit: note")] {
        let line = format!("{source} {HEAD} {REF} {OLD}\n");
        assert_eq!(
            controller::admission("origin", ORIGIN, &line, HEAD, event),
            Some((HEAD, REF))
        );
    }
}
#[test]
fn reject_remote_or_noncommit_updates() {
    let ok = format!("HEAD {HEAD} {REF} {OLD}");
    for line in [
        format!("(delete) {} {REF} {HEAD}", "0".repeat(40)),
        format!("refs/tags/v1 {HEAD} {REF} {OLD}"),
        format!("HEAD {HEAD} refs/tags/v1 {OLD}"),
        format!("HEAD {HEAD} refs/heads/main {OLD}"),
        format!("HEAD {OLD} {REF} {HEAD}"),
        format!("HEAD {HEAD} {REF} {HEAD}"),
        "invalid".into(),
    ] {
        assert!(controller::admission("origin", ORIGIN, &line, HEAD, "commit: push").is_none());
    }
    for (r, u, e) in [
        ("upstream", ORIGIN, "commit: push"),
        ("origin", "https://github.com/fork/repo.git", "commit: push"),
        ("origin", ORIGIN, "checkout: fetch"),
    ] {
        assert!(controller::admission(r, u, &ok, HEAD, e).is_none());
    }
}
#[test]
fn clean_exit_requires_full_suite() {
    let passed = "Camera tests passed: 149\n";
    for (code, log, want) in [
        (65, passed, "failure"),
        (130, passed, "error"),
        (0, "TEST SUCCEEDED", "error"),
        (0, "Camera tests passed: 99", "error"),
        (0, "Camera tests passed: 103 unexpected", "error"),
        (0, passed, "success"),
    ] {
        assert_eq!(controller::verdict(code, log).0, want);
    }
}
#[test]
fn hook_and_job_drop_inherited_credentials() -> Result<()> {
    let temp = Temp::new();
    let root = &temp.0;
    let cmd = controller::worker(root, Path::new("/tmp/home"))?;
    assert_eq!(cmd.get_current_dir(), Some(root.as_path()));
    assert_eq!(cmd.get_envs().count(), 3);
    assert_eq!(cmd.get_args().next().unwrap(), "drain");
    let config = controller::Config {
        state: root.clone(),
        repo: root.clone(),
        mbq: root.join("mbq"),
    };
    let cmd = config.job(HEAD, root)?;
    let env: HashMap<_, _> = cmd
        .get_envs()
        .map(|(k, v)| (k.to_str().unwrap(), v.unwrap()))
        .collect();
    assert_eq!(env.len(), 7);
    assert_eq!(env["HOME"], root.join("home").as_os_str());
    assert_eq!(env["DIMPLE_CI_TOOLS"], root.join(TOOLS).as_os_str());
    assert_eq!(
        env["DIMPLE_CI_DEVICE_NAME"],
        format!("Camera-{HEAD}").as_str()
    );
    assert!(!env.contains_key("GH_TOKEN"));
    assert_eq!(cmd.get_args().last().unwrap(), "ci/mat-scan.sh");
    Ok(())
}

struct Fake {
    now: SystemTime,
    delay: Duration,
    head: &'static str,
    published: Vec<String>,
    starts: usize,
    cleaned: usize,
    alive: bool,
    outage: bool,
}
#[derive(Default)]
struct Process {
    exit: Option<i32>,
    stopped: bool,
}
impl controller::Runtime for Fake {
    type Process = Process;
    fn now(&self) -> SystemTime {
        self.now
    }
    fn remote(&mut self, reference: &str) -> Result<String> {
        assert_eq!(reference, REF);
        self.now += self.delay;
        Ok(self.head.into())
    }
    fn publish(&mut self, rev: &str, state: &str, _: &str) -> Result<()> {
        assert_eq!(rev, HEAD);
        if self.outage {
            return Err("offline".into());
        }
        self.published.push(state.into());
        Ok(())
    }
    fn queued(&mut self, _: &str) -> Result<bool> {
        Ok(self.alive)
    }
    fn start(&mut self, _: &str) -> Result<Process> {
        self.starts += 1;
        Ok(Process::default())
    }
    fn poll(&self, proc: &mut Process) -> Result<Option<i32>> {
        Ok(proc.exit)
    }
    fn stop(&self, proc: &mut Process) -> Result<()> {
        proc.stopped = true;
        Ok(())
    }
    fn cleanup(&mut self, _: &str) -> Result<()> {
        self.cleaned += 1;
        Ok(())
    }
}

struct Queue {
    root: Temp,
    ticket: PathBuf,
    runtime: Fake,
    active: HashMap<String, Process>,
}
impl Queue {
    fn new() -> Result<Self> {
        let root = Temp::new();
        private_dir(&root.0.join("pending"), true)?;
        controller::enqueue(&root.0, HEAD, REF)?;
        let ticket = root.0.join("pending").join(format!("{HEAD}.request"));
        let now = ticket.metadata()?.modified()?;
        let runtime = Fake {
            now,
            delay: Duration::ZERO,
            head: HEAD,
            published: vec![],
            starts: 0,
            cleaned: 0,
            alive: false,
            outage: false,
        };
        Ok(Self {
            root,
            ticket,
            runtime,
            active: HashMap::new(),
        })
    }
    fn tick(&mut self) -> Result<()> {
        controller::tick(
            &mut self.runtime,
            &self.root.0,
            &self.ticket,
            &mut self.active,
        )
    }
    fn complete(&mut self) -> Result<PathBuf> {
        let log = self.root.0.join(format!("{HEAD}.log"));
        fs::write(&log, "Camera tests passed: 150\n")?;
        self.active.get_mut(HEAD).unwrap().exit = Some(0);
        Ok(log)
    }
}
#[test]
fn duplicate_request_uses_first_admission_and_date() -> Result<()> {
    let q = Queue::new()?;
    controller::enqueue(&q.root.0, HEAD, "refs/heads/different")?;
    assert_eq!(read(&q.ticket)?, REF.as_bytes());
    assert_eq!(q.ticket.metadata()?.modified()?, q.runtime.now);
    Ok(())
}
#[test]
fn wait_for_confirmed_push_but_never_past_thirty_seconds() -> Result<()> {
    let mut q = Queue::new()?;
    q.runtime.head = OLD;
    q.tick()?;
    assert_eq!(q.runtime.starts, 0);
    assert!(q.ticket.exists());
    q.runtime.head = HEAD;
    q.runtime.delay = Duration::from_secs(31);
    q.tick()?;
    assert_eq!(q.runtime.starts, 0);
    assert!(q.runtime.published.is_empty());
    assert!(!q.ticket.exists());
    Ok(())
}
#[test]
fn superseded_and_expired_work_is_cancelled_via_mbq() -> Result<()> {
    for superseded in [true, false] {
        let mut q = Queue::new()?;
        q.tick()?;
        if superseded {
            q.runtime.head = OLD;
        } else {
            q.runtime.now += Duration::from_secs(35 * 60 + 1);
        }
        q.tick()?;
        assert!(q.active[HEAD].stopped);
        assert_eq!(q.runtime.cleaned, 0);
    }
    Ok(())
}
#[test]
fn successful_job_cleans_only_its_ticket() -> Result<()> {
    let mut q = Queue::new()?;
    q.tick()?;
    q.complete()?;
    q.tick()?;
    assert_eq!(q.runtime.published, ["pending", "success"]);
    assert_eq!(q.runtime.cleaned, 1);
    assert!(!q.ticket.exists());
    assert!(q.active.is_empty());
    Ok(())
}
#[test]
fn offline_publication_retries_only_saved_verdict() -> Result<()> {
    let mut q = Queue::new()?;
    q.tick()?;
    let log = q.complete()?;
    q.runtime.outage = true;
    assert!(q.tick().is_err());
    fs::remove_file(log)?;
    q.runtime.outage = false;
    q.tick()?;
    assert_eq!(q.runtime.published, ["pending", "success"]);
    assert_eq!(q.runtime.starts, 1);
    assert_eq!(q.runtime.cleaned, 1);
    assert!(!q.ticket.with_extension("result").exists());
    Ok(())
}
#[test]
fn surviving_process_group_is_never_restarted_or_deleted() -> Result<()> {
    let mut q = Queue::new()?;
    fs::write(q.ticket.with_extension("running"), b"")?;
    q.runtime.alive = true;
    q.tick()?;
    assert_eq!(q.runtime.cleaned, 0);
    assert_eq!(q.runtime.starts, 0);
    q.runtime.alive = false;
    q.tick()?;
    assert_eq!(q.runtime.published, ["error"]);
    assert_eq!(q.runtime.cleaned, 1);
    assert!(!q.ticket.exists());
    Ok(())
}

fn destination(root: &Path) -> Result<install::Destination> {
    let state = root.join("state 'local'");
    private_dir(&state, true)?;
    let d = install::Destination {
        state,
        hook: root.join("hooks/pre-push"),
        repo: root.join("repo"),
        mbq: root.join("mbq"),
    };
    for name in [CLI, TOOLS] {
        fs::write(root.join(name), name.as_bytes())?;
    }
    Ok(d)
}

#[test]
fn optional_read_only_migration_check() -> Result<()> {
    // Explicitly enabled for the one-time upgrade. Read only the common
    // hook, fixed configuration and installed source checksum. Never run a
    // prior launcher, acquire a lock or write to the installation.
    let Some(path) = env::var_os("DIMPLE_CHECK_MIGRATION_STATE") else {
        return Ok(());
    };
    let state = PathBuf::from(path);
    private_dir(&state, false)?;
    let common = PathBuf::from(output(
        Command::new("git").args(["rev-parse", "--path-format=absolute", "--git-common-dir"]),
        25,
    )?)
    .canonicalize()?;
    let mbq = PathBuf::from(env::var_os("DIMPLE_CHECK_MIGRATION_MBQ").ok_or("missing MBQ path")?);
    let dest = install::Destination {
        repo: common
            .parent()
            .ok_or("missing canonical repository")?
            .to_path_buf(),
        hook: common.join("hooks/pre-push"),
        state,
        mbq,
    };
    assert!(dest.verify(true)?);
    Ok(())
}

#[test]
fn versioned_install_retains_config_and_prior_binaries() -> Result<()> {
    let tmp = Temp::new();
    let dst = destination(&tmp.0)?;
    dst.switch(OLD, &tmp.0, false)?;
    assert_eq!(read(&dst.hook)?, dst.script(OLD)?);
    let config = read(&dst.state.join("config.json"))?;
    let script = String::from_utf8(dst.script(OLD)?)?;
    assert!(script.contains("'\"'\"'"));
    dst.switch(HEAD, &tmp.0, false)?;
    assert_eq!(read(&dst.state.join("config.json"))?, config);
    assert_eq!(read(&dst.hook)?, dst.script(HEAD)?);
    assert_eq!(dst.hook.metadata()?.permissions().mode() & 0o777, 0o700);
    for id in [OLD, HEAD] {
        assert_eq!(
            read(&dst.state.join("bin").join(id).join(CLI))?,
            CLI.as_bytes()
        );
    }
    Ok(())
}
#[test]
fn reject_foreign_hook_and_linked_or_changed_state() -> Result<()> {
    let tmp = Temp::new();
    let dst = destination(&tmp.0)?;
    dst.switch(HEAD, &tmp.0, false)?;
    fs::write(&dst.hook, "unrelated")?;
    assert!(dst.switch(OLD, &tmp.0, true).is_err());
    assert_eq!(read(&dst.hook)?, b"unrelated");
    fs::remove_file(&dst.hook)?;
    symlink(tmp.0.join("missing"), &dst.hook)?;
    assert!(dst.verify(true).is_err());
    fs::remove_file(&dst.hook)?;
    fs::write(dst.state.join("config.json"), "{}")?;
    assert!(dst.verify(false).is_err());
    fs::set_permissions(&dst.state, fs::Permissions::from_mode(0o755))?;
    assert!(private_dir(&dst.state, false).is_err());
    Ok(())
}

#[test]
fn active_lock_pending_result_and_worktree_prevent_switch() -> Result<()> {
    let tmp = Temp::new();
    let d = destination(&tmp.0)?;
    let locks = d.idle()?;
    assert!(d.idle().is_err());
    drop(locks);
    let drain = append(&d.state.join("drain.lock"))?;
    drain.lock()?;
    assert!(d.idle().is_err());
    drop(drain);
    let saved = d.state.join("pending").join(format!("{HEAD}.result"));
    fs::write(&saved, "saved")?;
    assert!(d.idle().is_err());
    fs::remove_file(saved)?;
    let job = d.state.join(format!("job-{HEAD}"));
    fs::create_dir(&job)?;
    assert!(d.idle().is_err());
    fs::remove_dir(job)?;
    assert!(d.idle().is_ok());
    Ok(())
}

#[test]
fn only_immutable_regular_files_reach_an_export() -> Result<()> {
    let root = Temp::new();
    let repo = root.0.join("fixture");
    fs::create_dir_all(repo.join("ci"))?;
    let git = |args: &[&str]| -> Result<String> {
        output(
            Command::new("git")
                .current_dir(&repo)
                .env_clear()
                .env("PATH", PATH)
                .env("HOME", &root.0)
                .args([
                    "-c",
                    "user.name=ichen27",
                    "-c",
                    "user.email=ivan27chen@gmail.com",
                    "-c",
                    "core.hooksPath=/dev/null",
                ])
                .args(args),
            15,
        )
    };
    git(&["init", "-q"])?;
    fs::write(repo.join("ci/input"), b"reviewed\0bytes")?;
    fs::write(repo.join("ignored"), b"other")?;
    git(&["add", "."])?;
    let tree = git(&["write-tree"])?;
    assert!(!controller::qualified(&repo, &tree)?);
    fs::create_dir_all(repo.join("ci/camera"))?;
    fs::write(repo.join("ci/camera/Cargo.toml"), "dimple-camera-tools")?;
    git(&["add", "ci/camera/Cargo.toml"])?;
    assert!(!controller::qualified(&repo, &git(&["write-tree"])?)?);
    fs::create_dir_all(repo.join(".github/workflows"))?;
    fs::write(
        repo.join(".github/workflows/checks.yml"),
        "dimple-camera-ci",
    )?;
    fs::write(repo.join("ci/mat-scan.sh"), "DIMPLE_CI_TOOLS")?;
    git(&["add", ".github/workflows/checks.yml", "ci/mat-scan.sh"])?;
    assert!(!controller::qualified(&repo, &git(&["write-tree"])?)?);
    fs::create_dir_all(repo.join("iOS/Tools"))?;
    fs::write(repo.join("iOS/Tools/stage-models.sh"), "DIMPLE_CI_TOOLS")?;
    git(&["add", "iOS/Tools/stage-models.sh"])?;
    assert!(controller::qualified(&repo, &git(&["write-tree"])?)?);
    // A different worktree at an unconverted tree still uses hosted CI.
    assert!(!controller::qualified(&repo, &tree)?);
    fs::write(repo.join("ci/input"), b"modified")?;
    let out = root.0.join("export");
    export::tracked(&repo, &tree, &out, &["ci"])?;
    assert_eq!(read(&out.join("ci/input"))?, b"reviewed\0bytes");
    assert!(!out.join("ignored").exists());
    symlink("../ignored", repo.join("ci/link"))?;
    git(&["add", "ci/link"])?;
    let linked = git(&["write-tree"])?;
    assert!(export::tracked(&repo, &linked, &root.0.join("links"), &["ci"]).is_err());
    for invalid in [
        "/absolute",
        "ci/../other",
        "ci/.git/config",
        "ci//double",
        "unlisted",
    ] {
        assert!(export::check_path(invalid, &["ci"]).is_err());
    }
    Ok(())
}

#[test]
fn match_only_our_live_jobs_and_refuse_unknown_queue_schema() -> Result<()> {
    for (state, active) in [
        ("queued", true),
        ("running", true),
        ("held", true),
        ("stopping", true),
        ("cancelled", false),
        ("succeeded", false),
    ] {
        let jobs = json!({"jobs":[{"status":state,"label":format!("Camera {}",&HEAD[..12]),"project":"Dimple","agent":"Camera"}]});
        assert_eq!(controller::queue_active(&jobs, None)?, active);
        assert_eq!(controller::queue_active(&jobs, Some(HEAD))?, active);
        assert!(!controller::queue_active(&jobs, Some(OLD))?);
    }
    assert!(controller::queue_active(&json!({}), None).is_err());
    Ok(())
}

#[test]
fn a_missing_log_finishes_with_an_error_instead_of_rerunning() -> Result<()> {
    let mut q = Queue::new()?;
    q.tick()?;
    let log = q.complete()?;
    fs::remove_file(log)?;
    q.tick()?;
    assert_eq!(q.runtime.published, ["pending", "error"]);
    assert_eq!(q.runtime.starts, 1);
    assert_eq!(q.runtime.cleaned, 1);
    assert!(q.active.is_empty());
    Ok(())
}
