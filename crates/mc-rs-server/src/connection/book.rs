//! Livre et plume : pages écrites, ajoutées, retirées, échangées, puis signature (paquet `BookEdit`).
//!
//! Port de PMMP `InGamePacketHandler::handleBookEdit` et `WritableBookBase` : la NBT `pages` est une liste de
//! composés `{text, photoname}` ; signé, le livre devient un livre écrit (`author`, `title`, `generation` 0).

use mc_rs_nbt::{NbtCompound, NbtTag};
use mc_rs_proto::packets::player::ItemStack;
use mc_rs_proto::packets::world::{BookEdit, BookEditAction};

use super::Connection;
use crate::inventory_manager::InvKey;
use crate::player::items::item_name;

/// PMMP `PAGE_LENGTH_SOFT_LIMIT_CHARS` : une page plus longue annule la modification.
const PAGE_SOFT_LIMIT: usize = 512;
/// PMMP : un joueur ne fait pas passer un livre au-delà de 50 pages.
const MAX_PAGES: usize = 50;
/// PMMP : titre (16 caractères) et auteur (256, limite que vanilla n'a pas).
const TITLE_SOFT_LIMIT: usize = 16;
const AUTHOR_SOFT_LIMIT: usize = 256;

fn page(text: String, photo: String) -> NbtTag {
    let mut compound = NbtCompound::new();
    compound.insert("text".into(), NbtTag::String(text));
    compound.insert("photoname".into(), NbtTag::String(photo));
    NbtTag::Compound(compound)
}

fn pages_of(book: &ItemStack) -> Vec<NbtTag> {
    match crate::item_extra_data::nbt_of(book).and_then(|nbt| nbt.get("pages").cloned()) {
        Some(NbtTag::List(pages)) => pages,
        _ => Vec::new(),
    }
}

/// PMMP `TextFormat::clean($s, false)` : retire les caractères de la zone d'usage privé (U+E000 à U+F8FF) et
/// les séquences d'échappement ANSI (`ESC`, `(`, `[` ou `]`, chiffres, `;`, `[` ou `(`, puis `B` ou `m`), puis
/// tout `ESC` restant ; les codes de format `§` restent.
fn clean(text: &str) -> String {
    let chars: Vec<char> = text
        .chars()
        .filter(|c| !('\u{E000}'..='\u{F8FF}').contains(c))
        .collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\x1b' && matches!(chars.get(i + 1), Some('(' | '[' | ']')) {
            let body = chars[i + 2..]
                .iter()
                .take_while(|c| c.is_ascii_digit() || matches!(c, ';' | '[' | '('))
                .count();
            if body > 0 && matches!(chars.get(i + 2 + body), Some('B' | 'm')) {
                i += 3 + body;
                continue;
            }
        }
        if chars[i] != '\x1b' {
            out.push(chars[i]);
        }
        i += 1;
    }
    out
}

/// PMMP `checkBookText` : texte nettoyé, `None` au-delà de la limite douce (modification annulée).
fn checked(text: &str, soft_limit: usize) -> Option<String> {
    let clean = clean(text);
    (clean.chars().count() <= soft_limit).then_some(clean)
}

/// Pages du livre après l'action, `None` si PMMP refuse ou annule la modification.
fn edited_pages(mut pages: Vec<NbtTag>, action: &BookEditAction) -> Option<Vec<NbtTag>> {
    let exists = |pages: &Vec<NbtTag>, n: i32| n >= 0 && (n as usize) < pages.len();
    match action {
        BookEditAction::ReplacePage {
            page: n,
            text,
            photo,
        } => {
            // `setPageText` : les pages manquantes jusqu'à celle-ci sont créées vides.
            let n = usize::try_from(*n).ok()?;
            let text = checked(text, PAGE_SOFT_LIMIT)?;
            while pages.len() <= n {
                pages.push(page(String::new(), String::new()));
            }
            pages[n] = page(text, photo.clone());
        }
        BookEditAction::AddPage {
            page: n,
            text,
            photo,
        } => {
            // Insertion avant une page qui existe déjà.
            if !exists(&pages, *n) {
                return None;
            }
            let text = checked(text, PAGE_SOFT_LIMIT)?;
            pages.insert(*n as usize, page(text, photo.clone()));
        }
        BookEditAction::DeletePage { page: n } => {
            if !exists(&pages, *n) {
                return None;
            }
            pages.remove(*n as usize);
        }
        BookEditAction::SwapPages { page: a, other: b } => {
            // Le client crée des pages sans prévenir avant de les échanger.
            if !exists(&pages, *a) || !exists(&pages, *b) {
                let last = usize::try_from((*a).max(*b)).ok()?;
                while pages.len() <= last {
                    pages.push(page(String::new(), String::new()));
                }
            }
            pages.swap(usize::try_from(*a).ok()?, usize::try_from(*b).ok()?);
        }
        BookEditAction::Sign { .. } => {}
    }
    Some(pages)
}

