//! Columns of a player's view.
//!
//! A column that leaves the view is forgotten at once, and sent again as soon as it re-enters: the client may have
//! dropped it, and one kept as sent would never come back. mc-rs kept them up to r + 2 chunks, and the real client
//! was left with a hole one chunk wide that never filled (19/12). PMMP drops a column outside its circle the same
//! way, and BDS 1.26.70.3 as soon as it leaves its square (chunks-vol flights of the bench, 19/12).

use std::collections::HashSet;

// shortcut: circle of radius r, where BDS sends the whole square of half-side r (44 % more columns); with the square,
// vol-30 of `bds-capture load` fell from 18 to 15.5 TPS on 19/12. Send the square once vol-30 holds 20 TPS with it.

/// Whether column `(x, z)` is in the view of radius `r` around chunk `(cx, cz)`.
pub(super) fn in_view((x, z): (i32, i32), cx: i32, cz: i32, r: i32) -> bool {
    (x - cx) * (x - cx) + (z - cz) * (z - cz) <= r * r
}

/// Columns of the view around `(cx, cz)` not sent yet, nearest first.
pub(super) fn columns_to_send(
    cx: i32,
    cz: i32,
    r: i32,
    sent: &HashSet<(i32, i32)>,
) -> Vec<(i32, i32)> {
    let mut columns: Vec<(i32, i32, i32)> = Vec::new();
    for dx in -r..=r {
        for dz in -r..=r {
            let column = (cx + dx, cz + dz);
            if in_view(column, cx, cz, r) && !sent.contains(&column) {
                columns.push((column.0, column.1, dx * dx + dz * dz));
            }
        }
    }
    columns.sort_by_key(|&(_, _, d)| d);
    columns.into_iter().map(|(x, z, _)| (x, z)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The circle of radius r, the nearest column first.
    #[test]
    fn the_view_is_the_circle_nearest_first() {
        let columns = columns_to_send(0, 0, 6, &HashSet::new());
        assert_eq!(columns.len(), 113);
        assert_eq!(columns[0], (0, 0));
        assert!(columns.contains(&(6, 0)) && columns.contains(&(4, 4)));
        assert!(!columns.contains(&(5, 4)));
    }

    /// A column one chunk out of the view is forgotten, then sent again when the player comes back.
    #[test]
    fn a_column_out_of_the_view_is_sent_again() {
        let mut sent: HashSet<(i32, i32)> = columns_to_send(0, 0, 6, &HashSet::new())
            .into_iter()
            .collect();
        sent.retain(|&column| in_view(column, 1, 0, 6));
        assert!(!sent.contains(&(-6, 0)), "seven chunks away: forgotten");
        assert!(sent.contains(&(-5, 0)), "six chunks away: kept");
        let back = columns_to_send(0, 0, 6, &sent);
        assert!(back.contains(&(-6, 0)));
        // Only the columns that had left the view come back.
        assert!(back.iter().all(|&column| !in_view(column, 1, 0, 6)));
    }
}
