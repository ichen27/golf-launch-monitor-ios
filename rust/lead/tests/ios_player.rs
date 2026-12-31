//! A web-only override must never turn a missing native player into a successful build.
use std::{path::Path, process::Command};

#[test]
fn device_and_simulator_require_their_own_unity_export() -> std::io::Result<()> {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../iOS/Tools/embed-golf.sh");
    for (platform, target) in [("iphoneos", "ios"), ("iphonesimulator", "sim")] {
        let output = tempfile::tempdir()?;
        let result = Command::new("bash")
            .arg(&script)
            .env("PLATFORM_NAME", platform)
            .env("TARGET_BUILD_DIR", output.path())
            .env("WRAPPER_NAME", "SwingScope.app")
            .env("GOLF_SIMULATOR_DIR", output.path())
            .env("GOLF_PLAYER_DIR", output.path())
            .env("SWINGSCOPE_WEB_ONLY", "YES")
            .output()?;
        assert!(!result.status.success(), "{platform}");
        let error = String::from_utf8_lossy(&result.stderr);
        assert!(
            error.contains(&format!("build-golf.sh {target}")),
            "{platform}: {error}"
        );
    }
    Ok(())
}
