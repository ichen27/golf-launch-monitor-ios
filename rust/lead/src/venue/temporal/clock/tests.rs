use super::*;
use crate::impact::contact::random::Rng;
fn movie(contact: f64, hidden: std::ops::Range<usize>, velocity: [f64; 2], club: bool) -> Vec<u8> {
    let mut image = vec![0; 40 * SIZE];
    for (i, frame) in image.as_chunks_mut::<SIZE>().0.iter_mut().enumerate() {
        let dt = i as f64 - contact;
        let ball = P::splat(96.) + P::from_array(velocity) * dt.max(0.);
        let edge = (90. + 14. * dt).round_ties_even() as usize;
        for (k, pixel) in frame.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            let (x, y) = (k % SIDE, k / SIDE);
            *pixel = if club && x < edge && x + 20 >= edge && y.abs_diff(96) <= 11 {
                [19, 20, 24]
            } else if !hidden.contains(&i)
                && P::new(x as f64, y as f64).distance_squared(ball) <= 36.
            {
                [244, 220, 49]
            } else {
                [31, 91, 50]
            }
        }
    }
    image
}
const V: [f64; 2] = [14., -7.];
fn standard() -> Vec<u8> {
    movie(20.25, 0..0, V, true)
}
fn wave(stamps: &[f64]) -> Audio {
    let mut rng = Rng::new(123);
    let mut samples = (0..48_000)
        .map(|_| rng.normal() * 0.002)
        .collect::<Vec<_>>();
    for t in stamps {
        let i = ((t / HZ + 0.003 + 0.0065) * 48_000.).round_ties_even() as usize;
        for k in 0..10 {
            samples[i + k] += 0.85 - 0.84 * k as f64 / 9.
        }
    }
    Audio {
        samples,
        sample_rate: 48_000.,
        start_s: 0.,
        latency_s: 0.003,
        propagation_s: 0.0065,
        sync_s: 0.0001,
    }
}
fn fit(images: &[u8], trigger: usize) -> Result<Value> {
    estimate(images, trigger, Timing::default())
}
fn sound(images: &[u8], trigger: usize, audio: &Audio) -> Result<Value> {
    estimate(
        images,
        trigger,
        Timing {
            audio: Some(audio),
            ..Default::default()
        },
    )
}
fn near(hit: &Value, key: &str, x: f64, tol: f64) {
    assert!(
        hit[key].as_f64().is_some_and(|v| (v - x).abs() <= tol),
        "{key} expected {x}, got {hit}"
    )
}
#[test]
fn occluded_launch_recovered_independently_of_trigger() -> Result<()> {
    let img = movie(20.25, 17..23, V, true);
    for trigger in [20, 21, 26] {
        let hit = estimate(
            &img,
            trigger,
            Timing {
                address: Some([95., 97.]),
                ..Default::default()
            },
        )?;
        assert_eq!(hit["accepted"], true, "{hit}");
        assert_eq!(hit["last_visible"], 16);
        assert_eq!(hit["mode"], "trajectory");
        assert_eq!(hit["n_outbound"], 3);
        near(&hit, "visual", 20.25, 0.2);
        near(&hit, "club", 20.25, 0.5);
        near(&hit, "club_px_per_frame", 14., 1.);
        near(&hit, "frame", 20.25, 0.25);
        assert!((0. ..1.).contains(&number(&hit["uncertainty"])?));
        assert!(hit["audio"].is_null());
    }
    Ok(())
}
#[test]
fn long_cover_and_edge_departure_need_independent_support() -> Result<()> {
    near(
        &fit(&movie(20.25, 4..21, V, false), 26)?,
        "frame",
        20.25,
        0.3,
    );
    let fast = movie(20.25, 4..21, [38., 0.], false);
    assert_eq!(fit(&fast, 26)?["reason"], "uncorroborated_cover");
    near(&sound(&fast, 26, &wave(&[20.25]))?, "frame", 20.25, 0.1);
    let one = movie(20.25, 0..0, [87., 0.], false);
    assert_eq!(fit(&one, 24)?["reason"], "uncorroborated_bracket");
    for hit in [
        sound(&one, 24, &wave(&[20.25]))?,
        fit(&movie(20.25, 0..0, [87., 0.], true), 24)?,
    ] {
        assert_eq!(hit["mode"], "bracket");
        assert_eq!(hit["n_outbound"], 1);
        near(&hit, "frame", 20.25, 0.5)
    }
    Ok(())
}
#[test]
fn stale_motion_delayed_reveal_and_adjacent_swings() -> Result<()> {
    let mut pixels = standard();
    assert_eq!(fit(&pixels, 39)?["reason"], "stale_motion");
    for i in 25..37 {
        for y in 75..118 {
            pixels[i * SIZE + 3 * (y * SIDE + 64)..i * SIZE + 3 * (y * SIDE + 123)].fill(25)
        }
    }
    let hit = fit(&pixels, 39)?;
    assert_eq!(hit["n_outbound"], 3);
    near(&hit, "frame", 20.25, 0.25);
    let pair = [
        standard(),
        movie(20.25, 0..0, [0.; 2], true),
        movie(16.3, 0..0, V, true),
    ]
    .concat();
    near(&fit(&pair, 24)?, "frame", 20.25, 0.25);
    assert_eq!(fit(&pair, 64)?["accepted"], false);
    near(&fit(&pair, 101)?, "frame", 96.3, 0.25);
    Ok(())
}
#[test]
fn acoustic_delay_clock_and_isolation() -> Result<()> {
    let images = standard();
    let mut pulse = wave(&[20.25]);
    pulse.start_s = 12.5;
    let times = (0..40).map(|k| k as f64 / HZ + 12.5).collect::<Vec<_>>();
    let hit = estimate(
        &images,
        23,
        Timing {
            times: Some(&times),
            audio: Some(&pulse),
            ..Default::default()
        },
    )?;
    assert_eq!(hit["accepted"], true);
    near(&hit, "audio", 20.25, 0.01);
    assert!(
        number(&hit["audio_snr_db"])? > 16.
            && number(&hit["uncertainty"])? < number(&fit(&images, 23)?["uncertainty"])?
    );
    let expected = fit(&images, 25)?;
    for pcm in [
        wave(&[]),
        wave(&[20.25, 22.25]),
        Audio {
            sync_s: 0.01,
            ..wave(&[20.25])
        },
    ] {
        assert_eq!(sound(&images, 25, &pcm)?, expected)
    }
    let hit = sound(&images, 24, &wave(&[22.5]))?;
    assert_eq!(hit["conflicts"], json!(["audio"]));
    assert!(hit["frame"].is_null());
    Ok(())
}
#[test]
fn gap_interpolation_and_large_gap_veto() -> Result<()> {
    let images = standard();
    for skip in [1, 2] {
        let mut data = images.clone();
        data.drain((21 - skip) * SIZE..21 * SIZE);
        let t = (0..40)
            .filter(|i| !(21 - skip..21).contains(i))
            .map(|k| k as f64 / HZ)
            .collect::<Vec<_>>();
        let hit = estimate(
            &data,
            22,
            Timing {
                audio: Some(&wave(&[20.25])),
                times: Some(&t),
                ..Default::default()
            },
        )?;
        if skip == 1 {
            near(&hit, "frame", 19.625, 0.03)
        } else {
            assert!(hit["frame"].is_null())
        }
    }
    Ok(())
}
#[test]
fn rest_and_stable_background_required() -> Result<()> {
    for (hidden, v) in [(0..40, V), (0..0, [0.; 2]), (17..40, V), (0..21, V)] {
        let hit = sound(&movie(20.25, hidden, v, true), 24, &wave(&[20.25]))?;
        assert!(hit["frame"].is_null() && hit["accepted"] == false);
    }
    let mut img = movie(20.25, 0..0, [0.; 2], false);
    let mut rng = Rng::new(2);
    let texture: Vec<_> = (0..SIDE * SIDE)
        .map(|_| 10 + rng.index(160) as u8)
        .collect();
    for (i, f) in img.as_chunks_mut::<SIZE>().0.iter_mut().enumerate() {
        for (p, &v) in f.as_chunks_mut::<3>().0.iter_mut().zip(&texture) {
            if p[0] == 31 {
                p[1] = v
            }
        }
        for row in f.as_chunks_mut::<{ 3 * SIDE }>().0 {
            row.rotate_right(3 * (i.saturating_sub(20) * 14 % SIDE))
        }
    }
    assert_eq!(fit(&img, 24)?["reason"], "unstable_background");
    Ok(())
}
#[test]
fn clock_contract_and_cold_start() -> Result<()> {
    let images = standard();
    let d = Timing::default();
    assert_eq!(fit(&images, 0)?["accepted"], false);
    assert_eq!(
        estimate(
            &images,
            24,
            Timing {
                address: Some([60., 50.]),
                ..d
            }
        )?["reason"],
        "no_lock"
    );
    for t in [
        Timing {
            times: Some(&[0.; 40]),
            ..d
        },
        Timing {
            times: Some(&[0.]),
            ..d
        },
        Timing { fps: 0., ..d },
        Timing {
            address: Some([5., f64::NAN]),
            ..d
        },
    ] {
        assert!(estimate(&images, 24, t).is_err())
    }
    assert!(fit(&images[1..], 24).is_err() && fit(&images, 40).is_err());
    Ok(())
}
