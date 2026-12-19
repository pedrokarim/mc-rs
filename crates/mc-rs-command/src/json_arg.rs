//! JSON arguments of a command line (`/tellraw`, the item components of `/give` and `/replaceitem`), read as BDS
//! 1.26.70.3 reads them (suite `commandes-give`). A first pass over the tokens finds the syntax error BDS reports:
//! a key followed by `:`, an object or array left open at the end of the line, a top-level array of objects; the
//! values themselves are not checked there (`{"a":}` passes). Then the text must be valid JSON, or the line is
//! refused with `commands.generic.json.invalid`.

use crate::parse::Fail;
use crate::selector::SelectorError;

/// Reads the JSON argument at `pos`, up to its closing bracket. `arrays`: whether the top level may be an array
/// (`/tellraw`); the item components only take an object.
pub(crate) fn read(text: &str, pos: usize, arrays: bool) -> Result<(String, usize), Fail> {
    let b = text.as_bytes();
    let scanned = match b.get(pos) {
        Some(b'{') => object(b, pos),
        Some(b'[') if arrays => top_array(b, pos),
        _ => Err(pos),
    };
    let end = scanned.map_err(|at| Fail::At {
        pos: at,
        len: Some(token_len(b, at)),
    })?;
    let json = &text[pos..end];
    if let Err(error) = serde_json::from_str::<serde_json::Value>(json) {
        // shortcut: the message is serde_json's, BDS sends JsonCpp's ("* Line 1, Column 6\n  Syntax error: …");
        // to redo if a player or a tool reads that text.
        let error = SelectorError::new("commands.generic.json.invalid", vec![error.to_string()]);
        return Err(Fail::Semantic(error));
    }
    Ok((json.to_string(), end))
}

fn ws(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && crate::parse::is_space(b[i]) {
        i += 1;
    }
    i
}

fn is_punct(c: u8) -> bool {
    matches!(c, b'{' | b'}' | b'[' | b']' | b':' | b',' | b'"')
}

/// End of the token at `i`: a quoted string or a bare word. `Err` with the error position otherwise.
fn token_end(b: &[u8], i: usize) -> Result<usize, usize> {
    match b.get(i) {
        None => Err(b.len()),
        Some(b'"') => {
            let mut j = i + 1;
            while j < b.len() {
                match b[j] {
                    b'\\' => j += 2,
                    b'"' => return Ok(j + 1),
                    _ => j += 1,
                }
            }
            Err(b.len())
        }
        Some(&c) if is_punct(c) => Err(i),
        Some(_) => {
            let mut j = i;
            while j < b.len() && !is_punct(b[j]) && !crate::parse::is_space(b[j]) {
                j += 1;
            }
            Ok(j)
        }
    }
}

/// Length of the token BDS names in a syntax error at `i`: a bracket or a separator alone, a string, a word, or
/// nothing at the end of the line.
fn token_len(b: &[u8], i: usize) -> usize {
    match b.get(i) {
        None => 0,
        Some(&c) if is_punct(c) && c != b'"' => 1,
        Some(_) => token_end(b, i).unwrap_or(b.len()).min(b.len()) - i,
    }
}

fn object(b: &[u8], i: usize) -> Result<usize, usize> {
    let mut i = ws(b, i + 1);
    if b.get(i) == Some(&b'}') {
        return Ok(i + 1);
    }
    loop {
        i = ws(b, token_end(b, i)?);
        if b.get(i) != Some(&b':') {
            return Err(i);
        }
        i = ws(b, value(b, i + 1)?);
        match b.get(i) {
            Some(b',') => i = ws(b, i + 1),
            Some(b'}') => return Ok(i + 1),
            _ => return Err(i),
        }
    }
}

fn value(b: &[u8], i: usize) -> Result<usize, usize> {
    let i = ws(b, i);
    match b.get(i) {
        None | Some(b':') => Err(i),
        Some(b'{') => object(b, i),
        Some(b'[') => array(b, i),
        Some(b'}' | b',' | b']') => Ok(i),
        Some(_) => token_end(b, i),
    }
}

fn array(b: &[u8], i: usize) -> Result<usize, usize> {
    let mut i = ws(b, i + 1);
    if b.get(i) == Some(&b']') {
        return Ok(i + 1);
    }
    loop {
        i = ws(b, value(b, i)?);
        match b.get(i) {
            Some(b',') => i += 1,
            Some(b']') => return Ok(i + 1),
            _ => return Err(i),
        }
    }
}

/// A top-level array takes only objects and arrays: `/tellraw @s []` and `/tellraw @s [1]` are refused at the
/// first element.
fn top_array(b: &[u8], i: usize) -> Result<usize, usize> {
    let mut i = i + 1;
    loop {
        i = ws(b, i);
        i = match b.get(i) {
            Some(b'{') => object(b, i)?,
            Some(b'[') => top_array(b, i)?,
            _ => return Err(i),
        };
        i = ws(b, i);
        match b.get(i) {
            Some(b',') => i += 1,
            Some(b']') => return Ok(i + 1),
            _ => return Err(i),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Error position and token length for `text`, read as the argument at its start.
    fn fail(text: &str, arrays: bool) -> (usize, usize) {
        match read(text, 0, arrays) {
            Err(Fail::At { pos, len }) => (pos, len.unwrap_or(0)),
            other => panic!("{text}: {other:?}"),
        }
    }

    // Expected values: the answers of BDS 1.26.70.3 (suite `commandes-give`, harness `give-1`).
    #[test]
    fn syntax_errors_match_bds() {
        assert_eq!(fail("{", false), (1, 0));
        assert_eq!(fail("{ x", false), (3, 0));
        assert_eq!(fail("{bad json", true), (5, 4));
        assert_eq!(fail("{\"a\" 1}", false), (5, 1));
        assert_eq!(fail("[]", false), (0, 1));
        assert_eq!(fail("[1]", false), (0, 1));
        assert_eq!(fail("[]", true), (1, 1));
        assert_eq!(fail("[1]", true), (1, 1));
    }

    #[test]
    fn values_are_checked_as_json() {
        assert!(matches!(read("{\"a\":}", 0, false), Err(Fail::Semantic(_))));
        assert_eq!(
            read("{\"rawtext\":[{\"text\":\"a\"}]} x", 0, true).unwrap(),
            ("{\"rawtext\":[{\"text\":\"a\"}]}".to_string(), 26)
        );
        let blocks = "{\"minecraft:can_destroy\":{\"blocks\":[\"stone\"]}}";
        assert_eq!(read(blocks, 0, false).unwrap().1, blocks.len());
    }
}
