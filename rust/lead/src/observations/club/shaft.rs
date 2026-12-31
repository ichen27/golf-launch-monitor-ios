//! Center the thin moving runs above the club. Require one line supported
//! over a substantial span and reject competing lines, e.g. cast shadows.
use super::{head::Outline, json, Image, Line, Run, Value};

struct Consensus {
    points: Vec<[f64; 2]>,
    line: Line,
}

impl Consensus {
    fn inliers(rows: &[Vec<Run>], slope: f64, y0: f64, x0: f64, limit: f64) -> Vec<[f64; 2]> {
        rows.iter()
            .filter_map(|row| {
                let y = row.first()?.y;
                let predicted = x0 + slope * (y - y0);
                let x = row
                    .iter()
                    .map(|s| s.x())
                    .min_by(|a, b| (a - predicted).abs().total_cmp(&(b - predicted).abs()))?;
                ((x - predicted).abs() < limit).then_some([x, y])
            })
            .collect()
    }

    fn fit(rows: &[Vec<Run>], slope: f64, y0: f64, x0: f64, d: f64) -> Option<Self> {
        let rough = Self::inliers(rows, slope, y0, x0, 0.20 * d);
        if rough.len() < 10 {
            return None;
        }
        let line = Line::fit(&rough)?;
        let points = Self::inliers(rows, line.slope, 0., line.intercept, 0.16 * d);
        if points.len() < 10 {
            return None;
        }
        let span = points.first()?[1] - points.last()?[1];
        if span < 3. * d
            || points[0][1] < y0 - 1.8 * d
            || points.windows(2).any(|p| p[0][1] - p[1][1] > 1.55 * d)
        {
            return None;
        }
        let line = Line::fit(&points)?;
        if line.slope.abs() > 1.05 || line.rms > 0.09 * d {
            return None;
        }
        Some(Self { points, line })
    }

    // Signed horizontal offset of the middle third from the chord joining
    // observed end groups. Return null for short or sparsely sampled lines.
    fn midpoint(&self, d: f64) -> Option<f64> {
        let n = self.points.len();
        let first = self.points.first()?[1];
        let span = first - self.points.last()?[1];
        if n < 15 || span < 5. * d {
            return None;
        }
        let mut bins = [[0.; 3]; 3];
        for &[x, y] in &self.points {
            let t = (first - y) / span;
            let b = if t <= 0.2 {
                0
            } else if t >= 0.8 {
                2
            } else if (0.4..=0.6).contains(&t) {
                1
            } else {
                continue;
            };
            bins[b][0] += x;
            bins[b][1] += y;
            bins[b][2] += 1.;
        }
        if bins.iter().any(|b| b[2] < 3.) {
            return None;
        }
        let [a, b, c] = bins.map(|[x, y, n]| [x / n, y / n]);
        let x = a[0] + (c[0] - a[0]) * (b[1] - a[1]) / (c[1] - a[1]);
        Some(b[0] - x)
    }
}

pub(super) fn find(im: &Image<'_>, head: &Outline) -> Result<Value, &'static str> {
    let d = im.d;
    let mut rows = Vec::new();
    for k in 0..26 {
        let above = d * (0.4 + 0.28 * k as f64);
        let y = (head.top - above).round();
        if y < 1. {
            break;
        }
        let left = head.left - 0.75 * d - above;
        let right = head.right + 0.75 * d + above;
        let row: Vec<_> = im
            .runs(y as usize, left, right, 0.06 * d)
            .into_iter()
            .filter(|s| (0.075..=0.77).contains(&(s.width() / d)))
            .collect();
        if !row.is_empty() && row.len() <= 8 {
            rows.push(row)
        }
    }
    if rows.len() < 10 {
        return Err("too few thin moving shaft sections");
    }
    let mut fits = vec![];
    let mut x = head.left - 0.33 * d;
    while x <= head.right + 0.33 * d {
        for k in -25..=25 {
            if let Some(fit) = Consensus::fit(&rows, 0.04 * f64::from(k), head.top, x, d) {
                let intercept = fit.line.x(head.top);
                if (head.left - 0.3 * d..=head.right + 0.3 * d).contains(&intercept) {
                    fits.push(fit)
                }
            }
        }
        x += 0.10 * d;
    }
    fits.sort_by(|a, b| {
        a.points
            .len()
            .cmp(&b.points.len())
            .then_with(|| b.line.rms.total_cmp(&a.line.rms))
    });
    let best = fits.pop().ok_or("no continuous shaft support")?;
    for alt in fits
        .iter()
        .rev()
        .take_while(|a| a.points.len() * 5 >= best.points.len() * 4)
    {
        let overlap = alt
            .points
            .iter()
            .filter(|p| best.points.contains(p))
            .count();
        if overlap * 2 < alt.points.len() {
            return Err("competing moving shaft lines");
        }
    }
    let span = best.points[0][1] - best.points[best.points.len() - 1][1];
    Ok(
        json!({"centerline_px":best.points,"lean_from_image_up_deg":(-best.line.slope).atan().to_degrees(),
        "midpoint_offset_px":best.midpoint(d),"vertical_span_px":span,"rms_px":best.line.rms,
        "supported_rows":best.points.len(),"candidate_rows":rows.len()}),
    )
}
