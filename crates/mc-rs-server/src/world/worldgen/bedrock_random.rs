//! Générateur aléatoire de Bedrock : Mersenne Twister MT19937 (graine 32 bits).
//!
//! Bedrock n'utilise pas le `LegacyRandom` (LCG 48 bits) de Java pour placer ses structures : la graine
//! d'une région est tronquée à ses 32 bits de poids faible et sert à initialiser un MT19937 standard
//! (`init_genrand`). `next_int(n)` prend le reste de la division d'un tirage 32 bits. Vérifié contre les
//! résultats de `/locate` de BDS 1.26.52.3 (voir `structures::placement`).

const N: usize = 624;
const M: usize = 397;

/// MT19937, état de 624 mots.
#[derive(Clone)]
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

    /// Régénère les 624 mots, dans l'ordre de `genrand` : les indices `k + 1` et `k + M` sont repliés sur le
    /// tableau par trois boucles au lieu d'un modulo par mot (chaque générateur neuf passe par ici).
    fn twist(&mut self) {
        #[inline(always)]
        fn mix(upper: u32, lower: u32, far: u32) -> u32 {
            let y = (upper & 0x8000_0000) | (lower & 0x7fff_ffff);
            far ^ (y >> 1) ^ ((y & 1).wrapping_neg() & 0x9908_b0df)
        }
        let mt = &mut self.state;
        for k in 0..N - M {
            mt[k] = mix(mt[k], mt[k + 1], mt[k + M]);
        }
        for k in N - M..N - 1 {
            mt[k] = mix(mt[k], mt[k + 1], mt[k + M - N]);
        }
        mt[N - 1] = mix(mt[N - 1], mt[0], mt[M - 1]);
        self.index = 0;
    }

    /// Les `K` premiers tirages 32 bits d'un générateur initialisé avec `seed`, sans construire tout
    /// l'état : le tirage `i` (< 227) ne dépend que des mots `i`, `i + 1` et `i + 397` de l'état
    /// initial. Sert à écarter vite les chunks sources qui ne font rien.
    pub fn first_outputs<const K: usize>(seed: u32) -> [u32; K] {
        const { assert!(K < N - M) };
        // Mots 0 à M + K de l'état initial (tableau à la taille maximale, rempli en partie).
        let mut init = [0u32; N];
        init[0] = seed;
        for i in 1..=M + K {
            let prev = init[i - 1];
            init[i] = 1_812_433_253u32
                .wrapping_mul(prev ^ (prev >> 30))
                .wrapping_add(i as u32);
        }
        std::array::from_fn(|k| {
            let y = (init[k] & 0x8000_0000) | (init[k + 1] & 0x7fff_ffff);
            let mag = if y & 1 != 0 { 0x9908_b0df } else { 0 };
            temper(init[k + M] ^ (y >> 1) ^ mag)
        })
    }

    /// Tirage 32 bits (`genrand_int32`).
    pub fn next_u32(&mut self) -> u32 {
        if self.index >= N {
            self.twist();
        }
        let y = self.state[self.index];
        self.index += 1;
        temper(y)
    }

    /// Passe `n` tirages de 32 bits, comme `n` appels de [`Self::next_u32`] (chaque `next_int`, `next_float` ou
    /// `next_double` en consomme un).
    pub fn skip(&mut self, n: usize) {
        let mut left = n;
        while left > 0 {
            if self.index >= N {
                self.twist();
            }
            let step = left.min(N - self.index);
            self.index += step;
            left -= step;
        }
    }

    /// Entier dans `0..bound` (reste de la division, comme `Random::nextInt` de Bedrock). `bound` > 0.
    pub fn next_int(&mut self, bound: i32) -> i32 {
        debug_assert!(bound > 0);
        (self.next_u32() % bound as u32) as i32
    }

    /// Entier positif sur 31 bits (`Random::nextInt()` sans borne de Bedrock : tirage décalé d'un bit).
    pub fn next_int_unbounded(&mut self) -> i32 {
        (self.next_u32() >> 1) as i32
    }

    /// Double dans `[0, 1)` : un tirage 32 bits multiplié par 2^-32 (`Random::nextDouble` de BDS 1.26.52.3,
    /// Linux, 0x8a5aa70).
    pub fn next_double(&mut self) -> f64 {
        self.next_u32() as f64 * (1.0 / 4_294_967_296.0)
    }

    /// Flottant dans `[0, 1)`.
    pub fn next_float(&mut self) -> f32 {
        (self.next_u32() as f64 * (1.0 / 4_294_967_296.0)) as f32
    }
}

/// Graines par chunk de Bedrock, communes aux grottes en tunnels (chunks sources) et à la passe des
/// structures (`OverworldGenerator::postProcess` de BDS 1.26.52.3) : un MT19937 initialisé avec les 32 bits
/// faibles de la graine du monde donne `a = nextInt() | 1` puis `b = nextInt() | 1`, et la graine du chunk
/// `(cx, cz)` vaut `(cz * b + cx * a) ^ graine`, sur 32 bits.
#[derive(Debug, Clone, Copy)]
pub struct ChunkSeeds {
    level: u32,
    a: u32,
    b: u32,
}

impl ChunkSeeds {
    pub fn new(seed: u64) -> Self {
        let level = seed as u32;
        let mut base = BedrockRandom::new(level);
        let a = base.next_int_unbounded() as u32 | 1;
        let b = base.next_int_unbounded() as u32 | 1;
        Self { level, a, b }
    }

    pub fn at(&self, cx: i32, cz: i32) -> u32 {
        (cz as u32)
            .wrapping_mul(self.b)
            .wrapping_add((cx as u32).wrapping_mul(self.a))
            ^ self.level
    }
}

/// Mise en forme (« tempering ») d'un mot de l'état.
fn temper(mut y: u32) -> u32 {
    y ^= y >> 11;
    y ^= (y << 7) & 0x9d2c_5680;
    y ^= (y << 15) & 0xefc6_0000;
    y ^= y >> 18;
    y
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `skip(n)` laisse le générateur où l'auraient mis `n` tirages, d'un bout à l'autre de l'état.
    #[test]
    fn skip_matches_draws() {
        for n in [0, 1, 5, 623, 624, 625, 1500] {
            let mut drawn = BedrockRandom::new(42);
            let mut skipped = BedrockRandom::new(42);
            drawn.next_u32();
            skipped.next_u32();
            for _ in 0..n {
                drawn.next_u32();
            }
            skipped.skip(n);
            assert_eq!(drawn.next_u32(), skipped.next_u32(), "n = {n}");
        }
    }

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

    #[test]
    fn first_outputs_match_full_generator() {
        for seed in [0, 1, 5489, 12345, u32::MAX, 0x9e37_79b9] {
            let mut r = BedrockRandom::new(seed);
            let full: [u32; 8] = std::array::from_fn(|_| r.next_u32());
            assert_eq!(BedrockRandom::first_outputs::<8>(seed), full);
        }
    }
}
