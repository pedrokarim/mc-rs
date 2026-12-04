//! Intervalles d'entiers des commandes Bedrock : `5`, `1..5`, `..5`, `3..`, précédés ou non de `!`
//! (négation). Servent à `scores={…}`, `hasitem={quantity=…, slot=…}`, `execute if score … matches`.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IntRange {
    pub min: Option<i32>,
    pub max: Option<i32>,
    pub inverted: bool,
}

impl IntRange {
    pub fn exact(value: i32) -> Self {
        Self {
            min: Some(value),
            max: Some(value),
            inverted: false,
        }
    }

    pub fn at_least(value: i32) -> Self {
        Self {
            min: Some(value),
            max: None,
            inverted: false,
        }
    }

    /// Lit un intervalle ; `None` si le texte n'en est pas un.
    pub fn parse(text: &str) -> Option<Self> {
        let (inverted, body) = match text.strip_prefix('!') {
            Some(rest) => (true, rest),
            None => (false, text),
        };
        if body.is_empty() {
            return None;
        }
        let (min, max) = match body.split_once("..") {
            Some((lo, hi)) => {
                if lo.is_empty() && hi.is_empty() {
                    return None;
                }
                let lo = if lo.is_empty() {
                    None
                } else {
                    Some(lo.parse::<i32>().ok()?)
                };
                let hi = if hi.is_empty() {
                    None
                } else {
                    Some(hi.parse::<i32>().ok()?)
                };
                (lo, hi)
            }
            None => {
                let v = body.parse::<i32>().ok()?;
                (Some(v), Some(v))
            }
        };
        Some(Self { min, max, inverted })
    }

    pub fn contains(&self, value: i32) -> bool {
        let inside =
            self.min.is_none_or(|min| value >= min) && self.max.is_none_or(|max| value <= max);
        inside != self.inverted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_forms() {
        assert_eq!(IntRange::parse("5"), Some(IntRange::exact(5)));
        assert_eq!(IntRange::parse("3.."), Some(IntRange::at_least(3)));
        let r = IntRange::parse("..5").unwrap();
        assert!(r.contains(-100) && r.contains(5) && !r.contains(6));
        let r = IntRange::parse("!1..3").unwrap();
        assert!(r.contains(0) && !r.contains(2) && r.contains(4));
        assert_eq!(IntRange::parse(".."), None);
        assert_eq!(IntRange::parse("a..b"), None);
        assert_eq!(IntRange::parse("!"), None);
    }
}
