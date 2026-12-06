//! Places du serveur : joueurs connectés et maximum (`[server] max_players`, `/setmaxplayers`).
//!
//! Relevé sur BDS 1.26.66.1 (banc de parité, suite `refus-plein`) : un joueur prend sa place une fois le
//! chiffrement établi ; quand le serveur est plein, BDS répond au `ClientToServerHandshake` par un
//! `Disconnect` de raison `ServerFull` (25), sans message. Le ping RakNet annonce les joueurs placés. La
//! place se rend quand la connexion disparaît.

use std::sync::atomic::{AtomicU32, Ordering};

#[derive(Debug)]
pub struct PlayerSlots {
    taken: AtomicU32,
    max: AtomicU32,
}

impl PlayerSlots {
    pub fn new(max: u32) -> Self {
        Self {
            taken: AtomicU32::new(0),
            max: AtomicU32::new(max),
        }
    }

    /// Prend une place s'il en reste une ; deux connexions qui arrivent ensemble ne peuvent pas prendre la
    /// dernière toutes les deux.
    pub fn try_take(&self) -> bool {
        let max = self.max.load(Ordering::Relaxed);
        self.taken
            .try_update(Ordering::AcqRel, Ordering::Acquire, |taken| {
                (taken < max).then_some(taken + 1)
            })
            .is_ok()
    }

    pub fn release(&self) {
        let _ = self
            .taken
            .try_update(Ordering::AcqRel, Ordering::Acquire, |taken| {
                taken.checked_sub(1)
            });
    }

    /// Joueurs placés, ceux que le ping annonce.
    pub fn taken(&self) -> u32 {
        self.taken.load(Ordering::Acquire)
    }

    pub fn set_max(&self, max: u32) {
        self.max.store(max, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_slot_goes_once_and_comes_back_on_release() {
        let slots = PlayerSlots::new(2);
        assert!(slots.try_take());
        assert!(slots.try_take());
        assert!(!slots.try_take());
        assert_eq!(slots.taken(), 2);
        slots.release();
        assert!(slots.try_take());
        slots.set_max(1);
        assert!(!slots.try_take());
        slots.release();
        slots.release();
        slots.release();
        assert_eq!(slots.taken(), 0);
    }
}
