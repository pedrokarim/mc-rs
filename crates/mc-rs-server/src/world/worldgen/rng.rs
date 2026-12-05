//! RNG vanilla Minecraft 1.18+ : `XoroshiroRandomSource` (Xoroshiro128++)
//! et la factory positionnelle `fromHashOf` (md5).
//!
//! Porté fidèlement depuis `net.minecraft.world.level.levelgen.XoroshiroRandomSource`
//! et `RandomSupport`. Les valeurs sont en `u64` : les opérations bit-à-bit et
//! l'arithmétique en complément à deux sont identiques au `long` signé de Java.

use md5::{Digest, Md5};

const GOLDEN_RATIO_64: u64 = 0x9E37_79B9_7F4A_7C15;
const SILVER_RATIO_64: u64 = 0x6A09_E667_F3BC_C909;

/// 2^-53, facteur de `nextDouble` (identique à Java).
const DOUBLE_UNIT: f64 = 1.110_223_024_625_156_5e-16;

#[inline]
fn mix_stafford13(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Décompose une seed 64-bit en état 128-bit mixé (RandomSupport).
fn upgrade_seed_to_128bit(seed: u64) -> (u64, u64) {
    let lo = seed ^ SILVER_RATIO_64;
    let hi = lo.wrapping_add(GOLDEN_RATIO_64);
    (mix_stafford13(lo), mix_stafford13(hi))
}

/// `java.util.Random` (générateur congruentiel 48 bits). BDS s'en sert pour placer les structures décrites
/// par les `structure_set` de ses packs de comportement (ruines de sentier) et les chambres d'épreuves.
pub struct JavaRandom {
    state: u64,
}

impl JavaRandom {
    const MULTIPLIER: u64 = 0x5_DEEC_E66D;
    const MASK: u64 = (1 << 48) - 1;

    pub fn new(seed: u64) -> Self {
        Self {
            state: (seed ^ Self::MULTIPLIER) & Self::MASK,
        }
    }

    fn next(&mut self, bits: u32) -> i32 {
        self.state = (self.state.wrapping_mul(Self::MULTIPLIER).wrapping_add(0xB)) & Self::MASK;
        (self.state >> (48 - bits)) as i64 as i32
    }

    /// `nextInt(bound)`, `bound > 0`.
    pub fn next_int(&mut self, bound: i32) -> i32 {
        if bound.isolate_lowest_one() == bound {
            return ((bound as i64 * self.next(31) as i64) >> 31) as i32;
        }
        loop {
            let bits = self.next(31);
            let val = bits % bound;
            if bits.wrapping_sub(val).wrapping_add(bound - 1) >= 0 {
                return val;
            }
        }
    }

    pub fn set_seed(&mut self, seed: u64) {
        self.state = (seed ^ Self::MULTIPLIER) & Self::MASK;
    }

    pub fn next_long(&mut self) -> u64 {
        let hi = self.next(32) as i64;
        let lo = self.next(32) as i64;
        (hi << 32).wrapping_add(lo) as u64
    }

    pub fn next_float(&mut self) -> f32 {
        self.next(24) as f32 * (1.0 / (1 << 24) as f32)
    }

    /// `WorldgenRandom.setLargeFeatureSeed` de Java : générateur d'une structure dont le départ est dans le
    /// chunk `(cx, cz)` (0xd2e1550 chez BDS, structures `br::worldgen`).
    pub fn set_large_feature_seed(&mut self, seed: u64, cx: i32, cz: i32) {
        self.set_seed(seed);
        let a = self.next_long();
        let b = self.next_long();
        let mixed = (cx as i64 as u64).wrapping_mul(a) ^ (cz as i64 as u64).wrapping_mul(b) ^ seed;
        self.set_seed(mixed);
    }

    /// Générateur propre à une position (`Mth.getSeed`, puis `LegacyRandomSource`). BDS (0xd2be660) fait les
    /// produits sur 64 bits, là où Java multiplie `x` en 32 bits : les deux diffèrent au-delà de x = ±686.
    pub fn at_position(x: i32, y: i32, z: i32) -> Self {
        Self::new(position_seed(x, y, z))
    }
}

/// `Mth.getSeed(x, y, z)` tel que BDS le calcule (0xd2be660, 0xd33ec10).
pub fn position_seed(x: i32, y: i32, z: i32) -> u64 {
    let l = ((x as i64).wrapping_mul(3_129_871) ^ (z as i64).wrapping_mul(116_129_781) ^ y as i64)
        as u64;
    l.wrapping_mul(l.wrapping_mul(42_317_861).wrapping_add(11)) >> 16
}

/// Source aléatoire Xoroshiro128++ vanilla.
#[derive(Clone)]
pub struct XoroshiroRandom {
    lo: u64,
    hi: u64,
}

impl XoroshiroRandom {
    /// Crée une source depuis une seed 64-bit (mixée en 128-bit).
    pub fn from_seed(seed: u64) -> Self {
        let (lo, hi) = upgrade_seed_to_128bit(seed);
        Self::from_parts(lo, hi)
    }

    /// Crée une source depuis l'état 128-bit brut.
    /// Si l'état est entièrement nul, vanilla le remplace par (GOLDEN, SILVER).
    pub fn from_parts(lo: u64, hi: u64) -> Self {
        if (lo | hi) == 0 {
            Self {
                lo: GOLDEN_RATIO_64,
                hi: SILVER_RATIO_64,
            }
        } else {
            Self { lo, hi }
        }
    }

    /// Cœur Xoroshiro128++ : produit 64 bits et avance l'état.
    #[inline]
    pub fn next_long(&mut self) -> u64 {
        let l = self.lo;
        let m = self.hi;
        let n = l.wrapping_add(m).rotate_left(17).wrapping_add(l);
        let m = m ^ l;
        self.lo = l.rotate_left(49) ^ m ^ (m << 21);
        self.hi = m.rotate_left(28);
        n
    }

    /// Les `bits` de poids fort du prochain long (Java `next(int bits)`).
    #[inline]
    fn next_bits(&mut self, bits: u32) -> u64 {
        self.next_long() >> (64 - bits)
    }

    /// Les 32 bits de poids FAIBLE du prochain long : vanilla
    /// `XoroshiroRandomSource.nextInt()` = `(int) nextLong()`, contrairement à `nextFloat`/`nextDouble`
    /// qui prennent les bits de poids fort.
    #[inline]
    pub fn next_int(&mut self) -> i32 {
        self.next_long() as i32
    }

    /// `nextInt(bound)` vanilla (Lemire avec rejet), bound > 0.
    pub fn next_int_bound(&mut self, bound: i32) -> i32 {
        debug_assert!(bound > 0);
        let i = bound as u32 as u64;
        let mut l = self.next_int() as u32 as u64;
        let mut m = l.wrapping_mul(i);
        let mut n = m & 0xFFFF_FFFF;
        if n < i {
            // Integer.remainderUnsigned(~bound + 1, bound) = (2^32 - bound) % bound
            let j = (0u32.wrapping_sub(bound as u32) % bound as u32) as u64;
            while n < j {
                l = self.next_int() as u32 as u64;
                m = l.wrapping_mul(i);
                n = m & 0xFFFF_FFFF;
            }
        }
        (m >> 32) as i32
    }

    #[inline]
    pub fn next_double(&mut self) -> f64 {
        (self.next_long() >> 11) as f64 * DOUBLE_UNIT
    }

    #[inline]
    pub fn next_float(&mut self) -> f32 {
        (self.next_bits(24) as f32) * 5.9604645e-8 // 2^-24
    }

    pub fn next_bool(&mut self) -> bool {
        (self.next_long() & 1) != 0
    }

    /// Fabrique positionnelle pour dériver des sources nommées.
    ///
    /// Vanilla : `new XoroshiroPositionalRandomFactory(nextLong(), nextLong())`
    /// — consomme DEUX longs de la source (n'utilise pas l'état courant). Cet
    /// ordre est critique pour la parité de seeding du bruit.
    pub fn fork_positional(&mut self) -> PositionalRandomFactory {
        let lo = self.next_long();
        let hi = self.next_long();
        PositionalRandomFactory { lo, hi }
    }
}

/// `XoroshiroPositionalRandomFactory` : dérive des sources déterministes
/// à partir d'un nom (hash md5) ou d'une position.
#[derive(Clone)]
pub struct PositionalRandomFactory {
    lo: u64,
    hi: u64,
}

impl PositionalRandomFactory {
    /// Dérive une source depuis le hash md5 d'un nom (ex: `"minecraft:temperature"`,
    /// `"octave_-7"`). Le md5 (16 octets) est lu en deux longs big-endian, puis
    /// XORé avec l'état de la factory.
    // Nom calqué sur l'API vanilla `fromHashOf` ; prend `&self` à dessein.
    #[allow(clippy::wrong_self_convention)]
    pub fn from_hash_of(&self, name: &str) -> XoroshiroRandom {
        let digest = Md5::digest(name.as_bytes());
        let l = u64::from_be_bytes(digest[0..8].try_into().unwrap());
        let m = u64::from_be_bytes(digest[8..16].try_into().unwrap());
        XoroshiroRandom::from_parts(l ^ self.lo, m ^ self.hi)
    }

    /// Dérive une source depuis une position (vanilla
    /// `XoroshiroPositionalRandomFactory.at` = `Mth.getSeed(x,y,z) ^ seedLo`).
    pub fn at(&self, x: i32, y: i32, z: i32) -> XoroshiroRandom {
        let seed = mth_get_seed(x, y, z) as u64 ^ self.lo;
        XoroshiroRandom::from_parts(seed, self.hi)
    }
}

/// `Mth.getSeed(x, y, z)` vanilla.
#[inline]
fn mth_get_seed(x: i32, y: i32, z: i32) -> i64 {
    let mut l =
        (x.wrapping_mul(3_129_871)) as i64 ^ (z as i64).wrapping_mul(116_129_781) ^ (y as i64);
    l = l
        .wrapping_mul(l)
        .wrapping_mul(42_317_861)
        .wrapping_add(l.wrapping_mul(11));
    l >> 16
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `new Random(0).nextInt()` vaut -1155484576 en Java ; `nextInt(16)` en reprend les 31 bits de poids
    /// fort.
    #[test]
    fn java_random_matches_java() {
        let mut r = JavaRandom::new(0);
        assert_eq!(r.next(32), -1_155_484_576);
        // 16 · (3139482720 >> 1) >> 31
        let mut r = JavaRandom::new(0);
        assert_eq!(r.next_int(16), 11);
        // `new Random(0).nextLong()` : (-1155484576 << 32) + -723955400.
        let mut r = JavaRandom::new(0);
        assert_eq!(r.next_long() as i64, -4_962_768_465_676_381_896);
    }

    #[test]
    fn deterministic_same_seed() {
        let mut a = XoroshiroRandom::from_seed(12345);
        let mut b = XoroshiroRandom::from_seed(12345);
        for _ in 0..1000 {
            assert_eq!(a.next_long(), b.next_long());
        }
    }

    /// `nextInt()` prend les 32 bits de poids faible de `nextLong()` (vanilla, et deepslate :
    /// `nextLong` = 0xbc971d6b63064af6 pour cette seed). Les prendre en poids fort faussait les tables de
    /// permutation de tous les bruits, donc tout le climat.
    #[test]
    fn next_int_takes_low_bits() {
        let mut r = XoroshiroRandom::from_seed(4817747595384169343);
        assert_eq!(r.next_int(), 0x6306_4af6);
    }

    #[test]
    fn different_seeds_diverge() {
        let mut a = XoroshiroRandom::from_seed(1);
        let mut b = XoroshiroRandom::from_seed(2);
        assert_ne!(a.next_long(), b.next_long());
    }

    #[test]
    fn next_int_bound_in_range() {
        let mut r = XoroshiroRandom::from_seed(42);
        for _ in 0..10000 {
            let v = r.next_int_bound(256);
            assert!((0..256).contains(&v));
        }
    }

    #[test]
    fn next_double_unit_interval() {
        let mut r = XoroshiroRandom::from_seed(7);
        for _ in 0..10000 {
            let d = r.next_double();
            assert!((0.0..1.0).contains(&d));
        }
    }

    #[test]
    fn from_hash_of_deterministic_and_distinct() {
        let mut base = XoroshiroRandom::from_seed(999);
        let f = base.fork_positional();
        let mut t1 = f.from_hash_of("minecraft:temperature");
        let mut t2 = f.from_hash_of("minecraft:temperature");
        let mut h = f.from_hash_of("minecraft:vegetation");
        assert_eq!(t1.next_long(), t2.next_long());
        // Noms différents → flux différents.
        let mut t1b = f.from_hash_of("minecraft:temperature");
        assert_ne!(t1b.next_long(), h.next_long());
    }

    #[test]
    fn all_zero_state_is_replaced() {
        let r = XoroshiroRandom::from_parts(0, 0);
        assert_eq!(r.lo, GOLDEN_RATIO_64);
        assert_eq!(r.hi, SILVER_RATIO_64);
    }
}
