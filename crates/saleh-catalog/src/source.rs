//! Media sources of catalog entries.

/// Fill `{surah}` or `{surah:0N}` in a file pattern, e.g. `{surah:03}.mp3` to `001.mp3`.
pub fn fill_pattern(pattern: &str, surah: u8) -> Option<String> {
    let mut out = String::new();
    let mut rest = pattern;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let end = rest[start..].find('}')? + start;
        let width = match &rest[start + 1..end] {
            "surah" => 0,
            spec => {
                let digits = spec.strip_prefix("surah:0")?;
                let width: usize = digits.parse().ok()?;
                if !(1..=3).contains(&width) {
                    return None;
                }
                width
            }
        };
        out.push_str(&format!("{surah:0width$}"));
        rest = &rest[end + 1..];
    }
    if rest.contains('}') {
        return None;
    }
    out.push_str(rest);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_surah_patterns() {
        assert_eq!(fill_pattern("{surah:03}.mp3", 1).unwrap(), "001.mp3");
        assert_eq!(fill_pattern("s{surah}/a.mp3", 114).unwrap(), "s114/a.mp3");
        assert!(fill_pattern("{reciter}.mp3", 1).is_none());
        assert!(fill_pattern("{surah:09}.mp3", 1).is_none());
    }
}
