use super::*;
fn schedule(dir: &Path, plan: &Value) -> Result<()> {
    write(&dir.join("plan.json"), plan)?;
    write(&dir.join("capture.json"), &template(plan)?)?;
    let slots = ["slot", "block", "site", "toeMm", "upMm", "approachMps"];
    let mut csv = csv::WriterBuilder::new()
        .terminator(csv::Terminator::CRLF)
        .from_path(dir.join("schedule.csv"))?;
    csv.write_record(slots)?;
    for s in list(&plan["slots"])? {
        csv.write_record(slots.map(|k| {
            s[k].as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| s[k].to_string())
        }))?;
    }
    csv.flush()?;
    Ok(())
}
pub(super) fn maps(dir: &Path, report: &Value) -> Result<()> {
    write(&dir.join("audit.json"), report)?;
    let setup = text(&report["plan"]["protocol"]["equipment"]["id"])?;
    let writer = |name: &str| {
        csv::WriterBuilder::new()
            .terminator(csv::Terminator::CRLF)
            .from_path(dir.join(name))
    };
    let mut control = writer("control.csv")?;
    let mut rates = writer("rotation.csv")?;
    control.write_record(["source", "row", "setup_id"])?;
    rates.write_record([
        "source",
        "row",
        "setup_id",
        "normal_rad_s",
        "toe_rad_s",
        "up_rad_s",
    ])?;
    for slot in list(&report["attempts"])? {
        if let (Some((source, row)), Some(omega)) = (key(slot)?, slot.get("headOmegaRadS")) {
            let mut record = vec![source.to_string(), row.to_string(), setup.to_owned()];
            control.write_record(&record)?;
            record.extend(point(omega)?.to_array().map(|f| f.to_string()));
            rates.write_record(&record)?;
        }
    }
    control.flush()?;
    rates.flush()?;
    Ok(())
}
fn output(path: &str, f: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    let path = std::path::absolute(path)?;
    fs::create_dir_all(path.parent().ok_or("missing session parent")?)?;
    publish(&path, f)
}
pub fn run(args: &[String]) -> Result<()> {
    const USAGE:&str="expected impact-session plan ID DATE LIBRARY NEW_DIR --seed N --approach-mps LOW HIGH --offset-mm OFFSET [--arc ARC] [--after PILOT] | audit PLAN CAPTURE LIBRARY NEW_DIR [--after PILOT] | compare SESSION CONTROL ROTATION NEW_DIR";
    let [action, args @ ..] = args else {
        return Err(USAGE.into());
    };
    if action == "compare" {
        let [session, control, rotation, dest] = args else {
            return Err(USAGE.into());
        };
        let result = compare(Path::new(session), Path::new(control), Path::new(rotation))?;
        return output(dest, |dir| write(&dir.join("paired.json"), &result));
    }
    let is_plan = action == "plan";
    if !is_plan && action != "audit" {
        return Err(USAGE.into());
    }
    let mut it = args.iter();
    let (mut arc, mut pilot, mut speeds, mut offset, mut seed) = (None, None, None, None, None);
    let mut paths = Vec::new();
    while let Some(key) = it.next() {
        match key.as_str() {
            "--after" if pilot.is_none() => pilot = Some(read(Path::new(it.next().ok_or(USAGE)?))?),
            "--arc" if is_plan && arc.is_none() => {
                arc = Some(PathBuf::from(it.next().ok_or(USAGE)?))
            }
            "--seed" if is_plan && seed.is_none() => {
                seed = Some(it.next().ok_or(USAGE)?.parse::<u64>()?)
            }
            "--approach-mps" if is_plan && speeds.is_none() => {
                speeds = Some(json!([
                    it.next().ok_or(USAGE)?.parse::<f64>()?,
                    it.next().ok_or(USAGE)?.parse::<f64>()?
                ]))
            }
            "--offset-mm" if is_plan && offset.is_none() => {
                offset = Some(json!(it.next().ok_or(USAGE)?.parse::<f64>()?))
            }
            _ if key.starts_with('-') => return Err(USAGE.into()),
            _ => paths.push(key),
        }
    }
    let [a, b, lib, out] = paths.as_slice() else {
        return Err(USAGE.into());
    };
    let library = fs::read(lib)?;
    if is_plan {
        let plan = make_plan(
            &library,
            a,
            b,
            seed.ok_or(USAGE)?,
            &speeds.ok_or(USAGE)?,
            &offset.ok_or(USAGE)?,
            pilot.as_ref(),
        )?;
        let root = arc
            .or_else(|| std::env::var_os("ARC_MATERIAL_CHECKOUT").map(PathBuf::from))
            .ok_or("supply --arc or set ARC_MATERIAL_CHECKOUT")?;
        // The existing pinned bridge validates every assembly before it
        // processes any requests. An empty batch performs preflight only.
        let (rev, _) = trackman::forward(&root, &[], &json!({"golfStudy":parse(&library)?}))?;
        if rev != revision()? {
            return Err("pinned engine changed during setup validation".into());
        }
        output(out, |dir| schedule(dir, &plan))
    } else {
        let report = audit(
            &library,
            &read(Path::new(a))?,
            &read(Path::new(b))?,
            pilot.as_ref(),
        )?;
        output(out, |dir| maps(dir, &report))?;
        println!(
            "planned={} incoming={} measured={} mapped={}",
            report["planned"], report["incoming"], report["measured"], report["mapped"]
        );
        Ok(())
    }
}
