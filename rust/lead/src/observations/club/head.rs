//! A moving component anchored to the independently tracked club landmark.
//! Keep the outer contour, not a rectangle inferred from the landmark.
use super::{json, Image, Line, Run, Value, HEIGHT, WIDTH};

pub(super) struct Outline {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    bottom: f64,
    rows: Vec<Run>,
    area: f64,
    center: [f64; 2],
}

impl Outline {
    fn candidate(group: &[Run], x: f64, y: f64, d: f64) -> Option<(f64, Self)> {
        let top = group.iter().map(|s| s.y).reduce(f64::min)?;
        let bottom = group.iter().map(|s| s.y).reduce(f64::max)?;
        let left = group.iter().map(|s| s.left).reduce(f64::min)?;
        let right = group.iter().map(|s| s.right).reduce(f64::max)?;
        let (width, height) = (right - left + 1., bottom - top + 1.);
        if !(0.6..=4.8).contains(&(width / d))
            || !(0.38..=3.4).contains(&(height / d))
            || left < 3.
            || right >= WIDTH as f64 - 3.
            || top < 3.
            || bottom >= HEIGHT as f64 - 3.
            || top <= y - 2.25 * d
            || bottom >= y + 2.25 * d
            || left <= x - 3.4 * d
            || right >= x + 2.4 * d
        {
            return None;
        }
        let area = group.iter().map(|s| s.width()).sum::<f64>();
        if !(0.38..=8.).contains(&(area / (d * d))) || area < 0.32 * width * height {
            return None;
        }
        let cx = group.iter().map(|s| s.x() * s.width()).sum::<f64>() / area;
        let cy = group.iter().map(|s| s.y * s.width()).sum::<f64>() / area;
        let distance = group
            .iter()
            .map(|s| (s.y - y).hypot(x.clamp(s.left, s.right) - x))
            .reduce(f64::min)?;
        if distance > 0.65 * d || (cx - x).hypot(cy - y) > 1.85 * d {
            return None;
        }
        let score = area.sqrt() / (0.45 * d + distance + 0.3 * (cx - x).hypot(cy - y));
        Some((
            score,
            Self {
                left,
                right,
                top,
                bottom,
                area,
                center: [cx, cy],
                rows: group.to_vec(),
            },
        ))
    }

    // Estimate only the slope of the target-right *image boundary*. A
    // straight segment can belong to the crown, blur, sole or leading edge.
    fn edge(&self, d: f64) -> Option<Value> {
        let h = self.bottom - self.top;
        let mut points: Vec<[f64; 2]> = Vec::new();
        for row in &self.rows {
            if (row.y - self.top) < 0.15 * h || (self.bottom - row.y) < 0.15 * h {
                continue;
            }
            if let Some([x, y]) = points.last_mut() {
                if *y == row.y {
                    *x = f64::max(*x, row.right);
                    continue;
                }
            }
            points.push([row.right, row.y]);
        }
        let a = points.first()?[1];
        let b = points.last()?[1];
        let line = Line::fit(&points)?;
        if b - a < 0.45 * d || line.rms > 0.085 * d || line.slope.abs() > 2.5 {
            return None;
        }
        Some(json!({"endpoints_px":[[line.x(a),a],[line.x(b),b]],
            "angle_from_image_down_deg":line.slope.atan().to_degrees(),"rms_px":line.rms}))
    }

    pub(super) fn measure(&self, d: f64) -> Value {
        let [cx, cy] = self.center;
        let (mut xx, mut xy, mut yy) = (0., 0., 0.);
        for r in &self.rows {
            let w = r.width();
            // Exact second moment of a filled, integer horizontal span.
            xx += w * ((r.x() - cx).powi(2) + (w * w - 1.) / 12.);
            xy += w * (r.x() - cx) * (r.y - cy);
            yy += w * (r.y - cy).powi(2);
        }
        let gap = (xx - yy).hypot(2. * xy) / (xx + yy);
        let axis = (gap > 0.20).then(|| {
            let angle = 0.5 * (2. * xy).atan2(xx - yy);
            let (s, c) = angle.sin_cos();
            let mut lo = f64::INFINITY;
            let mut hi = f64::NEG_INFINITY;
            for r in &self.rows {
                let offset = (r.y - cy) * s;
                lo = lo.min((r.left - cx) * c + offset);
                hi = hi.max((r.right - cx) * c + offset);
            }
            let project = |v: f64| [cx + v * c, cy + v * s];
            json!({"angle_clockwise_from_right_deg":angle.to_degrees(),
                "endpoints_px":[project(lo),project(hi)]})
        });
        let samples: Vec<_> = self
            .rows
            .iter()
            .step_by(self.rows.len().div_ceil(24))
            .map(|r| [r.y, r.left, r.right])
            .collect();
        json!({"center_px":self.center,"box_ltrb_px":[self.left,self.top,self.right,self.bottom],
            "area_px2":self.area,"spans_y_left_right_px":samples,"anisotropy":gap,
            "major_axis":axis,"right_edge":self.edge(d)})
    }
}

pub(super) fn find(im: &Image<'_>, x: f64, y: f64) -> Result<Outline, &'static str> {
    let d = im.d;
    let top = (y - 2.4 * d).max(1.) as usize;
    let bottom = ((y + 2.4 * d) as usize).min(HEIGHT - 2);
    let mut parts: Vec<Vec<Run>> = vec![];
    let mut last: Vec<(Run, usize)> = vec![];
    for row in top..=bottom {
        let mut next: Vec<(Run, usize)> = vec![];
        for span in im.runs(row, x - 3.6 * d, x + 2.6 * d, 0.14 * d) {
            if !(0.48..=4.8).contains(&(span.width() / d)) {
                continue;
            }
            let mut id: Option<usize> = None;
            for i in 0..last.len() {
                let (prev, a) = last[i];
                if prev.right < span.left || prev.left > span.right {
                    continue;
                }
                if let Some(b) = id {
                    if a != b {
                        let joined = std::mem::take(&mut parts[a]);
                        parts[b].extend(joined);
                        for (_, key) in last.iter_mut().chain(&mut next) {
                            if *key == a {
                                *key = b
                            }
                        }
                    }
                } else {
                    id = Some(a)
                }
            }
            let id = id.unwrap_or_else(|| {
                parts.push(vec![]);
                parts.len() - 1
            });
            parts[id].push(span);
            next.push((span, id));
        }
        last = next;
    }
    let mut ranked: Vec<_> = parts
        .iter()
        .filter_map(|g| Outline::candidate(g, x, y, d))
        .collect();
    ranked.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (score, mut outline) = ranked
        .pop()
        .ok_or("incomplete or unsupported head contour")?;
    if ranked
        .last()
        .is_some_and(|(other, _)| *other > 0.78 * score)
    {
        return Err("ambiguous head contour");
    }
    outline.rows.sort_by(|a, b| a.y.total_cmp(&b.y));
    Ok(outline)
}
