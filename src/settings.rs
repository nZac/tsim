//! User settings: a small, shareable JSON document (`settings.json` next to the
//! saves). Every value is a whole-number percentage. Reading is forgiving so a
//! shared file always loads: unknown keys are ignored, missing keys keep their
//! defaults, and out-of-range values are clamped.

use crate::save;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::hash::Hash;
use std::io;
use std::path::PathBuf;

const VERSION: u32 = 1;

/// One tweakable value: its file key, menu label and allowed range (percent).
pub struct Field {
    pub key: &'static str,
    pub label: &'static str,
    pub min: u32,
    pub max: u32,
    pub step: u32,
    pub default: u32,
}

pub const FIELDS: [Field; 6] = [
    Field {
        key: "text_size",
        label: "TEXT SIZE",
        min: 75,
        max: 200,
        step: 25,
        default: 100,
    },
    Field {
        key: "button_size",
        label: "BUTTON SIZE",
        min: 50,
        max: 200,
        step: 25,
        default: 100,
    },
    Field {
        key: "button_opacity",
        label: "BUTTON OPACITY",
        min: 10,
        max: 100,
        step: 5,
        default: 45,
    },
    Field {
        key: "panel_opacity",
        label: "PANEL OPACITY",
        min: 30,
        max: 100,
        step: 5,
        default: 86,
    },
    Field {
        key: "outline_width",
        label: "TILE OUTLINE",
        min: 0,
        max: 100,
        step: 5,
        default: 0,
    },
    Field {
        key: "shadows",
        label: "SHADOWS",
        min: 0,
        max: 100,
        step: 25,
        default: 100,
    },
];

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize)]
pub struct Settings {
    /// Text in the debug drawer and the shortcuts tooltip.
    pub text_size: u32,
    /// The round corner buttons.
    pub button_size: u32,
    pub button_opacity: u32,
    /// The debug drawer and the shortcuts tooltip.
    pub panel_opacity: u32,
    /// Thickness of the outline around the hovered tile (100 = the original width, 0 = none).
    pub outline_width: u32,
    pub shadows: u32,
}

impl Default for Settings {
    fn default() -> Self {
        let mut s = Self {
            text_size: 0,
            button_size: 0,
            button_opacity: 0,
            panel_opacity: 0,
            outline_width: 0,
            shadows: 0,
        };
        for (i, f) in FIELDS.iter().enumerate() {
            *s.field_mut(i) = f.default;
        }
        s
    }
}

impl Settings {
    pub fn field(&self, i: usize) -> u32 {
        match i {
            0 => self.text_size,
            1 => self.button_size,
            2 => self.button_opacity,
            3 => self.panel_opacity,
            4 => self.outline_width,
            _ => self.shadows,
        }
    }

    fn field_mut(&mut self, i: usize) -> &mut u32 {
        match i {
            0 => &mut self.text_size,
            1 => &mut self.button_size,
            2 => &mut self.button_opacity,
            3 => &mut self.panel_opacity,
            4 => &mut self.outline_width,
            _ => &mut self.shadows,
        }
    }

    /// Moves field `i` one step up (`dir > 0`) or down, staying in range.
    pub fn nudge(&mut self, i: usize, dir: i32) {
        let f = &FIELDS[i];
        let v = self.field(i) as i32 + dir.signum() * f.step as i32;
        *self.field_mut(i) = v.clamp(f.min as i32, f.max as i32) as u32;
    }

    /// Text size in the panels, as a multiplier (1.0 is the default).
    pub fn text_scale(&self) -> f32 {
        pct(self.text_size)
    }

    /// Size of the round corner buttons, as a multiplier.
    pub fn button_scale(&self) -> f32 {
        pct(self.button_size)
    }

    /// How opaque the round corner buttons are, 0..1.
    pub fn button_opacity(&self) -> f32 {
        pct(self.button_opacity)
    }

    /// How opaque the panels are, 0..1.
    pub fn panel_opacity(&self) -> f32 {
        pct(self.panel_opacity)
    }

    /// Thickness of the hovered tile's outline (1.0 is the original, 0 none).
    pub fn outline_width(&self) -> f32 {
        pct(self.outline_width)
    }

