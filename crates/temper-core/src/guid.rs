/// Characters Anki uses for its base91 note GUIDs.
const BASE91: &[u8] =
    b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789!#$%&()*+,-./:;<=>?@[]^_`{|}~";

/// A new random GUID in Anki's format: a random 64-bit number in base91.
pub fn new_guid() -> String {
    let mut n = fastrand::u64(1..);
    let mut out = Vec::with_capacity(10);
    while n > 0 {
        out.push(BASE91[(n % 91) as usize]);
        n /= 91;
    }
    out.reverse();
    String::from_utf8(out).expect("base91 alphabet is ASCII")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guids_are_short_ascii_and_distinct() {
        let a = new_guid();
        let b = new_guid();
        assert!(a.len() <= 10 && a.is_ascii());
        assert_ne!(a, b);
    }
}
