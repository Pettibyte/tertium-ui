//! Read shell theme tokens. Renderers decide which platform hooks to use.

use serde::{Deserialize, Serialize};

/// Optional app-wide shell and control theme tokens.
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Theme {
    /// Omission leaves appearance selection to the platform.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<ThemeMode>,
    /// Primary action colors for light appearance.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub light: Option<ThemeColors>,
    /// Primary action colors for dark appearance.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dark: Option<ThemeColors>,
    /// Positive multiplier for text size, where supported.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_scale: Option<f64>,
    /// Control spacing preference, where supported.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub density: Option<ThemeDensity>,
}

/// How the shell selects its appearance.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ThemeMode {
    /// Follow the platform's preference.
    System,
    /// Use light appearance.
    Light,
    /// Use dark appearance.
    Dark,
}

/// Spacing preference for controls.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ThemeDensity {
    /// Use comfortable spacing.
    Comfortable,
    /// Use compact spacing while preserving usable targets.
    Compact,
}

/// Background and text colors for a primary action, expressed as `#RRGGBB`.
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ThemeColors {
    /// Primary action background color.
    pub primary: String,
    /// Primary action text color.
    pub on_primary: String,
}

impl Theme {
    pub(super) fn validate(&self) -> Result<(), String> {
        if self
            .text_scale
            .is_some_and(|scale| scale <= 0.0 || !scale.is_finite())
        {
            return Err("theme.textScale must be a finite positive number".into());
        }
        for (appearance, colors) in [("light", &self.light), ("dark", &self.dark)] {
            if let Some(colors) = colors {
                let background = luminance(&colors.primary)
                    .ok_or_else(|| format!("theme.{appearance}.primary must be a #RRGGBB color"))?;
                let text = luminance(&colors.on_primary).ok_or_else(|| {
                    format!("theme.{appearance}.onPrimary must be a #RRGGBB color")
                })?;
                if (background.max(text) + 0.05) / (background.min(text) + 0.05) < 4.5 {
                    return Err(format!(
                        "theme.{appearance} primary colors must have at least 4.5:1 contrast"
                    ));
                }
            }
        }
        Ok(())
    }
}

fn luminance(rgb: &str) -> Option<f64> {
    let hex = rgb.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    // WCAG relative luminance for opaque sRGB colors.
    let channel = |i| {
        let value = u8::from_str_radix(&hex[i..i + 2], 16).expect("validated hex") as f64 / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    Some(0.2126 * channel(0) + 0.7152 * channel(2) + 0.0722 * channel(4))
}
