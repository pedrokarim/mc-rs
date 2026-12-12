//! Cache borné des calculs partagés entre chunks voisins (terrain avant features, coins, lacs, donjons).
//!
//! Une feature de BDS lit le terrain des chunks qui entourent son chunk source : chaque chunk relit donc ceux
//! de ses huit voisins. Les workers génèrent la vue d'un joueur en spirale, de proche en proche ; un terrain
//! calculé pour un voisin est relu par les chunks de l'anneau suivant, une centaine de chunks plus tard à la
//! distance de vue 16. Le cache doit le garder jusque-là : quand il est plein, il oublie l'entrée la plus
//! ancienne, jamais tout d'un coup. Vider tout le cache à 256 entrées faisait recalculer le terrain de chaque
//! chunk 2,5 fois en moyenne (40-PERFORMANCE.md, « Chargement des chunks vu du client »).

use std::collections::{HashMap, VecDeque};
use std::hash::Hash;

/// Cache de capacité fixe : à l'ajout d'une entrée de trop, la plus ancienne part.
pub(crate) struct FifoCache<K, V> {
    entries: HashMap<K, V>,
    order: VecDeque<K>,
    capacity: usize,
}

impl<K: Copy + Eq + Hash, V> FifoCache<K, V> {
    pub(crate) fn new(capacity: usize) -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            capacity,
        }
    }

    pub(crate) fn get(&self, key: &K) -> Option<&V> {
        self.entries.get(key)
    }

    pub(crate) fn contains_key(&self, key: &K) -> bool {
        self.entries.contains_key(key)
    }

    /// Ajoute ou remplace l'entrée de `key`. Une entrée remplacée garde sa place dans l'ordre d'arrivée.
    pub(crate) fn insert(&mut self, key: K, value: V) {
        if self.entries.insert(key, value).is_none() {
            self.order.push_back(key);
        }
        while self.entries.len() > self.capacity {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            self.entries.remove(&oldest);
        }
    }

    /// Retire l'entrée de `key` et la rend.
    pub(crate) fn take(&mut self, key: &K) -> Option<V> {
        let value = self.entries.remove(key)?;
        self.order.retain(|k| k != key);
        Some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drops_only_the_oldest_entry_when_full() {
        let mut cache = FifoCache::new(2);
        cache.insert(1, "a");
        cache.insert(2, "b");
        cache.insert(3, "c");
        assert_eq!(cache.get(&1), None);
        assert_eq!(cache.get(&2), Some(&"b"));
        assert_eq!(cache.get(&3), Some(&"c"));
    }

    #[test]
    fn taken_entry_frees_its_place() {
        let mut cache = FifoCache::new(2);
        cache.insert(1, "a");
        cache.insert(2, "b");
        assert_eq!(cache.take(&1), Some("a"));
        cache.insert(3, "c");
        assert_eq!(cache.get(&2), Some(&"b"));
        assert_eq!(cache.get(&3), Some(&"c"));
    }
}
