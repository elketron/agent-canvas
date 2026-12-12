//! Validated hex/CSS color parser turning node/annotation colors into [`egui::Color32`].

use egui::Color32;

/// A validated `#rrggbb` color with Noema accent fallback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HexColor(Color32);

impl HexColor {
    /// Default accent fallback (`#8a82cc`).
    pub const FALLBACK: Color32 = Color32::from_rgb(0x8a, 0x82, 0xcc);

    /// Parse `#rrggbb`, `#rgb`, or common named annotation colors, falling back to `default`.
    #[must_use]
    pub fn parse_or(raw: Option<&str>, default: Color32) -> Self {
        let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
            return Self(default);
        };
        if let Some(hex) = s.strip_prefix('#') {
            if hex.len() == 6
                && let (Ok(r), Ok(g), Ok(b)) = (
                    u8::from_str_radix(&hex[0..2], 16),
                    u8::from_str_radix(&hex[2..4], 16),
                    u8::from_str_radix(&hex[4..6], 16),
                )
            {
                return Self(Color32::from_rgb(r, g, b));
            }
            if hex.len() == 3
                && let (Ok(r), Ok(g), Ok(b)) = (
                    u8::from_str_radix(&hex[0..1], 16),
                    u8::from_str_radix(&hex[1..2], 16),
                    u8::from_str_radix(&hex[2..3], 16),
                )
            {
                return Self(Color32::from_rgb(r * 17, g * 17, b * 17));
            }
        }
        let named = match s.to_ascii_lowercase().as_str() {
            "red" => Some(Color32::from_rgb(0xe0, 0x5a, 0x5a)),
            "amber" | "yellow" | "orange" => Some(Color32::from_rgb(0xd4, 0xa8, 0x43)),
            "blue" => Some(Color32::from_rgb(0x7a, 0xb4, 0xe8)),
            "green" => Some(Color32::from_rgb(0x4c, 0xaf, 0x82)),
            "purple" | "violet" => Some(Self::FALLBACK),
            _ => None,
        };
        Self(named.unwrap_or(default))
    }

    /// Inner `egui::Color32`.
    #[must_use]
    pub const fn color(self) -> Color32 {
        self.0
    }

    /// Format back as lowercase `#rrggbb`.
    #[must_use]
    pub fn to_hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0.r(), self.0.g(), self.0.b())
    }
}

#[cfg(test)]
mod tests {
    use egui::Color32;

    use super::HexColor;

    #[test]
    fn parses_hex_and_named_colors() {
        assert_eq!(
            HexColor::parse_or(Some("#4caf82"), HexColor::FALLBACK).color(),
            Color32::from_rgb(0x4c, 0xaf, 0x82)
        );
        assert_eq!(
            HexColor::parse_or(Some("#f0a"), HexColor::FALLBACK).color(),
            Color32::from_rgb(0xff, 0x00, 0xaa)
        );
        assert_eq!(
            HexColor::parse_or(Some("garbage"), HexColor::FALLBACK).color(),
            HexColor::FALLBACK
        );
    }
}
