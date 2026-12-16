#[inline]
pub(crate) fn find_string_special(input: &[u8]) -> usize {
    #[cfg(target_arch = "aarch64")]
    {
        super::neon::find_string_special_impl(input)
    }
    #[cfg(target_arch = "x86_64")]
    {
        if std::arch::is_x86_feature_detected!("avx2") {
            // SAFETY: feature presence was checked immediately above.
            return unsafe { super::avx2::find_string_special_impl(input) };
        }
        super::scalar::find_string_special(input)
    }
    #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
    {
        super::scalar::find_string_special(input)
    }
}
