//! Table des commandes vanilla traitées par le moteur typé : nom de la commande dans le catalogue
//! BDS → gestionnaire.

use super::engine::VanillaHandler;

pub fn handler(name: &str) -> Option<VanillaHandler> {
    let handler: VanillaHandler = match name {
        _ => return None,
    };
    Some(handler)
}
