// Full MT19937 state is needed for the validation permutations of the
// histogram-based spin benchmark, as well as the shorter forest seed stream.
pub struct Mt19937 {
    state: [u32; 624],
    at: usize,
}
impl Mt19937 {
    /// MT's init_by_array seeds the historical scene scheduler from the
    /// little-endian words of an integer. Forest seeds use new() below.
    pub fn from_words(words: &[u32]) -> Self {
        let mut rng = Self::new(19_650_218);
        let mut i = 1;
        let words = if words.is_empty() { &[0][..] } else { words };
        for (n, multiplier) in [(624.max(words.len()), 1_664_525), (623, 1_566_083_941)] {
            for j in 0..n {
                let last = rng.state[i - 1];
                let value = rng.state[i] ^ (last ^ (last >> 30)).wrapping_mul(multiplier);
                rng.state[i] = if n == 623 {
                    value.wrapping_sub(i as u32)
                } else {
                    let k = j % words.len();
                    value.wrapping_add(words[k]).wrapping_add(k as u32)
                };
                i += 1;
                if i == 624 {
                    rng.state[0] = rng.state[623];
                    i = 1;
                }
            }
        }
        rng.state[0] = 0x80000000;
        rng
    }
    pub fn new(seed: u32) -> Self {
        let mut state = [0u32; 624];
        state[0] = seed;
        for i in 1..624 {
            let a = state[i - 1];
            state[i] = (a ^ (a >> 30))
                .wrapping_mul(1_812_433_253)
                .wrapping_add(i as u32);
        }
        Self { state, at: 0 }
    }
    pub fn draw(&mut self) -> u32 {
        let i = self.at;
        self.at = (i + 1) % 624;
        let pair = (self.state[i] & 0x80000000) | (self.state[self.at] & 0x7fffffff);
        let mut y =
            self.state[(i + 397) % 624] ^ (pair >> 1) ^ if pair & 1 != 0 { 0x9908b0df } else { 0 };
        self.state[i] = y;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c5680;
        y ^= (y << 15) & 0xefc60000;
        y ^ (y >> 18)
    }
    pub fn permute(&mut self, x: &mut [usize]) {
        for i in (1..x.len()).rev() {
            let mask = u32::MAX >> (i as u32).leading_zeros();
            loop {
                let j = (self.draw() & mask) as usize;
                if j <= i {
                    x.swap(i, j);
                    break;
                }
            }
        }
    }
}
