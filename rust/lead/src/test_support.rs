//! Private scratch space for each test invocation, including concurrent cases.
use std::{
    fs, io,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

pub(crate) struct Temp(pub(crate) PathBuf);

impl Temp {
    pub(crate) fn new() -> io::Result<Self> {
        // macOS may give two threads the same wall-clock timestamp. Reserve
        // each directory atomically and never reuse a leftover from an old run.
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        loop {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!("lead-test-{}-{id}", std::process::id()));
            match builder.create(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(err) => return Err(err),
            }
        }
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn scratch_directories_are_independent() -> io::Result<()> {
    let dirs = std::thread::scope(|scope| {
        let peers: Vec<_> = (0..8).map(|_| scope.spawn(Temp::new)).collect();
        peers
            .into_iter()
            .map(|job| job.join().unwrap())
            .collect::<io::Result<Vec<_>>>()
    })?;
    let paths: std::collections::BTreeSet<_> = dirs.iter().map(|dir| dir.0.clone()).collect();
    assert_eq!(paths.len(), dirs.len());
    assert!(paths.iter().all(|path| path.is_dir()));
    drop(dirs);
    assert!(paths.iter().all(|path| !path.exists()));
    Ok(())
}
