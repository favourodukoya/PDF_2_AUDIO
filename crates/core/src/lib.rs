//! Turns document bytes into clean, speakable chapters and sentences.
//!
//! This crate knows nothing about browsers, so it can be tested and fuzzed natively.

/// Version of the core, shown in the app so bug reports can name an exact build.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_semver() {
        assert_eq!(VERSION.split('.').count(), 3);
    }
}