    /// How dark sun shadows are, 0..1 (0 turns them off).
    pub fn shadows(&self) -> f32 {
        pct(self.shadows)
    }

    /// The settings as a JSON object of whole-number percentages.
    pub fn encode(&self) -> String {
        #[derive(Serialize)]
        struct File<'a> {
            version: u32,
            #[serde(flatten)]
            settings: &'a Settings,
        }
        let file = File {
            version: VERSION,
            settings: self,
        };
        serde_json::to_string_pretty(&file).expect("settings are plain numbers") + "\n"
    }

    /// Reads a settings document. Never fails: anything unreadable is skipped, so
    /// unknown keys are ignored, bad values keep their default and numbers are clamped.
    pub fn decode(text: &str) -> Self {
        let mut s = Self::default();
        let Ok(members) = serde_json::from_str::<HashMap<String, Value>>(text) else {
            return s;
        };
        for (i, f) in FIELDS.iter().enumerate() {
            if let Some(n) = members.get(f.key).and_then(Value::as_u64) {
                *s.field_mut(i) = n.clamp(f.min as u64, f.max as u64) as u32;
            }
        }
        s
    }

    /// Reads the old `key=value` format (`settings.cfg`), so earlier settings carry over.
    fn decode_legacy(text: &str) -> Self {
        let mut s = Self::default();
        for line in text.lines() {
            let Some((key, value)) = line.trim().split_once('=') else {
                continue;
            };
            if let (Ok(value), Some(i)) = (
                value.trim().parse::<u32>(),
                FIELDS.iter().position(|f| f.key == key.trim()),
            ) {
                *s.field_mut(i) = value.clamp(FIELDS[i].min, FIELDS[i].max);
            }
        }
        s
    }
}

/// A whole-number percentage as a fraction (50 -> 0.5).
fn pct(v: u32) -> f32 {
    v as f32 / 100.0
}

/// Where the settings document lives.
pub fn path() -> PathBuf {
    save::dir().join("settings.json")
}

/// Loads the settings, or the defaults if there is no readable file.
pub fn load() -> Settings {
    if let Ok(text) = fs::read_to_string(path()) {
        return Settings::decode(&text);
    }
    // No settings.json yet: carry over an old settings.cfg if there is one.
    fs::read_to_string(path().with_extension("cfg"))
        .map(|t| Settings::decode_legacy(&t))
        .unwrap_or_default()
}

pub fn store(settings: &Settings) -> io::Result<()> {
    let path = path();
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, settings.encode())?;
    fs::rename(&tmp, &path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let mut s = Settings::default();
        s.nudge(0, 1);
        s.nudge(4, -1);
        assert_eq!(Settings::decode(&s.encode()), s);
    }

    #[test]
    fn decoding_is_forgiving() {
        let s = Settings::decode(
            r#"{ "version": 9, "unknown": 5, "text_size": 9999, "button_size": "abc",
                "panel_opacity" : 60, "button_opacity": 1.5, "nested": { "outline_width": 7 } }"#,
        );
        assert_eq!(s.text_size, FIELDS[0].max, "clamped");
        assert_eq!(s.button_size, FIELDS[1].default, "bad number skipped");
        assert_eq!(s.panel_opacity, 60);
        assert_eq!(s.button_opacity, FIELDS[2].default, "fractions skipped");
        assert_eq!(s.outline_width, FIELDS[4].default, "nested keys ignored");
        assert_eq!(Settings::decode(""), Settings::default());
        assert_eq!(Settings::decode("{ not json"), Settings::default());
    }

    #[test]
    fn old_cfg_files_still_load() {
        let s = Settings::decode_legacy("# hi\nversion=1\ntext_size=150\nbutton_size=abc\n");
        assert_eq!(s.text_size, 150);
        assert_eq!(s.button_size, FIELDS[1].default);
    }

    #[test]
    fn nudge_stays_in_range() {
        let mut s = Settings::default();
        for _ in 0..50 {
            s.nudge(2, 1);
        }
        assert_eq!(s.button_opacity, FIELDS[2].max);
        for _ in 0..50 {
            s.nudge(2, -1);
        }
        assert_eq!(s.button_opacity, FIELDS[2].min);
    }
}
