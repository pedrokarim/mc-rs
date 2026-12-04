//! Générateur aléatoire de Bedrock : Mersenne Twister MT19937 (graine 32 bits).
//!
//! Bedrock n'utilise pas le `LegacyRandom` (LCG 48 bits) de Java pour placer ses structures : la graine
//! d'une région est tronquée à ses 32 bits de poids faible et sert à initialiser un MT19937 standard
//! (`init_genrand`). `next_int(n)` prend le reste de la division d'un tirage 32 bits. Vérifié contre les
//! résultats de `/locate` de BDS 1.26.52.3 (voir `structures::placement`).

const N: usize = 624;
const M: usize = 397;

/// MT19937, état de 624 mots.
pub struct BedrockRandom {
    state: Box<[u32; N]>,
    index: usize,
}

impl BedrockRandom {
    /// `init_genrand(seed)`.
    pub fn new(seed: u32) -> Self {
        let mut state = Box::new([0u32; N]);
        state[0] = seed;
        for i in 1..N {
            let prev = state[i - 1];
            state[i] = 1_812_433_253u32
                .wrapping_mul(prev ^ (prev >> 30))
                .wrapping_add(i as u32);
        }
        Self { state, index: N }
    }

    fn twist(&mut self) {
        let mt = &mut self.state;
        for k in 0..N {
            let y = (mt[k] & 0x8000_0000) | (mt[(k + 1) % N] & 0x7fff_ffff);
            let mag = if y & 1 != 0 { 0x9908_b0df } else { 0 };
            mt[k] = mt[(k + M) % N] ^ (y >> 1) ^ mag;
        }
        self.index = 0;
    }

    /// Tirage 32 bits (`genrand_int32`).
    pub fn next_u32(&mut self) -> u32 {
        if self.index >= N {
            self.twist();
        }
        let mut y = self.state[self.index];
        self.index += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0xefc6_0000;
        y ^= y >> 18;
        y
    }

    /// Entier dans `0..bound` (reste de la division, comme `Random::nextInt` de Bedrock). `bound` > 0.
    pub fn next_int(&mut self, bound: i32) -> i32 {
        debug_assert!(bound > 0);
        (self.next_u32() % bound as u32) as i32
    }

    /// Flottant dans `[0, 1)`.
    pub fn next_float(&mut self) -> f32 {
        (self.next_u32() as f64 * (1.0 / 4_294_967_296.0)) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_reference_mt19937() {
        // Valeur de contrôle de l'implémentation de référence (graine par défaut 5489).
        assert_eq!(BedrockRandom::new(5489).next_u32(), 3_499_211_612);
        let mut r = BedrockRandom::new(12345);
        assert_eq!(
            [r.next_u32(), r.next_u32(), r.next_u32()],
            [3_992_670_690, 3_823_185_381, 1_358_822_685]
        );
        let mut r = BedrockRandom::new(0);
        assert_eq!([r.next_u32(), r.next_u32()], [2_357_136_044, 2_546_248_239]);
    }
}
