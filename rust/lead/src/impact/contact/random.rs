//! Reproduce the studies' NumPy default_rng stream for unsigned seeds.
//! This is a statistical sampler for repeatable fits and date resampling.

use std::sync::OnceLock;
#[path = "random/mt.rs"]
mod mt;
pub use mt::Mt19937;

pub struct Rng {
    state: u128,
    increment: u128,
    spare: Option<u32>,
}

// SeedSequence mixes the low-order seed words with padding before producing
// four little-endian u64 words. The first word in each pair is PCG's high word.
fn seed_words(seed: &[u32]) -> [u128; 2] {
    let mut key = 0x43b0d7e5_u32;
    let mut hash = |x: u32| {
        let word = x ^ key;
        key = key.wrapping_mul(0x931e8875);
        let product = word.wrapping_mul(key);
        product ^ (product >> 16)
    };
    let mut pool: [u32; 4] =
        std::array::from_fn(|i| hash(seed.get(i).copied().unwrap_or_default()));
    for i in 0..4 {
        for j in 0..4 {
            if i != j {
                let word = pool[j]
                    .wrapping_mul(0xca01f9dd)
                    .wrapping_sub(hash(pool[i]).wrapping_mul(0x4973f715));
                pool[j] = word ^ (word >> 16);
            }
        }
    }
    for &extra in seed.iter().skip(4) {
        for slot in &mut pool {
            let word = slot
                .wrapping_mul(0xca01f9dd)
                .wrapping_sub(hash(extra).wrapping_mul(0x4973f715));
            *slot = word ^ (word >> 16);
        }
    }
    let mut key = 0x8b51f9dd_u32;
    let words: [u128; 8] = std::array::from_fn(|i| {
        let word = pool[i % 4] ^ key;
        key = key.wrapping_mul(0x58f38ded);
        let product = word.wrapping_mul(key);
        (product ^ (product >> 16)) as u128
    });
    [0, 4].map(|i| words[i] << 64 | words[i + 1] << 96 | words[i + 2] | words[i + 3] << 32)
}

const TAIL: f64 = 3.654_152_885_361_009;
const MANTISSA: f64 = (1u64 << 52) as f64;

struct Strips {
    width: [f64; 256],
    density: [f64; 256],
    fast: [u64; 256],
}

