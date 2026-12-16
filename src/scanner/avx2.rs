use std::arch::x86_64::*;

/// Returns the first byte index that is `"`, `\` or a control byte (< 0x20),
/// or `input.len()` if there is none.
///
/// # Safety
/// The caller must ensure AVX2 is available on the current CPU. Unaligned
/// 32-byte loads only read bytes inside `input`.
#[target_feature(enable = "avx2")]
pub(crate) unsafe fn find_string_special_impl(input: &[u8]) -> usize {
    let len = input.len();
    let mut i = 0;
    let quote = _mm256_set1_epi8(b'"' as i8);
    let backslash = _mm256_set1_epi8(b'\\' as i8);
    let control_limit = _mm256_set1_epi8(0x1f);
    let zero = _mm256_setzero_si256();
    while i + 32 <= len {
        let chunk = _mm256_loadu_si256(input.as_ptr().add(i) as *const __m256i);
        let is_quote = _mm256_cmpeq_epi8(chunk, quote);
        let is_backslash = _mm256_cmpeq_epi8(chunk, backslash);
        let is_control = _mm256_cmpeq_epi8(_mm256_subs_epu8(chunk, control_limit), zero);
        let mask_vec = _mm256_or_si256(_mm256_or_si256(is_quote, is_backslash), is_control);
        let mask = _mm256_movemask_epi8(mask_vec) as u32;
        if mask != 0 {
            return i + mask.trailing_zeros() as usize;
        }
        i += 32;
    }
    i + crate::scanner::scalar::find_string_special(&input[i..])
}
