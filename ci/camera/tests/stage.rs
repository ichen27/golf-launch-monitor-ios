//! Process-level isolated camera host. No developer shell, app build,
//! training checkout or package cache is available to the helper.
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};
struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[test]
fn isolated_camera_host() {
    let root = std::env::temp_dir().join(format!("dimple-isolated-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let _cleanup = Scratch(root.clone());
    let app = root.join("Dimple.app");
    for name in ["Fixtures", "audio", "Tools"] {
        fs::create_dir(root.join(name)).unwrap();
    }
    fs::write(root.join("Fixtures/FlightProfile.json"), "[1,2,3,4,5]").unwrap();
    fs::write(root.join("audio/state.ready.mp3"), "prompt").unwrap();
    fs::write(root.join("audio/log.json"), "private").unwrap();
    let binary = env!("CARGO_BIN_EXE_dimple-camera-tools");
    let candidate = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../iOS/Tools/stage-models.sh");
    fs::copy(candidate, root.join("Tools/stage-models.sh")).unwrap();
    let status = Command::new("/bin/bash")
        .arg(root.join("Tools/stage-models.sh"))
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("SRCROOT", &root)
        .env("TARGET_BUILD_DIR", &root)
        .env("UNLOCALIZED_RESOURCES_FOLDER_PATH", "Dimple.app")
        .env("DIMPLE_CI_TOOLS", binary)
        .env("DIMPLE_VOICE_DIR", root.join("audio"))
        .status()
        .unwrap();
    assert!(status.success());
    assert_eq!(
        fs::read_to_string(app.join("Fixtures/FlightProfile.json")).unwrap(),
        "[1,2,3,4,5]"
    );
    assert_eq!(
        fs::read_to_string(app.join("DimpleVoice/state.ready.mp3")).unwrap(),
        "prompt"
    );
    assert_eq!(fs::read_dir(app.join("DimpleVoice")).unwrap().count(), 1);
}