impl Strips {
    // Build the 256 equal-area normal Ziggurat strips from their outer edge.
    // Solve for the common area so the innermost strip closes at x=0.
    fn new() -> Self {
        let density = |x: f64| (-0.5 * x * x).exp();
        let next = |x: f64, area: f64| (-2. * (density(x) + area / x).ln()).max(0.).sqrt();
        let (mut lo, mut hi) = (0.00492, 0.00494);
        for _ in 0..48 {
            let area = (lo + hi) / 2.;
            let mut edge = TAIL;
            for _ in 1..255 {
                edge = next(edge, area);
                if edge == 0. {
                    break;
                }
            }
            if edge * (1. - density(edge)) > area {
                lo = area;
            } else {
                hi = area;
            }
        }
        let mut edges = [0.; 256];
        edges[255] = TAIL;
        for i in (1..255).rev() {
            edges[i] = next(edges[i + 1], lo);
        }
        let density = edges.map(density);
        let mut width = edges.map(|x| x / MANTISSA);
        width[0] = lo / density[255] / MANTISSA;
        let fast = std::array::from_fn(|i| (edges[(i + 255) % 256] / width[i]) as u64);
        Self {
            width,
            density,
            fast,
        }
    }
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self::from_words([seed as u32, (seed >> 32) as u32, 0, 0])
    }

    pub fn from_words(seed: [u32; 4]) -> Self {
        Self::from_entropy(&seed)
    }

    /// Wider study seeds are supplied least-significant word first.
    pub(crate) fn from_entropy(seed: &[u32]) -> Self {
        let [initial, stream] = seed_words(seed);
        let increment = (stream << 1) | 1;
        let mut rng = Self {
            state: initial.wrapping_add(increment),
            increment,
            spare: None,
        };
        rng.bits();
        rng
    }

    fn bits(&mut self) -> u64 {
        self.state = self
            .state
            .wrapping_mul(47026247687942121848144207491837523525)
            .wrapping_add(self.increment);
        ((self.state >> 64) as u64 ^ self.state as u64).rotate_right((self.state >> 122) as u32)
    }

    pub fn draw(&mut self) -> u32 {
        if let Some(high) = self.spare.take() {
            return high;
        }
        let bits = self.bits();
        self.spare = Some((bits >> 32) as u32);
        bits as u32
    }

    pub fn uniform(&mut self) -> f64 {
        (self.bits() >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn normal(&mut self) -> f64 {
        static TABLE: OnceLock<Strips> = OnceLock::new();
        let strips = TABLE.get_or_init(Strips::new);
        loop {
            let raw = self.bits();
            let i = (raw & 255) as usize;
            let magnitude = (raw >> 9) & ((1u64 << 52) - 1);
            let x = (magnitude as f64) * strips.width[i];
            let signed = if raw & 256 == 0 { x } else { -x };
            if magnitude < strips.fast[i] {
                return signed;
            }
            if i == 0 {
                loop {
                    let distance = -(-self.uniform()).ln_1p() / TAIL;
                    if -2. * (-self.uniform()).ln_1p() > distance * distance {
                        let tail = TAIL + distance;
                        return if magnitude & 256 == 0 { tail } else { -tail };
                    }
                }
            }
            let y =
                strips.density[i] + self.uniform() * (strips.density[i - 1] - strips.density[i]);
            if y < (-0.5 * x * x).exp() {
                return signed;
            }
        }
    }

    // Sensor noise uses a separate 23-bit Ziggurat, consuming one 32-bit
    // draw per fast-path sample. Casting doubles would shift the whole frame.
    pub fn normal_f32(&mut self) -> f32 {
        static TABLE: OnceLock<Strips> = OnceLock::new();
        let strips = TABLE.get_or_init(Strips::new);
        let unit = |rng: &mut Self| (rng.draw() >> 8) as f32 / (1u32 << 24) as f32;
        loop {
            let raw = self.draw();
            let i = (raw & 255) as usize;
            let magnitude = raw >> 9;
            let x = magnitude as f32 * (strips.width[i] * (1u64 << 29) as f64) as f32;
            let signed = if raw & 256 == 0 { x } else { -x };
            // Round the 52-bit cutoffs to the nearest 23-bit integer.
            // Truncating here consumes an extra draw on rare boundary hits.
            if magnitude < ((strips.fast[i] + (1 << 28)) >> 29) as u32 {
                return signed;
            }
            if i == 0 {
                loop {
                    let distance = -(-unit(self)).ln_1p() * TAIL.recip() as f32;
                    if -2. * (-unit(self)).ln_1p() > distance * distance {
                        let tail = TAIL as f32 + distance;
                        return if magnitude & 256 == 0 { tail } else { -tail };
                    }
                }
            }
            let lower = strips.density[i] as f32;
            let y = lower + unit(self) * (strips.density[i - 1] as f32 - lower);
            // The reference keeps the strip test in double precision.
            if (y as f64) < (-0.5 * (x as f64) * (x as f64)).exp() {
                return signed;
            }
        }
    }

    pub fn index(&mut self, high: usize) -> usize {
        assert!((1..=u32::MAX as usize).contains(&high));
        let n = high as u32;
        if n == 1 {
            return 0;
        }
        let cutoff = n.wrapping_neg() % n;
        loop {
            let product = self.draw() as u64 * n as u64;
            if product as u32 >= cutoff {
                return (product >> 32) as usize;
            }
        }
    }

    // The permutation routine uses bit-mask rejection. Sampling without
    // replacement below uses multiply-high instead, even for its final shuffle.
    pub fn permutation(&mut self, n: usize) -> Vec<usize> {
        assert!(n <= u32::MAX as usize);
        let mut indices: Vec<_> = (0..n).collect();
        for i in (1..n).rev() {
            let mask = u32::MAX >> (i as u32).leading_zeros();
            loop {
                let j = (self.draw() & mask) as usize;
                if j <= i {
                    indices.swap(i, j);
                    break;
                }
            }
        }
        indices
    }

    pub fn sample(&mut self, n: usize, count: usize) -> Result<Vec<usize>, String> {
        if count > n || n > u32::MAX as usize {
            return Err("unsupported sample size".into());
        }
        if n > 10_000 && count > n / 50 {
            let mut indices: Vec<_> = (0..n).collect();
            for i in (n - count..n).rev() {
                indices.swap(i, self.index(i + 1));
            }
            return Ok(indices.split_off(n - count));
        }
        let mut out = Vec::with_capacity(count);
        for i in n - count..n {
            let j = self.index(i + 1);
            out.push(if out.contains(&j) { i } else { j });
        }
        for i in (1..count).rev() {
            out.swap(i, self.index(i + 1));
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn seeded_study_draws() {
        let mut rng = Rng::new(42);
        assert_eq!(rng.state, 274674114334540486603088602300644985544);
        assert_eq!(rng.increment, 332724090758049132448979897138935081983);
        for expected in [
            0.30471707975443135,
            -1.0399841062404955,
            0.7504511958064572,
            0.9405647163912139,
            -1.9510351886538364,
        ] {
            let value = rng.normal();
            assert!((value - expected).abs() < 1e-12, "{value} vs {expected}");
        }
        assert_eq!(Rng::new(42).sample(10, 5).unwrap(), [5, 3, 7, 0, 4]);
        assert_eq!(Rng::new(42).permutation(10), [5, 6, 0, 7, 3, 2, 4, 9, 1, 8]);
    }

    #[test]
    fn sensor_noise_is_a_single_precision_substream() {
        let mut a = Rng::from_words([42, 0, 0, 0]);
        let mut b = Rng::new(42);
        for _ in 0..1000 {
            assert_eq!(a.normal_f32(), b.normal_f32());
        }
        // The native distribution reference hits an exact integer cutoff
        // and a near-equal acceptance probability on these two frames.
        for (seed, frame, skip, expected) in [
            (2950, 20, 362772, [1075277933, 1045522381, 3212802239]),
            (2939, 34, 231510, [1066386077, 1032122450, 3216921435]),
        ] {
            let mut camera = Rng::from_words([seed, 2, frame + 2, 722]);
            for _ in 0..skip {
                camera.normal_f32();
            }
            assert_eq!(
                std::array::from_fn(|_| camera.normal_f32().to_bits()),
                expected
            );
        }
    }
}
