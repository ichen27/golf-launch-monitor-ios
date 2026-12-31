//! Export blobs directly from the local Git object store. This keeps smudge
//! filters, hooks, replacement objects and link targets out of the job.
use super::*;
use std::io::{BufRead, BufReader};

pub(crate) const CAMERA_INPUTS: &[&str] = &[
    "ci",
    "iOS",
    "course/layout.json",
    "examples/pebble/index.html",
    "examples/range/range.html",
];

fn git(repo: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.env("GIT_NO_LAZY_FETCH", "1")
        .args(["--no-replace-objects", "-C"])
        .arg(repo);
    cmd
}

pub(crate) fn check_path<'a>(name: &'a str, roots: &[&str]) -> Result<&'a Path> {
    if name
        .split('/')
        .any(|c| matches!(c, "" | "." | "..") || c.eq_ignore_ascii_case(".git"))
        || !roots.iter().any(|r| Path::new(name).starts_with(r))
    {
        return Err("unsafe tracked camera input".into());
    }
    Ok(Path::new(name))
}

pub(crate) fn tracked(repo: &Path, rev: &str, dst: &Path, roots: &[&str]) -> Result<()> {
    if !sha(rev) {
        return Err("expected a full local commit ID".into());
    }
    let tree = git(repo)
        .args(["ls-tree", "--full-tree", "-r", "-z", rev, "--"])
        .args(roots)
        .output()?;
    if !tree.status.success() {
        return Err("cannot enumerate camera inputs".into());
    }
    let mut paths = vec![];
    for row in std::str::from_utf8(&tree.stdout)?.split_terminator('\0') {
        let (entry, name) = row.split_once('\t').ok_or("malformed Git entry")?;
        let fields = entry.split_ascii_whitespace().collect::<Vec<_>>();
        let [mode, "blob", oid] = fields.as_slice() else {
            return Err("non-blob camera input".into());
        };
        let permissions = match *mode {
            "100644" => 0o600,
            "100755" => 0o700,
            _ => return Err("unsupported camera entry type".into()),
        };
        if !sha(oid) {
            return Err("invalid Git blob".into());
        }
        paths.push((check_path(name, roots)?, *oid, permissions));
    }
    if roots
        .iter()
        .any(|r| !paths.iter().any(|(name, _, _)| name.starts_with(r)))
    {
        return Err("camera inputs missing at revision".into());
    }
    let mut git = git(repo)
        .args(["cat-file", "--batch"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut writer = git.stdin.take().ok_or("missing Git stdin")?;
    let mut reader = BufReader::new(git.stdout.take().ok_or("missing Git stdout")?);
    let result = (|| -> Result<()> {
        for (path, oid, mode) in paths {
            writeln!(writer, "{oid}")?;
            let mut line = String::new();
            reader.read_line(&mut line)?;
            let n = line
                .trim_end()
                .strip_prefix(&format!("{oid} blob "))
                .ok_or("invalid Git response")?
                .parse::<u64>()?;
            let out = dst.join(path);
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(out.parent().ok_or("invalid export path")?)?;
            let mut file = OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(mode)
                .open(&out)?;
            if std::io::copy(&mut reader.by_ref().take(n), &mut file)? != n {
                return Err("incomplete Git blob".into());
            }
            let mut newline = [0u8];
            reader.read_exact(&mut newline)?;
            if newline != *b"\n" {
                return Err("invalid Git response".into());
            }
        }
        Ok(())
    })();
    drop(writer);
    drop(reader);
    let status = git.wait()?;
    result?;
    if !status.success() {
        return Err("Git blob export failed".into());
    }
    Ok(())
}
