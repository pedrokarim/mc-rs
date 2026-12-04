//! Faces et directions, port de `pocketmine\math\Facing` et `Axis` (mêmes valeurs numériques que les faces du
//! protocole : 0 bas, 1 haut, 2 nord, 3 sud, 4 ouest, 5 est).

/// Axe (PMMP `Axis` : Y = 0, Z = 1, X = 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Axis {
    Y,
    Z,
    X,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Facing {
    Down = 0,
    Up = 1,
    North = 2,
    South = 3,
    West = 4,
    East = 5,
}

impl Facing {
    /// PMMP `Facing::ALL`.
    pub const ALL: [Facing; 6] = [
        Facing::Down,
        Facing::Up,
        Facing::North,
        Facing::South,
        Facing::West,
        Facing::East,
    ];
    /// PMMP `Facing::HORIZONTAL`.
    pub const HORIZONTAL: [Facing; 4] = [Facing::North, Facing::South, Facing::West, Facing::East];

    /// Face d'un numéro du protocole ; `None` hors de 0..=5.
    pub fn from_index(index: i32) -> Option<Facing> {
        Self::ALL.get(usize::try_from(index).ok()?).copied()
    }

    pub fn index(self) -> u8 {
        self as u8
    }

    pub fn axis(self) -> Axis {
        match self {
            Facing::Down | Facing::Up => Axis::Y,
            Facing::North | Facing::South => Axis::Z,
            Facing::West | Facing::East => Axis::X,
        }
    }

    pub fn is_positive(self) -> bool {
        matches!(self, Facing::Up | Facing::South | Facing::East)
    }

    pub fn opposite(self) -> Facing {
        Self::ALL[(self as usize) ^ 1]
    }

    pub fn offset(self) -> [i32; 3] {
        match self {
            Facing::Down => [0, -1, 0],
            Facing::Up => [0, 1, 0],
            Facing::North => [0, 0, -1],
            Facing::South => [0, 0, 1],
            Facing::West => [-1, 0, 0],
            Facing::East => [1, 0, 0],
        }
    }

    /// Position voisine dans cette direction.
    pub fn side(self, pos: [i32; 3]) -> [i32; 3] {
        let d = self.offset();
        [pos[0] + d[0], pos[1] + d[1], pos[2] + d[2]]
    }

    /// PMMP `Facing::rotateY` : quart de tour autour de Y, vu d'en haut (nord → est → sud → ouest en sens horaire).
    /// Sans effet sur haut et bas.
    pub fn rotate_y(self, clockwise: bool) -> Facing {
        let rotated = match self {
            Facing::North => Facing::East,
            Facing::East => Facing::South,
            Facing::South => Facing::West,
            Facing::West => Facing::North,
            vertical => return vertical,
        };
        if clockwise {
            rotated
        } else {
            rotated.opposite()
        }
    }

    pub fn is_horizontal(self) -> bool {
        self.axis() != Axis::Y
    }

    /// Valeur `minecraft:cardinal_direction` (PMMP `ValueMappings::cardinalDirection`).
    pub fn cardinal_name(self) -> Option<&'static str> {
        match self {
            Facing::North => Some("north"),
            Facing::South => Some("south"),
            Facing::West => Some("west"),
            Facing::East => Some("east"),
            _ => None,
        }
    }

    pub fn from_cardinal_name(name: &str) -> Option<Facing> {
        match name {
            "north" => Some(Facing::North),
            "south" => Some(Facing::South),
            "west" => Some(Facing::West),
            "east" => Some(Facing::East),
            _ => None,
        }
    }
}

/// PMMP `Entity::getHorizontalFacing` : direction horizontale du regard, d'après le lacet en degrés.
pub fn horizontal_facing_from_yaw(yaw: f32) -> Facing {
    let mut angle = (yaw as f64) % 360.0;
    if angle < 0.0 {
        angle += 360.0;
    }
    if !(45.0..315.0).contains(&angle) {
        Facing::South
    } else if angle < 135.0 {
        Facing::West
    } else if angle < 225.0 {
        Facing::North
    } else {
        Facing::East
    }
}

/// Valeur `direction` des blocs « SWNE » (PMMP `horizontalFacingSWNE` : sud 0, ouest 1, nord 2, est 3).
pub fn swne_value(face: Facing) -> Option<i32> {
    match face {
        Facing::South => Some(0),
        Facing::West => Some(1),
        Facing::North => Some(2),
        Facing::East => Some(3),
        _ => None,
    }
}

pub fn from_swne_value(value: i32) -> Option<Facing> {
    match value {
        0 => Some(Facing::South),
        1 => Some(Facing::West),
        2 => Some(Facing::North),
        3 => Some(Facing::East),
        _ => None,
    }
}

/// Valeur `direction`/`weirdo_direction` « 5 moins » (PMMP `horizontalFacing5Minus` : est 0, ouest 1, sud 2,
/// nord 3), utilisée par les trappes et les escaliers.
pub fn five_minus_value(face: Facing) -> Option<i32> {
    match face {
        Facing::East => Some(0),
        Facing::West => Some(1),
        Facing::South => Some(2),
        Facing::North => Some(3),
        _ => None,
    }
}

pub fn from_five_minus_value(value: i32) -> Option<Facing> {
    match value {
        0 => Some(Facing::East),
        1 => Some(Facing::West),
        2 => Some(Facing::South),
        3 => Some(Facing::North),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opposite_and_rotation_follow_pmmp() {
        assert_eq!(Facing::North.opposite(), Facing::South);
        assert_eq!(Facing::Down.opposite(), Facing::Up);
        assert_eq!(Facing::West.opposite(), Facing::East);
        assert_eq!(Facing::North.rotate_y(true), Facing::East);
        assert_eq!(Facing::North.rotate_y(false), Facing::West);
        assert_eq!(Facing::East.rotate_y(true), Facing::South);
        assert_eq!(Facing::South.rotate_y(false), Facing::East);
    }

    #[test]
    fn yaw_maps_to_horizontal_facing() {
        // Bedrock : lacet 0 = regard vers le sud (+Z), 90 = ouest, 180 = nord, 270 (ou -90) = est.
        assert_eq!(horizontal_facing_from_yaw(0.0), Facing::South);
        assert_eq!(horizontal_facing_from_yaw(90.0), Facing::West);
        assert_eq!(horizontal_facing_from_yaw(180.0), Facing::North);
        assert_eq!(horizontal_facing_from_yaw(-90.0), Facing::East);
        assert_eq!(horizontal_facing_from_yaw(-170.0), Facing::North);
        assert_eq!(horizontal_facing_from_yaw(350.0), Facing::South);
    }
}
