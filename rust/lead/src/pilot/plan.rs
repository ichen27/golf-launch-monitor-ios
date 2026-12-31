use super::*;
use impact::contact::random::Rng;

pub(super) const HEADS: [(&str, &str); 3] = [
    ("tsi3", "Driver"),
    ("stealth_plus", "Driver"),
    ("pro241", "7i"),
];
const VENUES: [&str; 4] = ["Fairway", "Range", "Bay", "Home"];
const SPLITS: [&str; 4] = ["train", "train", "dev", "test"];

/// Keep the motion group fixed across equipment, lighting and practice pairs.
pub fn cases(rows: &[Value], repeats: usize, seed: u64, practice: bool) -> Result<Vec<Value>> {
    if repeats == 0
        || repeats
            .checked_mul(12)
            .and_then(|n| seed.checked_add((n - 1) as u64))
            .is_none()
    {
        return Err("invalid repeat count or clip seed".into());
    }
    let mut cases = vec![];
    for j in 0..repeats {
        for (n, (head, club)) in HEADS.into_iter().enumerate() {
            let mut family: Vec<_> = rows.iter().filter(|r| r["club"] == club).collect();
            family.sort_by_key(|r| r["id"].as_str());
            if family.len() != 4 {
                return Err("expected complete four-motion family".into());
            }
            for (i, row) in family.iter().enumerate() {
                let motion = archive::identifier(&row["id"])?;
                if !motion.ends_with(&format!("_{i}")) {
                    return Err("unexpected motion family order".into());
                }
                let venues = list(&row["venues"])?;
                let mut pool: Vec<_> = VENUES
                    .into_iter()
                    .filter(|v| venues.iter().any(|x| x == v))
                    .collect();
                let indoor = |v: &str| matches!(v, "Bay" | "Home");
                if pool.iter().any(|v| indoor(v) == (j % 2 == 1)) {
                    pool.retain(|v| indoor(v) == (j % 2 == 1));
                }
                if pool.is_empty() {
                    return Err("missing venue".into());
                }
                let venue = pool[(n + i + j / 2) % pool.len()];
                let offset = j * 12 + n * 4 + i;
                let clip_seed = seed + offset as u64;
                let mut rng = Rng::new(clip_seed);
                let k = i + n + j;
                let tee = num(&row["tee_m"])?;
                let camera = camera::sample(|| rng.uniform(), tee, k % 2 == 1)?;
                let (surface, slope, elevation, wind) = if indoor(venue) {
                    ("mat", 0., 0, [0.; 2])
                } else {
                    (
                        ["fairway", "rough", "green"][k % 3],
                        [0., 0.0175, -0.02, 0.01][k % 4],
                        [0, 450, 1350, 2100][(n + i + j / 2) % 4],
                        [rng.uniform() * 4. - 2., rng.uniform() * 6. - 3.],
                    )
                };
                let exposure: f64 = [0.0004, 0.00055, 0.0008][rng.index(3)];
                let readout = [0., 0.0006, 0.0012][rng.index(3)];
                let id = format!("{head}-{motion}-{venue}-{clip_seed}");
                let spec = json!({"clip_id":id,"motion_id":motion,"split":SPLITS[i],"head":head,"venue":venue,
                    "diagnostic":venue=="Home","seed":clip_seed,"camera":camera,"phase":rng.uniform()*0.9-0.45,
                    "level":([1.05,0.8,0.38,0.65][k%4]),"exposure_s":exposure,"readout_s":readout,
                    "samples":((readout+exposure)/0.0003).ceil().max(3.) as usize,
                    "conditions":{"tee_m":tee,"surface":surface,"slope":slope,"elevation_m":elevation,"wind_mps":wind},"hit":true});
                cases.push(spec);
                if practice && offset % 3 == 0 {
                    let mut pair = cases.last().unwrap().clone();
                    pair["clip_id"] = json!(format!("{id}-practice"));
                    pair["hit"] = json!(false);
                    cases.push(pair);
                }
            }
        }
    }
    Ok(cases)
}