impl Connection {
    /// PMMP `handleBookEdit` : le livre et plume de l'emplacement `slot` de l'inventaire est modifié, puis remis
    /// à sa place (le client reçoit l'emplacement).
    pub(super) fn handle_book_edit(&mut self, edit: BookEdit) {
        let Ok(slot) = usize::try_from(edit.slot) else {
            return;
        };
        let Some(old) = self.inventory.slots.get(slot).map(|s| s.item.clone()) else {
            return;
        };
        if item_name(&old) != Some("minecraft:writable_book") {
            return;
        }
        let old_count = pages_of(&old).len();
        let Some(pages) = edited_pages(pages_of(&old), &edit.action) else {
            return;
        };
        if pages.len() > old_count && pages.len() > MAX_PAGES {
            return;
        }
        let mut book = old;
        if let BookEditAction::Sign { title, author, .. } = &edit.action {
            let (Some(title), Some(author)) = (
                checked(title, TITLE_SOFT_LIMIT),
                checked(author, AUTHOR_SOFT_LIMIT),
            ) else {
                return;
            };
            book = ItemStack {
                id: crate::item_registry::required_item_id("minecraft:written_book"),
                ..book
            };
            crate::item_extra_data::edit_nbt(&mut book, |nbt| {
                nbt.insert("author".into(), NbtTag::String(author));
                nbt.insert("title".into(), NbtTag::String(title));
                nbt.insert("generation".into(), NbtTag::Int(0));
            });
        }
        crate::item_extra_data::edit_nbt(&mut book, |nbt| {
            if pages.is_empty() {
                nbt.remove("pages");
            } else {
                nbt.insert("pages".into(), NbtTag::List(pages));
            }
        });
        self.inventory_manager
            .set_slot(&mut self.inventory, InvKey::Main, slot, book);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(pages: &[NbtTag]) -> Vec<&str> {
        pages
            .iter()
            .map(|p| match p {
                NbtTag::Compound(c) => match c.get("text") {
                    Some(NbtTag::String(s)) => s.as_str(),
                    _ => "?",
                },
                _ => "?",
            })
            .collect()
    }

    fn replace(n: i32, text: &str) -> BookEditAction {
        BookEditAction::ReplacePage {
            page: n,
            text: text.into(),
            photo: String::new(),
        }
    }

    #[test]
    fn replace_creates_missing_pages_and_add_inserts_before() {
        let pages = edited_pages(Vec::new(), &replace(2, "trois")).unwrap();
        assert_eq!(texts(&pages), ["", "", "trois"]);
        let pages = edited_pages(
            pages,
            &BookEditAction::AddPage {
                page: 0,
                text: "zéro".into(),
                photo: String::new(),
            },
        )
        .unwrap();
        assert_eq!(texts(&pages), ["zéro", "", "", "trois"]);
        // Ajout avant une page absente : refusé, comme PMMP.
        assert!(edited_pages(
            Vec::new(),
            &BookEditAction::AddPage {
                page: 0,
                text: String::new(),
                photo: String::new()
            }
        )
        .is_none());
    }

    #[test]
    fn delete_swap_and_soft_limit() {
        let pages = edited_pages(Vec::new(), &replace(1, "b")).unwrap();
        let pages = edited_pages(pages, &BookEditAction::SwapPages { page: 0, other: 1 }).unwrap();
        assert_eq!(texts(&pages), ["b", ""]);
        let pages = edited_pages(pages, &BookEditAction::DeletePage { page: 1 }).unwrap();
        assert_eq!(texts(&pages), ["b"]);
        assert!(edited_pages(pages, &replace(0, &"x".repeat(513))).is_none());
    }

    #[test]
    fn clean_keeps_format_codes_and_drops_escapes() {
        assert_eq!(clean("§aun\u{E001} \x1b[31mdeux\x1b"), "§aun deux");
    }
}
