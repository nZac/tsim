//! Saving and loading worlds as simple `key=value` text files.

use crate::camera::Camera;
use crate::world::World;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const VERSION: u32 = 2;

pub struct SaveData {
    pub world: World,
    pub camera: Camera,
}

pub struct SaveEntry {
    pub path: PathBuf,
    pub id: String,
}

/// Directory holding save files. `SIM_SAVE_DIR` overrides the platform default.
pub fn dir() -> PathBuf {
    if let Some(d) = std::env::var_os("SIM_SAVE_DIR") {
        return PathBuf::from(d);
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    if cfg!(target_os = "macos") {
        home.join("Library/Application Support/sim")
    } else if let Some(x) = std::env::var_os("XDG_DATA_HOME") {
        PathBuf::from(x).join("sim")
    } else {
        home.join(".local/share/sim")
    }
}

pub fn encode(data: &SaveData) -> String {
    format!(
        "version={VERSION}\nid={}\nseed={}\nsize={}\ncam_x={}\ncam_y={}\nzoom={}\nrot={}\npitch={}\n",
        data.world.id,
        data.world.seed,
        data.world.size,
        data.camera.x,
        data.camera.y,
        data.camera.zoom,
        data.camera.rot_steps.rem_euclid(4),
        data.camera.pitch,
    )
}

pub fn decode(text: &str) -> Result<SaveData, String> {
    let get = |key: &str| -> Result<&str, String> {
        text.lines()
            .find_map(|l| l.strip_prefix(key).and_then(|r| r.strip_prefix('=')))
            .map(str::trim)
            .ok_or_else(|| format!("missing field '{key}'"))
    };
    fn parse<T: std::str::FromStr>(key: &str, v: &str) -> Result<T, String> {
        v.parse().map_err(|_| format!("bad value for '{key}'"))
    }
    let version: u32 = parse("version", get("version")?)?;
    if !(1..=VERSION).contains(&version) {
        return Err(format!("unsupported save version {version}"));
    }
    let world = World {
        id: parse("id", get("id")?)?,
        seed: parse("seed", get("seed")?)?,
        size: parse("size", get("size")?)?,
    };
    if world.size == 0 || world.size > 4096 {
        return Err("bad world size".into());
    }
    let mut camera = Camera::centered(world.size);
    camera.x = parse("cam_x", get("cam_x")?)?;
    camera.y = parse("cam_y", get("cam_y")?)?;
    camera.zoom =
        parse::<f32>("zoom", get("zoom")?)?.clamp(crate::camera::MIN_ZOOM, crate::camera::MAX_ZOOM);
    camera.rot_steps = parse("rot", get("rot")?)?;
    // Version 1 saves (the 2D build) have no pitch.
    if let Ok(p) = get("pitch") {
        camera.pitch =
            parse::<f32>("pitch", p)?.clamp(crate::camera::MIN_PITCH, crate::camera::MAX_PITCH);
    }
    camera.angle = camera.target_angle();
    Ok(SaveData { world, camera })
}

pub fn save(data: &SaveData) -> io::Result<PathBuf> {
    let dir = dir();
    fs::create_dir_all(&dir)?;
    let path = dir.join(format!("world-{}.sav", data.world.id_string()));
    // Write then rename so a crash never leaves a half-written save.
    let tmp = path.with_extension("sav.tmp");
    fs::write(&tmp, encode(data))?;
    fs::rename(&tmp, &path)?;
    Ok(path)
}

pub fn load(path: &Path) -> Result<SaveData, String> {
    let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
    decode(&text)
}

/// Lists saves, newest first.
pub fn list() -> Vec<SaveEntry> {
    let Ok(rd) = fs::read_dir(dir()) else {
        return Vec::new();
    };
    let mut items: Vec<(std::time::SystemTime, SaveEntry)> = rd
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().is_some_and(|x| x == "sav"))
        .filter_map(|e| {
            let path = e.path();
            let id = load(&path).ok()?.world.id_string();
            let modified = e
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            Some((modified, SaveEntry { path, id }))
        })
        .collect();
    items.sort_by_key(|a| std::cmp::Reverse(a.0));
    items.into_iter().map(|(_, e)| e).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let world = World {
            id: 0xDEADBEEF,
            seed: 42,
            size: 32,
        };
        let mut camera = Camera::centered(32);
        camera.x = 3.5;
        camera.y = 20.25;
        camera.zoom = 2.0;
        camera.rot_steps = -1; // saved as 3
        camera.pitch = 1.0;
        let text = encode(&SaveData {
            world: world.clone(),
            camera,
        });
        let back = decode(&text).unwrap();
        assert_eq!(back.world, world);
        assert_eq!(back.camera.x, 3.5);
        assert_eq!(back.camera.y, 20.25);
        assert_eq!(back.camera.zoom, 2.0);
        assert_eq!(back.camera.rot_steps, 3);
        assert_eq!(back.camera.pitch, 1.0);
    }

    #[test]
    fn loads_version_1_saves() {
        let v1 = "version=1\nid=7\nseed=9\nsize=32\ncam_x=1\ncam_y=2\nzoom=1\nrot=2\n";
        let d = decode(v1).unwrap();
        assert_eq!(d.camera.rot_steps, 2);
        assert_eq!(d.camera.pitch, crate::camera::DEFAULT_PITCH);
    }

    #[test]
    fn rejects_garbage() {
        assert!(decode("hello").is_err());
        assert!(decode("version=99\n").is_err());
    }
}
