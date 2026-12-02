//! `NaturalComparer` (by Justin Jones) port.
//!
//! Splits strings on `(-?[0-9]+)`, drops spaces, compares numeric parts as
//! integers and other parts as strings (culture comparison approximated by
//! ordinal comparison — see the crate README note on collation).

/// `Regex.Split(x.Replace(" ", ""), "(-?[0-9]+)")`
fn parts(text: &str) -> Vec<String> {
    let compact: String = text.chars().filter(|c| *c != ' ').collect();
    let mut out = Vec::new();
    let bytes = compact.as_bytes();
    let mut index = 0;
    let mut literal_start = 0;

    while index < bytes.len() {
        // A numeric part is an optional '-' followed by at least one digit.
        let negative = bytes[index] == b'-';
        let digits_start = if negative { index + 1 } else { index };
        if digits_start < bytes.len() && bytes[digits_start].is_ascii_digit() {
            let mut end = digits_start;
            while end < bytes.len() && bytes[end].is_ascii_digit() {
                end += 1;
            }
            out.push(compact[literal_start..index].to_string());
            out.push(compact[index..end].to_string());
            index = end;
            literal_start = end;
        } else {
            index += 1;
        }
    }
    out.push(compact[literal_start..].to_string());
    out
}

fn part_compare(left: &str, right: &str) -> std::cmp::Ordering {
    match (left.parse::<i32>(), right.parse::<i32>()) {
        (Ok(a), Ok(b)) => a.cmp(&b),
        _ => left.cmp(right),
    }
}

/// `NaturalComparer.Compare(x, y)`
pub fn natural_compare(x: &str, y: &str) -> std::cmp::Ordering {
    if x == y {
        return std::cmp::Ordering::Equal;
    }
    let x1 = parts(x);
    let y1 = parts(y);
    let common = x1.len().min(y1.len());
    for index in 0..common {
        if x1[index] != y1[index] {
            return part_compare(&x1[index], &y1[index]);
        }
    }
    y1.len().cmp(&x1.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cmp::Ordering;

    #[test]
    fn numbers_sort_numerically() {
        assert_eq!(natural_compare("Chunk 10", "Chunk 9"), Ordering::Greater);
        assert_eq!(natural_compare("Chunk 9", "Chunk 10"), Ordering::Less);
        assert_eq!(natural_compare("a1", "a01"), Ordering::Equal);
    }

    #[test]
    fn negative_numbers() {
        assert_eq!(natural_compare("x-2", "x-10"), Ordering::Greater);
        assert_eq!(natural_compare("x-10", "x-2"), Ordering::Less);
    }

    #[test]
    fn spaces_are_ignored() {
        assert_eq!(natural_compare("a b", "ab"), Ordering::Equal);
    }

    #[test]
    fn prefix_ordering() {
        assert_eq!(natural_compare("abc", "abcdef"), Ordering::Less);
        assert_eq!(natural_compare("abcdef", "abc"), Ordering::Greater);
    }
}
