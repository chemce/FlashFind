//! Centralized branding configuration for the application.
//!
//! To customize the identity of the application:
//! 1. Edit the name, identifier, or taglines below (and/or replace
//!    `assets/logo.svg` and `assets/logo-small.svg`, or point `LOGO_SVG` /
//!    `LOGO_SMALL_SVG` directly here).
//! 2. Regenerate all platform icons:
//!    `cargo run -p flashfind --example make_icons`
//! 3. Rebuild the release binary:
//!    `cargo build --release -p flashfind`

/// Public display name shown in window titles, tray icon, and installers.
pub const APP_NAME: &str = "FlashFind";

/// Lowercase desktop / IPC / Windows internal identifier.
pub const APP_ID: &str = "flashfind";

/// Short tagline shown in CLI help and descriptions.
#[allow(dead_code)]
pub const APP_TAGLINE_EN: &str = "find files by name and by content, instantly.";

#[allow(dead_code)]
pub const APP_TAGLINE_FR: &str = "retrouvez vos fichiers par nom et par contenu, instantanément.";

/// Primary 1024x1024 SVG artwork used for icons >= 48 px.
#[allow(dead_code)]
pub const LOGO_SVG: &str = include_str!("../../../assets/logo.svg");

/// Simplified 1024x1024 SVG artwork used for small icons (<= 40 px).
#[allow(dead_code)]
pub const LOGO_SMALL_SVG: &str = include_str!("../../../assets/logo-small.svg");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branding_constants_are_valid() {
        assert!(!APP_NAME.trim().is_empty());
        assert!(!APP_ID.trim().is_empty());
        assert!(LOGO_SVG.contains("<svg"));
        assert!(LOGO_SMALL_SVG.contains("<svg"));
    }
}
