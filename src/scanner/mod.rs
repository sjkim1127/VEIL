//! Structural scanning primitives.
//!
//! The scalar backend is always available; architecture-specific backends
//! implement the same `find_string_special` contract and are selected at runtime
//! (or at compile time on AArch64, where NEON is part of the baseline).

mod dispatch;

#[cfg(target_arch = "x86_64")]
mod avx2;
#[cfg(target_arch = "aarch64")]
mod neon;

pub(crate) mod scalar;

#[inline]
pub(crate) fn find_string_special(input: &[u8]) -> usize {
    dispatch::find_string_special(input)
}

pub(crate) use scalar::{is_ident_start, scan_identifier, scan_number, scan_string, skip_ws};

#[cfg(test)]
mod tests {
    use super::*;

    fn check(input: &[u8]) {
        let expected = scalar::find_string_special(input);
        assert_eq!(find_string_special(input), expected, "dispatch mismatch");
        #[cfg(target_arch = "aarch64")]
        assert_eq!(
            neon::find_string_special_impl(input),
            expected,
            "neon mismatch"
        );
        #[cfg(target_arch = "x86_64")]
        if std::arch::is_x86_feature_detected!("avx2") {
            // SAFETY: feature presence checked above.
            let avx2 = unsafe { avx2::find_string_special_impl(input) };
            assert_eq!(avx2, expected, "avx2 mismatch");
        }
    }

    #[test]
    fn backends_agree_across_lengths_and_positions() {
        for len in 0..130usize {
            let plain = vec![b'a'; len];
            check(&plain);
            for special in [b'"', b'\\', 0x00, 0x1f] {
                for pos in 0..len {
                    let mut data = plain.clone();
                    data[pos] = special;
                    check(&data);
                }
            }
            let mut spaces = vec![b' '; len];
            if len > 3 {
                spaces[len - 3] = 0x80;
            }
            check(&spaces);
            let _ = &mut spaces;
        }
    }

    #[test]
    fn special_bytes_are_found() {
        assert_eq!(find_string_special(b"hello world"), 11);
        assert_eq!(find_string_special(b"hello\"world"), 5);
        assert_eq!(find_string_special(b"hello\\world"), 5);
        assert_eq!(find_string_special(b"hello\nworld"), 5);
        assert_eq!(find_string_special(b"hello world "), 12);
    }
}
