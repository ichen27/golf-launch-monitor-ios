//! Native disk candidates. Match the Swift background filter, then grow
//! 8-connected components independently at each signed contrast threshold.
use super::Result;

pub const FEATURES: usize = 22;
pub type Candidate = [f64; 25];

fn blur(image: &[u8], w: usize) -> Vec<u8> {
    // Horizontal taps operate on the entire flattened image, including at
    // the row boundary. The two border columns never seed a component.
    let mut temp = vec![0u16; image.len()];
    for i in 0..image.len() - 2 {
        let (a, b, c) = (image[i], image[i + 1], image[i + 2]);
        temp[i + 1] = a as u16 + 2 * b as u16 + c as u16;
    }
    let mut out = vec![0; image.len()];
    for i in w..image.len() - w {
        out[i] = ((temp[i - w] + 2 * temp[i] + temp[i + w] + 8) >> 4) as u8;
    }
    out
}

struct Components<'a> {
    base: &'a [u8],
    image: &'a [u8],
    w: usize,
    h: usize,
}
impl Components<'_> {
    fn extract(&self, mask: u8, pixels: &[usize]) -> Option<Candidate> {
        if !(7..=3800).contains(&pixels.len()) {
            return None;
        }
        let (mut x0, mut y0, mut x1, mut y1) = (self.w, self.h, 0usize, 0usize);
        let [mut mass, mut sx, mut sy, mut sxx, mut syy, mut sxy, mut level, mut square, mut power] =
            [0f64; 9];
        let (mut bright, mut change) = (0u8, 0u8);
        for &i in pixels {
            let (x, y) = (i % self.w, i / self.w);
            x0 = x0.min(x);
            x1 = x1.max(x);
            y0 = y0.min(y);
            y1 = y1.max(y);
            let v = self.image[i];
            let delta = v.abs_diff(self.base[i]);
            bright = bright.max(v);
            change = change.max(delta);
            let (x, y, d) = (
                x as f64,
                y as f64,
                if mask == 16 { v } else { delta } as f64,
            );
            mass += d;
            sx += x * d;
            sy += y * d;
            sxx += x * x * d;
            syy += y * y * d;
            sxy += x * y * d;
            level += f64::from(v);
            square += f64::from(v).powi(2);
            power += f64::from(delta).powi(2);
        }
        let (w, h) = ((x1 - x0 + 1) as f64, (y1 - y0 + 1) as f64);
        if w.min(h) < 3. || w.max(h) > 88. || w.max(h) >= 4. * w.min(h) {
            return None;
        }
        let n = pixels.len() as f64;
        let (x, y) = (sx / mass, sy / mass);
        let (xx, yy, xy) = (sxx / mass - x * x, syy / mass - y * y, sxy / mass - x * y);
        let trace = xx + yy;
        let spread = (xx - yy).hypot(2. * xy);
        let minor = 4. * ((trace - spread) / 2.).max(0.).sqrt();
        let diameter = (4. * n / std::f64::consts::PI).sqrt();
        let mean = level / n;
        let sigma = (square / n - mean * mean).max(0.).sqrt();
        let (cx, cy) = (x.round() as isize, y.round() as isize);
        let middle = self.image[cy as usize * self.w + cx as usize] as f64;
        let radius = (0.85 * diameter).round().max(2.) as isize;
        let mut neighbors = 0usize;
        let mut edge = 0.;
        for (u, v) in [
            (cx - radius, cy),
            (cx + radius, cy),
            (cx, cy - radius),
            (cx, cy + radius),
        ] {
            if (u as usize) < self.w && (v as usize) < self.h {
                edge += self.image[v as usize * self.w + u as usize] as f64;
                neighbors += 1;
            }
        }
        let bright = bright as f64;
        Some([
            x,
            y,
            diameter,
            w,
            h,
            diameter,
            n / (w * h),
            spread / trace.max(1e-5),
            (x - x0 as f64) / (w - 1.),
            (y - y0 as f64) / (h - 1.),
            change as f64,
            (power / n).sqrt(),
            mean,
            sigma,
            bright,
            middle,
            middle - edge / neighbors.max(1) as f64,
            minor,
            minor / diameter,
            trace.max(0.).sqrt() / diameter,
            mask as f64,
            xx,
            yy,
            xy,
            bright - mean,
        ])
    }
    fn find(&self) -> Vec<Candidate> {
        let mut active = vec![0u8; self.image.len()];
        let mut starts = Vec::new();
        let mut count = 0;
        for (i, (&a, &b)) in self.base.iter().zip(self.image).enumerate() {
            let d = b as i16 - a as i16;
            if d >= 9 || d <= -11 {
                count += 1;
                if i % self.w == 0 || i % self.w == self.w - 1 {
                    continue;
                }
                starts.push(i);
                active[i] = if d < 0 {
                    8
                } else {
                    1 | (2 * u8::from(d >= 28))
                        | (4 * u8::from(d >= 60))
                        | (16 * u8::from(b >= 201))
                };
            }
        }
        if count >= self.image.len() / 2 {
            return Vec::new();
        }
        let mut result = Vec::new();
        let mut pixels = Vec::new();
        // Each start is the first remaining pixel in row-major order.
        // Iterating bits low-to-high keeps ties in Swift mask order.
        for start in starts {
            while active[start] != 0 {
                let mask = 1u8 << active[start].trailing_zeros();
                active[start] &= !mask;
                pixels.clear();
                pixels.push(start);
                let mut i = 0;
                while i < pixels.len() {
                    let j = pixels[i];
                    i += 1;
                    for k in [
                        j - self.w - 1,
                        j - self.w,
                        j - self.w + 1,
                        j - 1,
                        j + 1,
                        j + self.w - 1,
                        j + self.w,
                        j + self.w + 1,
                    ] {
                        if active[k] & mask != 0 {
                            active[k] &= !mask;
                            pixels.push(k);
                        }
                    }
                }
                if let Some(row) = self.extract(mask, &pixels) {
                    result.push(row);
                }
            }
        }
        result
    }
}

pub struct Background {
    data: Vec<u8>,
    width: usize,
}
impl Background {
    pub fn new(image: &[u8], width: usize) -> Result<Self> {
        if width < 3 || image.len() / width < 3 || !image.len().is_multiple_of(width) {
            return Err("expected a rectangular luma plane".into());
        }
        Ok(Self {
            data: blur(image, width),
            width,
        })
    }
    pub fn proposals(&self, frame: &[u8]) -> Result<Vec<Candidate>> {
        if frame.len() != self.data.len() {
            return Err("wrong native frame size".into());
        }
        let image = blur(frame, self.width);
        Ok(Components {
            base: &self.data,
            image: &image,
            w: self.width,
            h: frame.len() / self.width,
        }
        .find())
    }
}
