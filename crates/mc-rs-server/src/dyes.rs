//! Dyes — port PMMP `src/block/utils/DyeColor.php`.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DyeColor {
    White = 0,
    Orange = 1,
    Magenta = 2,
    LightBlue = 3,
    Yellow = 4,
    Lime = 5,
    Pink = 6,
    Gray = 7,
    LightGray = 8,
    Cyan = 9,
    Purple = 10,
    Blue = 11,
    Brown = 12,
    Green = 13,
    Red = 14,
    Black = 15,
}

impl DyeColor {
    pub fn identifier(&self) -> &'static str {
        match self {
            Self::White => "white",
            Self::Orange => "orange",
            Self::Magenta => "magenta",
            Self::LightBlue => "light_blue",
            Self::Yellow => "yellow",
            Self::Lime => "lime",
            Self::Pink => "pink",
            Self::Gray => "gray",
            Self::LightGray => "light_gray",
            Self::Cyan => "cyan",
            Self::Purple => "purple",
            Self::Blue => "blue",
            Self::Brown => "brown",
            Self::Green => "green",
            Self::Red => "red",
            Self::Black => "black",
        }
    }

    /// Couleur de la teinture, PMMP `DyeColor::getRgbValue` (rouge 0xB02E26 relevé sur BDS 1.26.70.3 : texte de
    /// panneau teint, suite `panneaux`).
    pub fn rgb(&self) -> (u8, u8, u8) {
        match self {
            Self::White => (0xf0, 0xf0, 0xf0),
            Self::Orange => (0xf9, 0x80, 0x1d),
            Self::Magenta => (0xc7, 0x4e, 0xbd),
            Self::LightBlue => (0x3a, 0xb3, 0xda),
            Self::Yellow => (0xfe, 0xd8, 0x3d),
            Self::Lime => (0x80, 0xc7, 0x1f),
            Self::Pink => (0xf3, 0x8b, 0xaa),
            Self::Gray => (0x47, 0x4f, 0x52),
            Self::LightGray => (0x9d, 0x9d, 0x97),
            Self::Cyan => (0x16, 0x9c, 0x9c),
            Self::Purple => (0x89, 0x32, 0xb8),
            Self::Blue => (0x3c, 0x44, 0xaa),
            Self::Brown => (0x83, 0x54, 0x32),
            Self::Green => (0x5e, 0x7c, 0x16),
            Self::Red => (0xb0, 0x2e, 0x26),
            Self::Black => (0x1d, 0x1d, 0x21),
        }
    }

    /// Teinture d'un objet `minecraft:<couleur>_dye`.
    pub fn from_dye_item(name: &str) -> Option<Self> {
        let color = name.strip_prefix("minecraft:")?.strip_suffix("_dye")?;
        Self::all().into_iter().find(|c| c.identifier() == color)
    }

    pub fn all() -> [Self; 16] {
        [
            Self::White,
            Self::Orange,
            Self::Magenta,
            Self::LightBlue,
            Self::Yellow,
            Self::Lime,
            Self::Pink,
            Self::Gray,
            Self::LightGray,
            Self::Cyan,
            Self::Purple,
            Self::Blue,
            Self::Brown,
            Self::Green,
            Self::Red,
            Self::Black,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_16_dyes() {
        assert_eq!(DyeColor::all().len(), 16);
    }

    #[test]
    fn red_rgb() {
        assert_eq!(DyeColor::Red.rgb(), (0xb0, 0x2e, 0x26));
    }
}
