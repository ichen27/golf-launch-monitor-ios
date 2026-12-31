use super::*;

fn samples() -> Vec<Event> {
    let mut rng = Rng::new(701);
    (0..CLUBS * HEIGHTS)
        .map(|i| {
            let club = (i / HEIGHTS) as f64;
            let mut e: [f64; 13] = std::array::from_fn(|_| rng.normal());
            e[0] = (821_000_000 + i) as f64;
            e[1] = club;
            e[2] = (i % HEIGHTS) as f64;
            e[3] += 81.;
            e[10] = e[3];
            e[11] = 4000. + club;
            e[12] = 120. + club;
            e
        })
        .collect()
}
#[test]
fn frozen_schedule() {
    let mut ids = BTreeSet::new();
    assert_eq!(
        SPLITS.map(|(_, start, repeats)| {
            let n = CLUBS * HEIGHTS * repeats;
            for i in 0..n {
                assert!(ids.insert(start + i as u32));
            }
            n
        }),
        [16068, 4017, 4017]
    );
    assert!(BANDS.into_iter().flat_map(|(a, b)| a..=b).eq(0..103));
    let mut rows = samples();
    schedule(&rows, SPLITS[1].1, 1).unwrap();
    rows[0] = rows[1];
    assert!(schedule(&rows, SPLITS[1].1, 1).is_err());
}
#[test]
fn only_direct_club_channels_and_row_local_reads() {
    let events = samples();
    let inputs = observe(709, &events[..HEIGHTS * CLUBS]);
    for triple in inputs.as_chunks::<3>().0 {
        for (view, ids) in [(1, &[3, 4][..]), (2, &[2, 4, 6][..])] {
            let r = triple[view].reading;
            for set in [r.values, r.quality, r.sigma] {
                assert!(ids.iter().all(|&i| set[i].is_nan()))
            }
        }
    }
    let targets: Vec<Target> = events
        .iter()
        .flat_map(|e| [e[10..].try_into().unwrap(); 3])
        .collect();
    let m = train(&inputs, &targets).unwrap();
    let saved: Vec<_> = inputs.iter().map(|row| m.predict(row).unwrap()).collect();
    assert!(saved.iter().any(|p| p.estimate.is_none()));
    assert!(saved.iter().any(|p| p.estimate.is_some()));
    for (row, p) in inputs.iter().zip(&saved).rev().step_by(7) {
        assert_eq!(p.baseline[1], 4000. + row.club as f64);
        assert_eq!(p.estimate.is_some(), row.reading.values[0].is_finite());
        assert_eq!(*p, m.predict(row).unwrap());
    }
    assert!(train(&inputs, &targets[1..]).is_err());
}
#[test]
fn all_picker_camera_cells_and_intervals() {
    let rows = samples();
    let predictions: Vec<_> = rows
        .iter()
        .flat_map(|e| {
            let y: Target = e[10..].try_into().unwrap();
            [Prediction {
                baseline: y.map(|x| x + 2.),
                estimate: Some(y.map(|x| x + 1.)),
            }; 3]
        })
        .collect();
    let labels: Vec<_> = (0..CLUBS).map(|i| format!("c{i}")).collect();
    let (cells, report) = report::scores(&labels, &rows, &predictions).unwrap();
    assert_eq!(cells.len(), 1120);
    assert_eq!(cells[0]["families"], 4017);
    assert_eq!(cells[0]["reads"], 12051);
    assert!(cells.iter().all(|c| c["carry_yd_mae"] == 1.));
    assert_eq!(
        cells
            .iter()
            .filter(|c| c["gap_mm"] == "0-0" && c["attempts"] == 1)
            .count(),
        39 * 3
    );
    assert_eq!(
        report["family_bootstrap_95pct_mae_minus_same_reads_prior"]["spin_rpm"],
        json!([-1., -1.])
    );
}
#[test]
fn course_schedule_wire() {
    use std::process::Command;
    let (split, start, repeats) = SPLITS[1];
    let output = Command::new("node")
        .current_dir(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .ancestors()
                .nth(2)
                .unwrap(),
        )
        .args([
            "course/bag_sample.mjs",
            split,
            &start.to_string(),
            &repeats.to_string(),
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let index = output.stdout.iter().position(|&b| b == b'\n').unwrap();
    let header: Value = serde_json::from_slice(&output.stdout[..index]).unwrap();
    assert_eq!(header["fields"], json!(COLUMNS));
    let labels: Vec<String> = serde_json::from_value(header["labels"].clone()).unwrap();
    assert_eq!(labels.len(), CLUBS);
    assert_eq!(labels.iter().collect::<BTreeSet<_>>().len(), CLUBS);
    let (rows, rem) = output.stdout[index + 1..].as_chunks::<{ 13 * 8 }>();
    assert!(rem.is_empty());
    let events: Vec<Event> = rows
        .iter()
        .map(|r| {
            std::array::from_fn(|i| f64::from_le_bytes(r[i * 8..(i + 1) * 8].try_into().unwrap()))
        })
        .collect();
    schedule(&events, start, repeats).unwrap();
}
#[test]
fn archived_numeric_study() -> Result<()> {
    let Some(root) = std::env::var_os("LEAD_BAG_REPLAY") else {
        return Ok(());
    };
    let summary = verify(Path::new(&root))?;
    eprintln!("verified 24,102 distinct deliveries and 72,306 observations, dev and test coverage {}% and {}%",
        summary["dev"]["panels"][0]["coverage_pct"],summary["test"]["panels"][0]["coverage_pct"]);
    Ok(())
}
