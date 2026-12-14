//! Per-user appearance preferences, independent of the monitoring journal.
use serde::{Deserialize, Serialize};
use std::io;
use winreg::{RegKey, enums::HKEY_CURRENT_USER};

const APP_KEY: &str = r"Software\Xach";
const VALUE: &str = "Appearance";

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeMode {
    Light,
    Dark,
    #[default]
    System,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Accent {
    #[default]
    Teal,
    Blue,
    Violet,
    Rose,
    Orange,
}

impl Accent {
    pub const PRESETS: [Self; 5] = [
        Self::Teal,
        Self::Blue,
        Self::Violet,
        Self::Rose,
        Self::Orange,
    ];

    pub fn rgb(self) -> [u8; 3] {
        match self {
            Self::Teal => [6, 105, 87],
            Self::Blue => [33, 100, 200],
            Self::Violet => [120, 70, 190],
            Self::Rose => [184, 47, 94],
            Self::Orange => [187, 78, 15],
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    pub theme: ThemeMode,
    pub accent: Accent,
    pub follow_pc_accent: bool,
}

impl Appearance {
    pub fn load() -> Self {
        RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey(APP_KEY)
            .and_then(|key| key.get_value::<String, _>(VALUE))
            .ok()
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> io::Result<()> {
        let json = serde_json::to_string(self)?;
        let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(APP_KEY)?;
        key.set_value(VALUE, &json)
    }

    pub fn accent_rgb(&self) -> [u8; 3] {
        if self.follow_pc_accent
            && let Some(rgb) = pc_accent()
        {
            return rgb;
        }
        self.accent.rgb()
    }
}

fn pc_accent() -> Option<[u8; 3]> {
    let dwm = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\DWM")
        .ok()?;
    // DWM stores AccentColor as 0xAABBGGRR.
    let [r, g, b, _] = dwm.get_value::<u32, _>("AccentColor").ok()?.to_le_bytes();
    Some([r, g, b])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appearance_round_trip() -> serde_json::Result<()> {
        let saved = Appearance {
            theme: ThemeMode::Dark,
            accent: Accent::Violet,
            follow_pc_accent: true,
        };
        let restored: Appearance = serde_json::from_str(&serde_json::to_string(&saved)?)?;
        assert_eq!(restored, saved);
        let partial: Appearance = serde_json::from_str(r#"{"accent":"Blue"}"#)?;
        assert_eq!(partial.theme, ThemeMode::System);
        assert_eq!(partial.accent_rgb(), Accent::Blue.rgb());
        Ok(())
    }
}
