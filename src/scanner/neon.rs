use std::arch::aarch64::*;

/// Returns the first byte index that is `"`, `\` or a control byte (< 0x20),
/// or `input.len()` if there is none.
///
/// NEON is part of the AArch64 baseline, so no runtime check is required.
/// All loads are unaligned and strictly stay within `input`.
pub(crate) fn find_string_special_impl(input: &[u8]) -> usize {
    let len = input.len();
    let mut i = 0;
    unsafe {
        let quote = vdupq_n_u8(b'"');
        let backslash = vdupq_n_u8(b'\\');
        let control_limit = vdupq_n_u8(0x20);
        while i + 16 <= len {
            let chunk = vld1q_u8(input.as_ptr().add(i));
            let mask = vorrq_u8(
                vorrq_u8(vceqq_u8(chunk, quote), vceqq_u8(chunk, backslash)),
                vcltq_u8(chunk, control_limit),
            );
            if vmaxvq_u8(mask) != 0 {
                for j in 0..16 {
                    let b = *input.get_unchecked(i + j);
                    if b == b'"' || b == b'\\' || b < 0x20 {
                        return i + j;
                    }
                }
            }
            i += 16;
        }
    }
    while i < len {
        let b = input[i];
        if b == b'"' || b == b'\\' || b < 0x20 {
            return i;
        }
        i += 1;
    }
    len
}
