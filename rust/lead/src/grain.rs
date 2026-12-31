//! The older RGB film studies drew single-channel 8-bit noise with a seeded
//! multiply-with-carry generator and a 128-strip normal ziggurat. Draw one
//! stream across the whole movie, including repeated background frames.
use std::sync::LazyLock;

const R: f64 = 3.442619855899;
struct Strip {
    accept: u32,
    width: f32,
    density: f32,
}

static TABLE: LazyLock<[Strip; 128]> = LazyLock::new(|| {
    const AREA: f64 = 9.91256303526217e-3;
    const SCALE: f64 = 2147483648.;
    let mut edges = [0_f64; 129];
    edges[127] = R;
    edges[128] = AREA * (R * R / 2.).exp();
    for i in (1..127).rev() {
        let right = edges[i + 1];
        edges[i] = (-2. * (AREA / right + (-right * right / 2.).exp()).ln()).sqrt();
    }
    std::array::from_fn(|i| {
        let outer = if i == 0 { 128 } else { i };
        Strip {
            accept: (edges[outer - 1] / edges[outer] * SCALE) as u32,
            width: (edges[outer] / SCALE) as f32,
            density: (-edges[i] * edges[i] / 2.).exp() as f32,
        }
    })
});

pub struct Grain(u64);
impl Grain {
    pub fn new(seed: u32) -> Self {
        Self(if seed == 0 {
            u32::MAX as u64
        } else {
            seed as u64
        })
    }
    #[inline]
    fn next(&mut self) -> u32 {
        let x = self.0 as u32;
        self.0 = (x as u64) * 4_164_903_690 + (self.0 >> 32);
        x
    }
    #[inline]
    fn uniform(&mut self) -> f32 {
        self.next() as f32 / 4294967296.
    }
    pub fn normal(&mut self) -> f32 {
        loop {
            let bits = self.next() as i32;
            let index = bits as usize & 127;
            let strip = &TABLE[index];
            let x = bits as f32 * strip.width;
            if bits.unsigned_abs() < strip.accept {
                return x;
            }
            if index == 0 {
                loop {
                    let dx = -(self.uniform() + f32::MIN_POSITIVE).ln() * 0.2904764;
                    let y = -(self.uniform() + f32::MIN_POSITIVE).ln();
                    if 2. * y >= dx * dx {
                        return (R as f32 + dx).copysign(x);
                    }
                }
            }
            let y = strip.density + self.uniform() * (TABLE[index - 1].density - strip.density);
            // The acceptance density uses a double-precision exponent.
            // Rounding it to f32 can consume an extra random draw and
            // shift every subsequent frame in the clip.
            if f64::from(y) < (-0.5 * f64::from(x) * f64::from(x)).exp() {
                return x;
            }
        }
    }
    pub fn offset(&mut self, sigma: f64) -> i16 {
        (128. + sigma as f32 * self.normal())
            .round_ties_even()
            .clamp(0., 255.) as i16
            - 128
    }
    pub fn rgb(&mut self, pixels: &[[u8; 4]], sigma: f64) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(3 * pixels.len());
        for p in pixels {
            let delta = self.offset(sigma);
            bytes.extend(
                p[..3]
                    .iter()
                    .map(|&v| (v as i16 + delta).clamp(0, 255) as u8),
            );
        }
        bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn near_boundary_draws_in_outdoor_movie() {
        // Seed 6400001, frames 11 and 17. A rounded comparison rejects
        // both draws even though each lies inside its density curve.
        for (start, end) in [
            (5160314783502983074, 1144894875520781347),
            (16780282789201783255, 15770657385312391327),
        ] {
            let mut noise = Grain(start);
            noise.normal();
            assert_eq!(noise.0, end);
        }
    }
    #[test]
    fn frame_boundaries_preserve_the_draw_sequence() {
        let input = [[8, 50, 220, 0]; 4096];
        let combined = Grain::new(14261001).rgb(&input, 6.);
        let mut stream = Grain::new(14261001);
        let split: Vec<_> = input.chunks(15).flat_map(|p| stream.rgb(p, 6.)).collect();
        assert_eq!(combined, split);
        assert!(combined
            .as_chunks::<3>()
            .0
            .iter()
            .all(|p| p[2] - p[1] == 170));
        assert_eq!(
            Grain::new(0).rgb(&input, 0.),
            [8, 50, 220].repeat(input.len())
        );
    }
}
