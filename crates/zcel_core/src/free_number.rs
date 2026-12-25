//! Numbers for new things among those a file has.

/// A number none of `used` is, for something new: one more than the
/// greatest, as Excel counts. A file can have the greatest number there
/// is; then it is the first of the longest run of free ones, so that those
/// after it are free as well. Never 0.
pub fn free_number(used: impl IntoIterator<Item = u32>) -> u32 {
    let mut used: Vec<u32> = used.into_iter().collect();
    let most = used.iter().copied().max().unwrap_or(0);
    if most < u32::MAX / 2 {
        return most + 1;
    }
    used.push(0);
    used.sort_unstable();
    let ends = used.iter().skip(1).copied().chain([u32::MAX]);
    let (_, before) = used
        .iter()
        .zip(ends)
        .map(|(a, b)| (b - a, *a))
        .max_by_key(|(size, a)| (*size, std::cmp::Reverse(*a)))
        .unwrap_or_default();
    before.saturating_add(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_free_number_is_past_the_others_while_there_are_any() {
        assert_eq!(free_number([]), 1);
        assert_eq!(free_number([3, 1]), 4);
        assert_eq!(free_number([u32::MAX, 7]), 8);
        assert_eq!(free_number([u32::MAX - 1]), 1);
        assert_eq!(free_number([1 << 31]), 1);
        let most = [u32::MAX, u32::MAX / 2, 9];
        assert!(!most.contains(&free_number(most)));
    }
}
