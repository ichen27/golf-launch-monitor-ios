use super::*;

fn summarize(predictions: &Predictions, landing: &[Pair]) -> Result<Value> {
    let mut reads = json!({});
    let xy: Vec<_> = landing
        .iter()
        .copied()
        .map(cartesian)
        .collect::<Result<_>>()?;
    let mut common: Vec<_> = xy.iter().map(|p| p.iter().all(|v| v.is_finite())).collect();
    let valid = common.iter().filter(|&&v| v).count();
    for (key, rows) in predictions {
        if rows.len() != landing.len() {
            return Err("prediction count changed".into());
        }
        let mut count = 0;
        for (keep, row) in common.iter_mut().zip(rows) {
            let ok = row.iter().all(|v| v.is_finite());
            *keep &= ok;
            count += usize::from(ok);
        }
        reads[*key] = json!(count);
    }
    let paired: Vec<_> = (0..landing.len()).filter(|&i| common[i]).collect();
    let mut scores = json!({});
    let n = paired.len() as f64;
    for (key, rows) in predictions {
        if paired.is_empty() {
            scores[*key] = Value::Null;
            continue;
        }
        let mut carry = 0.;
        let mut side = 0.;
        let mut signed_carry = 0.;
        let mut signed_side = 0.;
        let mut miss = Vec::new();
        for &i in &paired {
            let [r, f, s] = rows[i];
            let dc = r - landing[i][0];
            let ds = s - xy[i][1];
            signed_carry += dc;
            signed_side += ds;
            carry += dc.abs();
            side += ds.abs();
            miss.push((f - xy[i][0]).hypot(ds));
        }
        miss.sort_by(f64::total_cmp);
        let cut = (n - 1.) * 0.9;
        let p90 = miss[cut.floor() as usize] * (1. - cut.fract())
            + miss[cut.ceil() as usize] * cut.fract();
        scores[*key] = json!({"carry_mae":carry/n,"side_mae":side/n,"carry_bias":signed_carry/n,
            "side_bias":signed_side/n,"mean_miss":miss.iter().sum::<f64>()/n,"p90_miss":p90,
            "within_5yd":miss.iter().filter(|&&v|v<5.).count()});
    }
    let mut report = json!({"total":landing.len(),"valid_target":valid,"paired":paired.len(),"reads":reads,"scores":scores});
    if let (Some(shared), Some(base)) = (
        predictions.get("shared_refit"),
        predictions.get("older_refit"),
    ) {
        // Preserve the historical report field for readers comparing both runs.
        if !paired.is_empty() {
            report["max_game_vs_python_miss"] = json!(paired
                .iter()
                .map(|&i| (shared[i][1] - base[i][1]).hypot(shared[i][2] - base[i][2]))
                .fold(0., f64::max));
        }
    }
    Ok(report)
}

fn write(
    path: &Path,
    ids: Option<&[i64]>,
    dates: &[String],
    x: &[Shot],
    target: &[Pair],
    rows: &Predictions,
) -> Result<()> {
    let mut out = Writer::create(path)?;
    if let Some(ids) = ids {
        out.integers("id", ids)?;
    } else {
        out.strings("day", dates)?;
    }
    out.rows("launch", x)?;
    out.rows("target", target)?;
    for (key, prediction) in rows {
        out.rows(key, prediction)?;
    }
    out.finish()
}

fn equal<const N: usize>(a: &[[f64; N]], b: &[[f64; N]]) -> bool {
    a.len() == b.len()
        && a.iter()
            .flatten()
            .zip(b.iter().flatten())
            .all(|(x, y)| x == y || x.is_nan() && y.is_nan())
}
pub(crate) fn axis_candidate(path: &Path, s: &Session) -> Result<Vec<Pair>> {
    let mut data = Reader::open(path)?;
    let split = data.rows::<2>("split")?;
    if data.integers("id")? != s.id
        || !equal(&data.rows::<10>("phone_inputs")?, &s.phone)
        || !equal(&data.rows::<2>("replay")?, &s.replay)
        || split.len() != s.replay.len()
        || split
            .iter()
            .zip(&s.replay)
            .any(|([r, a], [old, _])| a.abs() > 180. || (r != old && !(r.is_nan() && old.is_nan())))
    {
        return Err("axis candidate must share the same session and spin rates".into());
    }
    Ok(split)
}
fn panels(s: &Session) -> BTreeMap<&'static str, Vec<Pair>> {
    let pair = || s.replay.iter().zip(&s.truth);
    BTreeMap::from([
        ("replay", s.replay.clone()),
        ("replay_reference_spin", s.truth.clone()),
        (
            "replay_reference_rate",
            pair().map(|(a, b)| [b[0], a[1]]).collect(),
        ),
        (
            "replay_reference_axis",
            pair().map(|(a, b)| [a[0], b[1]]).collect(),
        ),
    ])
}
fn combine(inputs: &[[f64; 10]], spin: &[Pair]) -> Vec<Shot> {
    inputs
        .iter()
        .zip(spin)
        .map(|(x, w)| [x[0], x[1], x[2], w[0], w[1]])
        .collect()
}

