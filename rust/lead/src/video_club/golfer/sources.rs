//! SHA-256 pins for the original MakeHuman base, targets and eye and skin maps.
use super::*;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::PathBuf;
const PACK: &str = "b542127a8e25547c7c29c19f2d1d2adb9a664c80396ecd694095dbc8028a0107";
const FILES: [(&str, &str); 12] = [
    (
        "3dobjs/base.obj",
        "8e761e6624b8f54536409135d1636da63b32486a90d4897f84e121d144f6fb4c",
    ),
    (
        "eyes/high-poly/high-poly.mhclo",
        "b183cfe37120ab726f9b3f2ea6cd3a64c44ce7b4bd91a77c841cf70c04f83a0d",
    ),
    (
        "eyes/high-poly/high-poly.obj",
        "da2493215b708a344c33dc72f2a9a5b8fa985dcc5a70ad3b208995cf871da8e1",
    ),
    (
        "eyes/materials/brown_eye.png",
        "4659691c7295ad6206c78b003e5fd0e5f91dcd53032fa914a229bb48cabe424b",
    ),
    (
        "rigs/default_weights.mhw",
        "0f3641d651ae3d00ad6b4ccee43142edb109d3bd909d27d9e4139ef1beed8625",
    ),
    (
        "targets/macrodetails/african-male-young.target",
        "894abc1fbb3d28543a51fef16f89d5d4bdf9aa2e1534413339811a3d47818b7d",
    ),
    (
        "targets/macrodetails/asian-female-young.target",
        "095fe79694fa19e1fe98d93009ec116199bd524e081c640351a10eccf2cca1eb",
    ),
    (
        "targets/macrodetails/asian-male-young.target",
        "ed2e8c191cb6b87b4a2d97c80486acb2604fa549316c7aa2a738a5d5a14334dc",
    ),
    (
        "targets/macrodetails/caucasian-female-young.target",
        "118379f6e8ba9266247fdb8788a20e1df40a239f97ced0b9905bcbcc74f6e820",
    ),
    (
        "targets/macrodetails/caucasian-male-young.target",
        "70e228ba7164737dae664454394536fc5935fa48d333c1a97d77e2dc6eacc5f5",
    ),
    (
        "targets/macrodetails/universal-female-young-maxmuscle-averageweight.target",
        "2e56b09b44a8497b927585447fdaac5ea7293521d1f3a3df1059495873c53f4e",
    ),
    (
        "targets/macrodetails/universal-male-young-maxmuscle-averageweight.target",
        "c171ff9cc95e96273beb3e3b1969a01988c2d4982ebc6fe04bf81cf72ee3b295",
    ),
];
const MAPS: [(&str, &str); 3] = [
    (
        "blue",
        "f50016a5507fc687dc8df06599c8ea48de950cd185de33a71cafc1319ddab4d5",
    ),
    (
        "coral",
        "ced478cfdd2b86391f0f92a4408b287ad70adb0dd0e9271ba606d0b028b47c6b",
    ),
    (
        "pine",
        "b2a6ac8cd4f9febdb447368e29c76cd68410bb66e46d9dcfa2d5f75126eea8fc",
    ),
];
pub(super) struct Sources {
    pub data: PathBuf,
    pub maps: BTreeMap<&'static str, Vec<u8>>,
}
pub(super) fn verify(source: &Path, pack: &Path) -> Result<Sources> {
    let mut maps = BTreeMap::new();
    if pack.is_dir() {
        for (name, _) in MAPS {
            maps.insert(
                name,
                fs::read(pack.join(format!("{name}.png"))).map_err(error)?,
            );
        }
    } else {
        if rig::pose::digest(pack)? != PACK {
            return Err("check the system asset pack version".into());
        }
        let mut zip = zip::ZipArchive::new(fs::File::open(pack).map_err(error)?).map_err(error)?;
        for (name, folder) in [
            ("coral", "middleage_african_male"),
            ("blue", "young_asian_male"),
            ("pine", "young_caucasian_female"),
        ] {
            let prefix = format!("skins/{folder}/");
            let filenames: Vec<_> = zip
                .file_names()
                .filter(|file| {
                    file.starts_with(&prefix)
                        && (file.ends_with("_diffuse.png") || file.ends_with("_diffuse3.png"))
                })
                .map(str::to_owned)
                .collect();
            let [file] = filenames.as_slice() else {
                return Err(format!("expected one diffuse map for {name}"));
            };
            let mut bytes = Vec::new();
            zip.by_name(file)
                .map_err(error)?
                .read_to_end(&mut bytes)
                .map_err(error)?;
            maps.insert(name, bytes);
        }
    }
    for (name, expected) in MAPS {
        if format!("{:x}", Sha256::digest(&maps[name])) != expected {
            return Err(format!("unexpected skin texture {name}"));
        }
    }
    let data = source.join("makehuman/data");
    for (key, digest) in FILES {
        if rig::pose::digest(&data.join(key))? != digest {
            return Err(format!("unexpected MakeHuman asset {key}"));
        }
    }
    Ok(Sources { data, maps })
}
