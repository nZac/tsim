//! User settings: a small, shareable `key=value` text document (`settings.cfg`
//! next to the saves). Every value is a whole-number percentage. Reading is
//! forgiving so a shared file always loads: comments and unknown keys are
//! ignored, missing keys keep their defaults, and out-of-range values are clamped.

use crate::save;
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

pub const FIELDS: [Field; 5] = [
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
];

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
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
}

impl Default for Settings {
    fn default() -> Self {
        let mut s = Self {
            text_size: 0,
            button_size: 0,
            button_opacity: 0,
            panel_opacity: 0,
            outline_width: 0,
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
            _ => self.outline_width,
        }
    }

    fn field_mut(&mut self, i: usize) -> &mut u32 {
        match i {
            0 => &mut self.text_size,
            1 => &mut self.button_size,
            2 => &mut self.button_opacity,
            3 => &mut self.panel_opacity,
            _ => &mut self.outline_width,
        }
    }

    /// Moves field `i` one step up (`dir > 0`) or down, staying in range.
    pub fn nudge(&mut self, i: usize, dir: i32) {
        let f = &FIELDS[i];
        let v = self.field(i) as i32 + dir.signum() * f.step as i32;
        *self.field_mut(i) = v.clamp(f.min as i32, f.max as i32) as u32;
    }

    /// A value as a fraction (50 -> 0.5).
    pub fn frac(&self, i: usize) -> f32 {
        self.field(i) as f32 / 100.0
    }

    pub fn encode(&self) -> String {
        let mut out = format!(
            "# Transportation Sim settings. Share this file or copy it into another\n\
             # install's save folder as settings.cfg. Values are percentages;\n\
             # unknown keys are ignored and missing keys use their defaults.\n\
             version={VERSION}\n"
        );
        for (i, f) in FIELDS.iter().enumerate() {
            out += &format!(
                "# {}: {} to {}, default {}\n{}={}\n",
                f.label.to_lowercase(),
                f.min,
                f.max,
                f.default,
                f.key,
                self.field(i)
            );
        }
        out
    }

    /// Reads a settings document. Never fails: anything unreadable is skipped.
    pub fn decode(text: &str) -> Self {
        let mut s = Self::default();
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let Ok(value) = value.trim().parse::<u32>() else {
                continue;
            };
            if let Some(i) = FIELDS.iter().position(|f| f.key == key.trim()) {
                let f = &FIELDS[i];
                *s.field_mut(i) = value.clamp(f.min, f.max);
            }
        }
        s
    }
}

/// Where the settings document lives.
pub fn path() -> PathBuf {
    save::dir().join("settings.cfg")
}

/// Loads the settings, or the defaults if there is no readable file.
pub fn load() -> Settings {
    fs::read_to_string(path())
        .map(|t| Settings::decode(&t))
        .unwrap_or_default()
}

pub fn store(settings: &Settings) -> io::Result<()> {
    let path = path();
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("cfg.tmp");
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
            "# hi\nversion=9\nunknown=5\ntext_size=9999\nbutton_size=abc\npanel_opacity = 60\nnonsense\n",
        );
        assert_eq!(s.text_size, FIELDS[0].max, "clamped");
        assert_eq!(s.button_size, FIELDS[1].default, "bad number skipped");
        assert_eq!(s.panel_opacity, 60);
        assert_eq!(Settings::decode(""), Settings::default());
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