fn report_fold(settings: &Settings, n: usize, rows: &Predictions, goals: &[Pair]) -> Result<Value> {
    let mut report = summarize(rows, goals)?;
    report["training"] = json!(n);
    report["settings"] = json!(settings);
    Ok(report)
}
pub(super) fn study(
    history: &Path,
    s: &Session,
    delivery: Option<&Path>,
    output: &Path,
) -> Result<Value> {
    let mut scenarios = panels(s);
    if let Some(path) = delivery {
        scenarios.insert("replay_split", axis_candidate(path, s)?);
    }
    let data =
        evaluation::primary_flight_history(history, s.day.parse().map_err(err)?).map_err(err)?;
    let x: Vec<_> = data.iter().map(|r| r.launch()).collect();
    let targets: Vec<_> = data.iter().map(|r| r.target()).collect();
    let days: Vec<_> = data.iter().map(|r| r.day.to_string()).collect();
    let goals: Vec<_> = targets.iter().map(|r| [r[0], r[1]]).collect();
    let mut folder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        folder.mode(0o700);
    }
    folder.create(output).map_err(err)?;
    let mut pooled = Predictions::new();
    let mut folds = json!({});
    for day in days.iter().collect::<BTreeSet<_>>() {
        let (test, train): (Vec<_>, Vec<_>) = (0..x.len()).partition(|&i| &days[i] == day);
        let settings = Settings::fit(
            &train.iter().map(|&i| x[i]).collect::<Vec<_>>(),
            &train.iter().map(|&i| targets[i]).collect::<Vec<_>>(),
        )?;
        let rows = settings.predict(&test.iter().map(|&i| x[i]).collect::<Vec<_>>())?;
        for (key, values) in &rows {
            let group = pooled
                .entry(key)
                .or_insert_with(|| vec![[f64::NAN; 3]; x.len()]);
            for (&i, &value) in test.iter().zip(values) {
                group[i] = value;
            }
        }
        folds[day] = report_fold(
            &settings,
            train.len(),
            &rows,
            &test.iter().map(|&i| goals[i]).collect::<Vec<_>>(),
        )?;
    }
    write(
        &output.join("history.npz"),
        None,
        &days,
        &x,
        &goals,
        &pooled,
    )?;
    let settings = Settings::fit(&x, &targets)?;
    let launch = combine(&s.reference, &s.truth);
    let session = settings.predict(&launch)?;
    write(
        &output.join("session.npz"),
        Some(&s.id),
        &[],
        &launch,
        &s.landing,
        &session,
    )?;
    let mut summary = json!({"session_day":s.day,"attempts":s.attempts,"folds":folds,"pooled":summarize(&pooled,&goals)?,
        "session":report_fold(&settings,x.len(),&session,&s.landing)?});
    for (name, spin) in scenarios {
        let shots = combine(&s.phone, &spin);
        let rows = settings.predict(&shots)?;
        summary[name] = summarize(&rows, &s.landing)?;
        write(
            &output.join(format!("{name}.npz")),
            Some(&s.id),
            &[],
            &shots,
            &s.landing,
            &rows,
        )?;
    }
    let mut file = fs::File::create_new(output.join("summary.json")).map_err(err)?;
    serde_json::to_writer_pretty(&mut file, &summary).map_err(err)?;
    writeln!(file).map_err(err)?;
    Ok(summary)
}
pub fn run(args: &[String]) -> Result<()> {
    let (history,session,out,delivery)=match args{
        [h,s,o]=>(h,s,o,None),
        [h,s,o,option,d] if option=="--delivery"=>(h,s,o,Some(Path::new(d))),
        _=>return Err("expected flight-calibration HISTORY_CSV SESSION_NPZ NEW_OUTPUT [--delivery PREDICTIONS_NPZ]".into())
    };
    let s = Session::load(session.as_ref())?;
    let summary = study(history.as_ref(), &s, delivery, out.as_ref())?;
    println!("{}", summary["session"]);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn common_reads_and_cartesian_errors() -> Result<()> {
        let a = vec![[4., 4., 0.], [115., 115., 0.], [1., 1., 0.]];
        let b = vec![[5., 4., -3.], [f64::NAN; 3], [1., 1., 0.]];
        let report = summarize(
            &BTreeMap::from([("A", a), ("B", b)]),
            &[[5., 3.], [100., 0.], [f64::NAN; 2]],
        )?;
        assert_eq!(report["reads"], json!({"A":3,"B":2}));
        assert_eq!(report["paired"], 1);
        assert_eq!(report["valid_target"], 2);
        assert_eq!(report["scores"]["A"]["mean_miss"], 3.);
        assert_eq!(report["scores"]["B"]["mean_miss"], 6.);
        Ok(())
    }

    #[test]
    fn only_change_requested_spin_input() -> Result<()> {
        let s = Session {
            id: vec![1, 2],
            phone: vec![[1.; 10]; 2],
            replay: vec![[3000., -8.], [f64::NAN, 7.]],
            truth: vec![[3500., 10.], [7000., -6.]],
            ..Default::default()
        };
        let scenarios = panels(&s);
        assert_eq!(
            scenarios["replay_reference_rate"],
            [[3500., -8.], [7000., 7.]]
        );
        assert!(scenarios["replay_reference_axis"][1][0].is_nan());
        let tmp = crate::test_support::Temp::new().map_err(err)?;
        for i in 0..5 {
            let file = tmp.0.join(format!("{i}.npz"));
            let mut w = Writer::create(&file)?;
            w.integers("id", if i == 1 { &[2, 1] } else { &[1, 2] })?;
            w.rows("phone_inputs", &[[if i == 2 { 0. } else { 1. }; 10]; 2])?;
            w.rows("replay", &s.replay)?;
            w.rows(
                "split",
                &[
                    [
                        if i == 3 { 3001. } else { 3000. },
                        if i == 4 { 190. } else { 1. },
                    ],
                    [f64::NAN, 1.],
                ],
            )?;
            w.finish()?;
            assert_eq!(axis_candidate(&file, &s).is_ok(), i == 0);
        }
        Ok(())
    }
}
