//! Numbers of a command line, read as BDS 1.26.70.3 reads them.

use crate::selector::SelectorError;

/// Error for a word that is not an `i32`: an integer out of range is refused as such
/// (`commands.generic.num.invalid`), before any other overload is tried (`/time set 2147483648`, suite
/// `commandes-time`); any other word is a syntax error (`None`).
pub(crate) fn int_error(word: &str) -> Option<SelectorError> {
    let digits = word.strip_prefix(['-', '+']).unwrap_or(word);
    let literal = !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit());
    literal.then(|| SelectorError::new("commands.generic.num.invalid", vec![word.to_string()]))
}

/// A word that reads as a number (`1`, `-1`, `1.5`): BDS 1.26.70.3 refuses it as a player name (`/kill 1` is a syntax
/// error, `/kill 1e` looks for a player; suite `commandes-tp`).
pub(crate) fn is_number(word: &str) -> bool {
    let digits = word.strip_prefix(['-', '+']).unwrap_or(word);
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    !digits.is_empty()
        && digits != "."
        && whole.bytes().all(|b| b.is_ascii_digit())
        && fraction.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_not_player_names() {
        assert!(is_number("1") && is_number("-1") && is_number("1.5"));
        assert!(!is_number("1e") && !is_number("1abc") && !is_number("abc1") && !is_number("."));
    }

    #[test]
    fn only_integer_literals_are_out_of_range() {
        assert!(int_error("2147483648").is_some());
        assert!(int_error("-2147483649").is_some());
        assert!(int_error("day").is_none());
        assert!(int_error("1.5").is_none());
        assert!(int_error("-").is_none());
    }
}
