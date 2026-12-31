//! Offline phone vocabulary and private MP3 inventory. No speech service requests.
use super::*;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, process::Command};

fn words(n: usize) -> String {
    const SMALL: [&str; 20] = [
        "zero",
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
    ];
    const TENS: [&str; 10] = [
        "zero", "ten", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
    ];
    match n {
        0..=19 => SMALL[n].into(),
        20..=99 => match n % 10 {
            0 => TENS[n / 10].into(),
            units => format!("{}-{}", TENS[n / 10], SMALL[units]),
        },
        _ => match n % 100 {
            0 => format!("{} hundred", SMALL[n / 100]),
            r @ 1..=9 => format!("{} oh {}", SMALL[n / 100], SMALL[r]),
            r => format!("{} {}", SMALL[n / 100], words(r)),
        },
    }
}
fn spoken(n: usize) -> String {
    let mut text = words(n);
    text[..1].make_ascii_uppercase();
    text
}
fn prompts() -> BTreeMap<String, String> {
    let mut phrases = BTreeMap::new();
    for (key, text) in [
        ("club.driver", "Driver."),
        ("club.pw", "Pitching wedge."),
        ("club.gw", "Gap wedge."),
        ("club.sw", "Sand wedge."),
        ("club.lw", "Lob wedge."),
        ("state.ready", "Ready."),
        ("state.no_read", "No read. Try again."),
        ("state.launch_only", "Launch saved. Carry unavailable."),
        ("state.no_ball", "Place a ball in the zone."),
        ("state.aim", "Check your aim line."),
        ("state.moved", "Camera moved. Check your setup."),
        ("state.paused", "Paused."),
        ("state.error", "Recording stopped. Check setup."),
        ("state.foam", "Foam ball. Distances are simulated."),
        ("state.clarify", "Which club?"),
        ("state.unsupported", "That club is unavailable."),
        ("state.short", "Under one yard of carry."),
    ] {
        phrases.insert(key.into(), text.into());
    }
    for (key, name, start) in [("i", "iron", 2), ("h", "hybrid", 2), ("w", "wood", 3)] {
        for n in start..=9 {
            phrases.insert(format!("club.{n}{key}"), format!("{} {name}.", spoken(n)));
        }
    }
    for n in (44..=64).step_by(2) {
        phrases.insert(
            format!("club.{n}deg"),
            format!("{} degree wedge.", spoken(n)),
        );
    }
    for n in 1..=400 {
        phrases.insert(format!("carry.{n:03}"), format!("{} carry.", spoken(n)));
    }
    for n in 1..=100 {
        let unit = if n == 1 { "yard" } else { "yards" };
        for side in ["left", "right"] {
            phrases.insert(
                format!("{side}.{n:03}"),
                format!("{} {unit} {side}.", spoken(n)),
            );
        }
    }
    phrases
}
fn duration(probe: &Value) -> Option<f64> {
    let [track] = probe["streams"].as_array()?.as_slice() else {
        return None;
    };
    let number = |key: &str| {
        track[key]
            .as_f64()
            .or_else(|| track[key].as_str()?.parse::<f64>().ok())
    };
    let seconds = number("duration")?;
    (track["codec_name"] == "mp3"
        && number("sample_rate") == Some(44100.)
        && seconds > 0.2
        && seconds < 5.)
        .then_some(seconds)
}
pub fn inventory(folder: Option<&Path>) -> Result<Value> {
    let words = prompts();
    let Some(folder) = folder else {
        return Ok(serde_json::to_value(words)?);
    };
    if !folder.is_dir() {
        return Err("expected a directory of private prompt recordings".into());
    }
    let mut clips = BTreeMap::new();
    let mut missing = BTreeMap::new();
    let mut chars = 0;
    for (key, text) in &words {
        let name = format!("{key}.mp3");
        let clip = folder.join(&name);
        if !clip.is_file() {
            missing.insert(key, text);
            chars += text.chars().count();
            continue;
        }
        let probe = Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-protocol_whitelist",
                "file",
                "-show_entries",
                "stream=codec_name,sample_rate,duration",
                "-of",
                "json",
            ])
            .arg(clip.canonicalize()?)
            .output()?;
        if !probe.status.success() {
            return Err(format!("could not inspect {name}").into());
        }
        let seconds = duration(&serde_json::from_slice(&probe.stdout)?)
            .ok_or_else(|| format!("unexpected audio in {name}"))?;
        let seconds: f64 = format!("{seconds:.3}").parse()?;
        let digest = Sha256::digest(fs::read(clip)?);
        clips.insert(
            key,
            json!({"text":text,"seconds":seconds,"sha256":format!("{digest:x}")}),
        );
    }
    let mut unexpected = Vec::new();
    for entry in fs::read_dir(folder)? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if name
            .strip_suffix(".mp3")
            .is_some_and(|key| !words.contains_key(key))
        {
            unexpected.push(name);
        }
    }
    unexpected.sort();
    Ok(
        json!({"ready":clips.len(),"missing_characters":chars,"missing":missing,"unexpected":unexpected,"clips":clips}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn phone_prompt_vocabulary() {
        let all = prompts();
        assert_eq!(all.len(), 651);
        for (key, text) in [
            ("club.64deg", "Sixty-four degree wedge."),
            ("club.7i", "Seven iron."),
            ("carry.105", "One oh five carry."),
            ("carry.154", "One fifty-four carry."),
            ("carry.400", "Four hundred carry."),
            ("left.001", "One yard left."),
            ("right.100", "One hundred yards right."),
        ] {
            assert_eq!(all[key], text);
        }
        assert!(!all.contains_key("club.2w"));
    }
    #[test]
    fn requires_one_short_mp3_track() {
        let good = json!({"codec_name":"mp3","sample_rate":"44100","duration":"0.3256"});
        let mut probe = json!({"streams":[good]});
        assert_eq!(duration(&probe), Some(0.3256));
        assert!(duration(&json!({"streams":[good,good]})).is_none());
        for (key, value) in [
            ("codec_name", json!("aac")),
            ("sample_rate", json!(48000)),
            ("duration", json!("NaN")),
            ("duration", json!(5)),
            ("duration", json!(0.2)),
        ] {
            probe["streams"][0] = good.clone();
            probe["streams"][0][key] = value;
            assert!(duration(&probe).is_none());
        }
    }
}
