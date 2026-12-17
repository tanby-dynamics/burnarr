//! Natural ordering of paths, as Windows Explorer sorts names: runs of digits
//! compare by value ("2 - x" before "10 - y"), other text ignores case.

use std::cmp::Ordering;
use std::iter::Peekable;
use std::path::Path;
use std::str::Chars;

/// Compares two paths in natural order.
pub fn cmp_paths(a: &Path, b: &Path) -> Ordering {
    let a = a.to_string_lossy();
    let b = b.to_string_lossy();
    cmp_str(&a, &b).then_with(|| a.cmp(&b))
}

fn cmp_str(a: &str, b: &str) -> Ordering {
    let mut a = a.chars().peekable();
    let mut b = b.chars().peekable();
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let order = cmp_numbers(&digits(&mut a), &digits(&mut b));
                if order != Ordering::Equal {
                    return order;
                }
            }
            (Some(x), Some(y)) => {
                let order = fold(x).cmp(&fold(y));
                if order != Ordering::Equal {
                    return order;
                }
                a.next();
                b.next();
            }
        }
    }
}

fn digits(chars: &mut Peekable<Chars>) -> String {
    let mut run = String::new();
    while let Some(c) = chars.next_if(char::is_ascii_digit) {
        run.push(c);
    }
    run
}

/// Compares runs of ASCII digits by value, without overflowing on long runs.
fn cmp_numbers(a: &str, b: &str) -> Ordering {
    let a = a.trim_start_matches('0');
    let b = b.trim_start_matches('0');
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

/// Treats both path separators alike and ignores case.
fn fold(c: char) -> char {
    match c {
        '\\' => '/',
        c => c.to_lowercase().next().unwrap_or(c),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmp(a: &str, b: &str) -> Ordering {
        cmp_paths(Path::new(a), Path::new(b))
    }

    #[test]
    fn numbers_compare_by_value() {
        assert_eq!(cmp("2 - x", "10 - y"), Ordering::Less);
        assert_eq!(cmp("track 007", "track 10"), Ordering::Less);
        assert_eq!(
            cmp("99999999999999999999999 a", "100000000000000000000000 a"),
            Ordering::Less
        );
    }

    #[test]
    fn text_ignores_case() {
        assert_eq!(cmp("b.flac", "C.flac"), Ordering::Less);
        assert_eq!(cmp("B.flac", "c.flac"), Ordering::Less);
    }

    #[test]
    fn folders_sort_before_their_contents_by_name() {
        assert_eq!(cmp("D:/Mix/A/9.flac", "D:/Mix/B/1.flac"), Ordering::Less);
        assert_eq!(cmp("D:/Mix 2/1.flac", "D:/Mix 10/1.flac"), Ordering::Less);
    }
}
