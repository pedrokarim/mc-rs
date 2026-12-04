//! Coordonnées des commandes : absolues (`12`), relatives à la position d'exécution (`~`, `~-3`) ou
//! locales, dans le repère de la rotation d'exécution (`^gauche ^haut ^avant`).
//!
//! Le repère local suit celui de Minecraft (`LocalCoordinates` de Java, identique dans Bedrock) : lacet 0
//! vers +Z, 90 vers −X ; tangage positif vers le bas.

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CoordKind {
    Absolute,
    Relative,
    Local,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Coord {
    pub kind: CoordKind,
    pub value: f64,
    /// Valeur absolue écrite sans partie décimale (`12` et non `12.0`) : un joueur téléporté en
    /// `12` arrive au centre du bloc, comme dans le jeu.
    pub integer: bool,
}

impl Coord {
    /// Lit une coordonnée isolée (`~`, `~-1.5`, `^2`, `-7`, `3.25`).
    pub fn parse(token: &str) -> Option<Self> {
        let (kind, rest) = if let Some(rest) = token.strip_prefix('~') {
            (CoordKind::Relative, rest)
        } else if let Some(rest) = token.strip_prefix('^') {
            (CoordKind::Local, rest)
        } else {
            (CoordKind::Absolute, token)
        };
        if rest.is_empty() {
            return match kind {
                CoordKind::Absolute => None,
                _ => Some(Self {
                    kind,
                    value: 0.0,
                    integer: false,
                }),
            };
        }
        if !rest
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'-' | b'+' | b'.'))
        {
            return None;
        }
        let value = rest.parse::<f64>().ok()?;
        if !value.is_finite() {
            return None;
        }
        Some(Self {
            kind,
            value,
            integer: !rest.contains('.'),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CoordTriplet {
    pub x: Coord,
    pub y: Coord,
    pub z: Coord,
}

impl CoordTriplet {
    pub fn is_local(&self) -> bool {
        self.x.kind == CoordKind::Local
    }

    pub fn has_relative(&self) -> bool {
        [self.x, self.y, self.z]
            .iter()
            .any(|c| c.kind != CoordKind::Absolute)
    }

    /// Position résolue à partir de l'origine et de la rotation `[lacet, tangage]` (degrés).
    pub fn resolve(&self, origin: [f64; 3], rotation: [f32; 2]) -> [f64; 3] {
        if self.is_local() {
            return local_to_world(origin, rotation, [self.x.value, self.y.value, self.z.value]);
        }
        let axis = |c: Coord, o: f64| match c.kind {
            CoordKind::Absolute => c.value,
            _ => o + c.value,
        };
        [
            axis(self.x, origin[0]),
            axis(self.y, origin[1]),
            axis(self.z, origin[2]),
        ]
    }

    /// Comme [`Self::resolve`], mais une valeur absolue entière de `x` et `z` vise le centre du
    /// bloc (`12` → `12.5`). Règle des positions flottantes des commandes (`/tp`, `/summon`).
    pub fn resolve_centered(&self, origin: [f64; 3], rotation: [f32; 2]) -> [f64; 3] {
        let mut pos = self.resolve(origin, rotation);
        if self.x.kind == CoordKind::Absolute && self.x.integer {
            pos[0] += 0.5;
        }
        if self.z.kind == CoordKind::Absolute && self.z.integer {
            pos[2] += 0.5;
        }
        pos
    }

    /// Position de bloc (arrondie vers le bas).
    pub fn resolve_block(&self, origin: [f64; 3], rotation: [f32; 2]) -> [i32; 3] {
        let p = self.resolve(origin, rotation);
        [
            p[0].floor() as i32,
            p[1].floor() as i32,
            p[2].floor() as i32,
        ]
    }
}

/// Conversion `^gauche ^haut ^avant` → monde (Java `LocalCoordinates#getPosition`).
pub fn local_to_world(origin: [f64; 3], rotation: [f32; 2], local: [f64; 3]) -> [f64; 3] {
    let yaw = rotation[0] as f64;
    let pitch = rotation[1] as f64;
    let rad = std::f64::consts::PI / 180.0;
    let f = ((yaw + 90.0) * rad).cos();
    let f1 = ((yaw + 90.0) * rad).sin();
    let f2 = (-pitch * rad).cos();
    let f3 = (-pitch * rad).sin();
    let f4 = ((-pitch + 90.0) * rad).cos();
    let f5 = ((-pitch + 90.0) * rad).sin();
    let forward = [f * f2, f3, f1 * f2];
    let up = [f * f4, f5, f1 * f4];
    // left = -(forward × up)
    let cross = [
        forward[1] * up[2] - forward[2] * up[1],
        forward[2] * up[0] - forward[0] * up[2],
        forward[0] * up[1] - forward[1] * up[0],
    ];
    let left = [-cross[0], -cross[1], -cross[2]];
    let [lx, ly, lz] = local;
    [
        origin[0] + forward[0] * lz + up[0] * ly + left[0] * lx,
        origin[1] + forward[1] * lz + up[1] * ly + left[1] * lx,
        origin[2] + forward[2] * lz + up[2] * ly + left[2] * lx,
    ]
}

/// Rotation `[lacet, tangage]` qui regarde `to` depuis `from` (`facing`).
pub fn rotation_towards(from: [f64; 3], to: [f64; 3]) -> [f32; 2] {
    let dx = to[0] - from[0];
    let dy = to[1] - from[1];
    let dz = to[2] - from[2];
    let horizontal = (dx * dx + dz * dz).sqrt();
    let yaw = (-dx).atan2(dz).to_degrees();
    let pitch = -(dy.atan2(horizontal).to_degrees());
    [yaw as f32, pitch as f32]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f64; 3], b: [f64; 3]) -> bool {
        a.iter().zip(b.iter()).all(|(x, y)| (x - y).abs() < 1e-6)
    }

    #[test]
    fn parses_coordinates() {
        assert_eq!(Coord::parse("~").unwrap().kind, CoordKind::Relative);
        assert_eq!(Coord::parse("~-2").unwrap().value, -2.0);
        assert_eq!(Coord::parse("^1.5").unwrap().kind, CoordKind::Local);
        assert!(Coord::parse("12").unwrap().integer);
        assert!(!Coord::parse("12.0").unwrap().integer);
        assert!(Coord::parse("abc").is_none());
        assert!(Coord::parse("").is_none());
        assert!(Coord::parse("~x").is_none());
    }

    #[test]
    fn local_forward_follows_yaw() {
        // Lacet 0 : avant = +Z ; lacet 90 : avant = −X ; gauche à lacet 0 = +X.
        assert!(close(
            local_to_world([0.0; 3], [0.0, 0.0], [0.0, 0.0, 1.0]),
            [0.0, 0.0, 1.0]
        ));
        assert!(close(
            local_to_world([0.0; 3], [90.0, 0.0], [0.0, 0.0, 1.0]),
            [-1.0, 0.0, 0.0]
        ));
        assert!(close(
            local_to_world([0.0; 3], [0.0, 0.0], [1.0, 0.0, 0.0]),
            [1.0, 0.0, 0.0]
        ));
        // Tangage 90 : regarde vers le bas.
        assert!(close(
            local_to_world([0.0; 3], [0.0, 90.0], [0.0, 0.0, 1.0]),
            [0.0, -1.0, 0.0]
        ));
    }

    #[test]
    fn centered_resolution() {
        let t = CoordTriplet {
            x: Coord::parse("3").unwrap(),
            y: Coord::parse("64").unwrap(),
            z: Coord::parse("~1").unwrap(),
        };
        assert!(close(
            t.resolve_centered([10.0, 0.0, 10.0], [0.0, 0.0]),
            [3.5, 64.0, 11.0]
        ));
    }

    #[test]
    fn rotation_towards_matches_local_forward() {
        let rot = rotation_towards([0.0, 0.0, 0.0], [-5.0, 0.0, 0.0]);
        assert!((rot[0] - 90.0).abs() < 1e-4);
        let rot = rotation_towards([0.0, 0.0, 0.0], [0.0, -5.0, 0.0]);
        assert!((rot[1] - 90.0).abs() < 1e-4);
    }
}
