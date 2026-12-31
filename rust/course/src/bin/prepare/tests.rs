use super::*;
use flate2::read::GzDecoder;
use std::io::Read;

fn heights(stream: &[u8]) -> Result<Vec<u8>> {
    let mut raw = Vec::new();
    GzDecoder::new(stream).read_to_end(&mut raw)?;
    Ok(raw)
}

#[test]
fn route_goals_and_decimal_rounding() {
    let path = [[1., 1.], [4., 5.], [4., 5.], [7., 5.]];
    assert_eq!(length(&path), 8.);
    assert_eq!(along(&path, 0.), path[0]);
    assert_eq!(along(&path, 6.5), [5.5, 5.]);
    assert_eq!(BLUE.iter().sum::<u16>(), 6802);
    assert_eq!(centimeters(2.675), 2.67);
}
#[test]
fn ocean_and_five_centimeter_halfway_values() -> Result<()> {
    assert_eq!(grid::quantize(-9999.)?, 0);
    assert_eq!(grid::quantize(1.3199)?, 0);
    assert_eq!(grid::quantize(1.32)?, 26);
    assert_eq!(grid::quantize(2.125)?, 42);
    assert_eq!(grid::quantize(2.375)?, 48);
    assert!(grid::quantize(f32::NAN).is_err());
    Ok(())
}
#[test]
fn overlap_replaces_matching_ids_without_reordering_types() -> Result<()> {
    let mut map = Map::default();
    map.extend(serde_json::from_str(
        r#"{"elements":[{"type":"node","id":5,"lat":4},{"type":"way","id":5,"nodes":[5]}]}"#,
    )?);
    map.extend(serde_json::from_str(
        r#"{"elements":[{"type":"node","id":5,"lat":3}]}"#,
    )?);
    assert_eq!(map.elements.len(), 2);
    assert_eq!(map.elements[0].lat, Some(3.));
    assert_eq!(map.elements[1].nodes, vec![5]);
    Ok(())
}
#[test]
fn shipped_layers_are_complete() -> Result<()> {
    let dir = repo().join("course");
    let map: serde_json::Value = serde_json::from_slice(&fs::read(dir.join("layout.json"))?)?;
    assert_eq!(map["width"], WIDTH);
    assert_eq!(map["height"], HEIGHT);
    assert_eq!(map["paths"].as_array().unwrap().len(), 18);
    for (key, n) in [("fairway", 33), ("tee", 72), ("bunker", 143), ("green", 36)] {
        let polygons = map["layers"][key].as_array().unwrap();
        assert_eq!(polygons.len(), n);
        for poly in polygons {
            for ring in poly.as_array().unwrap() {
                let path = ring.as_array().unwrap();
                assert!(path.len() >= 4);
                assert_eq!(path.first(), path.last());
            }
        }
    }
    let grid = heights(&fs::read(dir.join("height.gz"))?)?;
    assert_eq!(grid.len(), WIDTH * HEIGHT * 2);
    Ok(())
}
#[test]
#[ignore = "original COURSE_RAW and local native GDAL and GEOS"]
fn original_pebble_export() -> Result<()> {
    let (map, gzip) = build(Path::new(
        &env::var_os("COURSE_RAW").ok_or("set COURSE_RAW")?,
    ))?;
    let dir = repo().join("course");
    let reference = fs::read(dir.join("layout.json"))?;
    let cmp = fs::read(dir.join("height.gz"))?;
    let expected = heights(&cmp)?;
    let actual = heights(&gzip)?;
    let changed = actual
        .as_chunks::<2>()
        .0
        .iter()
        .zip(expected.as_chunks::<2>().0)
        .filter(|(a, b)| a != b)
        .count();
    eprintln!(
        "height changes {changed}/{} compressed bytes match {}",
        WIDTH * HEIGHT,
        cmp == gzip
    );
    assert_eq!(changed, 0);
    assert_eq!(actual.len(), expected.len());
    if reference != map {
        let i = reference
            .iter()
            .zip(&map)
            .position(|(a, b)| a != b)
            .unwrap_or(reference.len().min(map.len()));
        let region = |bytes: &[u8]| {
            String::from_utf8_lossy(&bytes[i.saturating_sub(38)..(i + 54).min(bytes.len())])
                .to_string()
        };
        panic!(
            "layout differs at byte {i}: {:?} vs {:?}",
            region(&map),
            region(&reference)
        );
    }
    eprintln!("layout matches {} bytes", map.len());
    Ok(())
}
