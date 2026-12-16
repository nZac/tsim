//! Saving and loading worlds as simple `key=value` text files.

use crate::render::camera::Camera;
use crate::sim::Sim;
use crate::world::{Scale, Terrain, World};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const VERSION: u32 = 5;

pub struct SaveData {
    pub world: World,
    pub camera: Camera,
    /// Everything that happened in the world (version 5 and later).
    pub sim: Sim,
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
    let sim = serde_json::to_string(&data.sim).expect("sim state serializes");
    format!(
        "version={VERSION}\nid={}\nseed={}\nsize_step={}\nwater_step={}\nterrain={}\ngrid={}\ncam_x={}\ncam_y={}\nzoom={}\nrot={}\npitch={}\nsim={sim}\n",
        data.world.id,
        data.world.seed,
        data.world.size_step,
        data.world.water_step,
        match data.world.terrain {
            Terrain::Generated => "generated",
            Terrain::Flat => "flat",
        },
        data.world.scale().metres_per_tile,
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
    // Versions 1 and 2 predate generated terrain; give them the smallest world.
    let size_step: usize = match get("size_step") {
        Ok(v) => parse("size_step", v)?,
        Err(_) => 0,
    };
    let water_step: usize = match get("water_step") {
        Ok(v) => parse("water_step", v)?,
        Err(_) => crate::world::DEFAULT_WATER_STEP,
    };
    if size_step >= crate::world::SIZES.len() || water_step >= crate::world::WATER_PCTS.len() {
        return Err("bad world settings".into());
    }
    let id = parse("id", get("id")?)?;
    let seed = parse("seed", get("seed")?)?;
    // Metres per tile. Saves without it were made on the legacy grid.
    let scale = match get("grid") {
        Ok(v) => {
            let metres_per_tile: f32 = parse("grid", v)?;
            if !(metres_per_tile.is_finite() && metres_per_tile > 0.0) {
                return Err("bad value for 'grid'".into());
            }
            Scale { metres_per_tile }
        }
        Err(_) => Scale::LEGACY,
    };
    // Saves before version 4 have no terrain line and are always generated.
    let world = match get("terrain") {
        Ok("flat") => World::flat(id, seed, size_step),
        Ok("generated") | Err(_) => World::generate_with_id(id, seed, size_step, water_step),
        Ok(_) => return Err("bad value for 'terrain'".into()),
    }
    .with_scale(scale);
    let mut camera = Camera::centered(world.size);
    camera.x = parse("cam_x", get("cam_x")?)?;
    camera.y = parse("cam_y", get("cam_y")?)?;
    camera.zoom = parse::<f32>("zoom", get("zoom")?)?.clamp(
        crate::render::camera::MIN_ZOOM,
        crate::render::camera::MAX_ZOOM,
    );
    camera.rot_steps = parse("rot", get("rot")?)?;
    // Version 1 saves (the 2D build) have no pitch.
    if let Ok(p) = get("pitch") {
        camera.pitch = parse::<f32>("pitch", p)?.clamp(
            crate::render::camera::MIN_PITCH,
            crate::render::camera::MAX_PITCH,
        );
    }
    camera.angle = camera.target_angle();
    camera.clamp_to(world.size);
    // Saves before version 5 hold no simulation: start a fresh one.
    let sim = match get("sim") {
        Ok(json) => {
            let mut sim: Sim =
                serde_json::from_str(json).map_err(|e| format!("bad sim state: {e}"))?;
            if sim.size != world.size || sim.scale != world.scale() {
                return Err("sim state does not match the world".into());
            }
            sim.after_load();
            sim.ensure_industries(&world);
            sim
        }
        Err(_) => Sim::new(&world, 0),
    };
    Ok(SaveData { world, camera, sim })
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
        let world = World::generate_with_id(0xDEADBEEF, 42, 0, 3);
        let mut camera = Camera::centered(world.size);
        camera.x = 3.5;
        camera.y = 20.25;
        camera.zoom = 2.0;
        camera.rot_steps = -1; // saved as 3
        camera.pitch = 1.0;
        let mut sim = Sim::new(&world, 1);
        sim.tick = 12345;
        sim.company_mut(1).money = 77;
        let text = encode(&SaveData {
            world: world.clone(),
            camera,
            sim,
        });
        let back = decode(&text).unwrap();
        assert_eq!(back.world.id, 0xDEADBEEF);
        assert_eq!(back.world.seed, 42);
        assert_eq!(back.world.size_step, 0);
        assert_eq!(back.world.water_step, 3);
        // The terrain is regenerated from the saved parameters, not stored.
        assert_eq!(back.world.sea_level, world.sea_level);
        assert_eq!(
            back.world.height_at(10.3, 20.7),
            world.height_at(10.3, 20.7)
        );
        assert_eq!(back.camera.x, 3.5);
        assert_eq!(back.camera.y, 20.25);
        assert_eq!(back.camera.zoom, 2.0);
        assert_eq!(back.camera.rot_steps, 3);
        assert_eq!(back.camera.pitch, 1.0);
        assert_eq!(back.sim.tick, 12345);
        assert_eq!(back.sim.companies.len(), 2);
        assert_eq!(back.sim.company(1).money, 77);
    }

    #[test]
    fn loads_version_1_saves() {
        let v1 = "version=1\nid=7\nseed=9\nsize=32\ncam_x=1\ncam_y=2\nzoom=1\nrot=2\n";
        let d = decode(v1).unwrap();
        assert_eq!(d.camera.rot_steps, 2);
        assert_eq!(d.camera.pitch, crate::render::camera::DEFAULT_PITCH);
    }

    #[test]
    fn loads_version_2_saves() {
        let v2 = "version=2\nid=7\nseed=9\nsize=32\ncam_x=1\ncam_y=2\nzoom=1\nrot=0\npitch=0.9\n";
        let d = decode(v2).unwrap();
        assert_eq!(d.world.size_step, 0);
        assert_eq!(d.camera.pitch, 0.9);
    }

    #[test]
    fn flat_worlds_round_trip_and_old_saves_stay_generated() {
        let world = World::flat(5, 9, 1);
        let sim = Sim::new(&world, 0);
        let text = encode(&SaveData {
            camera: Camera::centered(world.size),
            world,
            sim,
        });
        let back = decode(&text).unwrap();
        assert_eq!(back.world.terrain, Terrain::Flat);
        assert_eq!(back.world.size_step, 1);
        let old =
            "version=3\nid=7\nseed=9\nsize_step=0\nwater_step=1\ncam_x=1\ncam_y=2\nzoom=1\nrot=0\n";
        let old = decode(old).unwrap();
        assert_eq!(old.world.terrain, Terrain::Generated);
        assert_eq!(old.sim.companies.len(), 1, "old saves get a fresh company");
    }

    #[test]
    fn the_grid_key_round_trips_and_defaults_to_legacy() {
        let fine = Scale {
            metres_per_tile: 6.0,
        };
        let world = World::flat(5, 9, 0).with_scale(fine);
        let sim = Sim::new(&world, 0);
        let text = encode(&SaveData {
            camera: Camera::centered(world.size),
            world,
            sim,
        });
        assert!(text.contains("\ngrid=6\n"));
        let back = decode(&text).unwrap();
        assert_eq!(back.world.scale(), fine);
        assert_eq!(back.sim.scale, fine);
        let old = text.replace("grid=6\n", "");
        assert!(decode(&old).is_err(), "a fine sim on a legacy world");
        let v3 =
            "version=3\nid=7\nseed=9\nsize_step=0\nwater_step=1\ncam_x=1\ncam_y=2\nzoom=1\nrot=0\n";
        assert_eq!(decode(v3).unwrap().world.scale(), Scale::LEGACY);
        assert!(decode(&text.replace("grid=6", "grid=0")).is_err());
    }

    #[test]
    fn rejects_bad_settings() {
        let bad =
            "version=3\nid=7\nseed=9\nsize_step=9\nwater_step=1\ncam_x=1\ncam_y=2\nzoom=1\nrot=0\n";
        assert!(decode(bad).is_err());
    }

    #[test]
    fn rejects_garbage() {
        assert!(decode("hello").is_err());
        assert!(decode("version=99\n").is_err());
    }
}

#[cfg(test)]
mod golden {
    use super::*;
    use crate::sim::TICKS_PER_DAY;
    use crate::sim::vehicles::VehicleKind;

    /// A version 5 save written by the build before the Wave 0 refactor: a
    /// generated world with a rival's buses, the player's bus and food truck,
    /// routes, news and cargo waiting. It must always load.
    const GOLDEN: &str = include_str!("sim/testdata/v5_save.sav");

    #[test]
    fn the_golden_save_loads_and_runs_a_month() {
        let mut d = decode(GOLDEN).expect("the golden save loads");
        assert_eq!(d.world.size, 64);
        let s = &d.sim;
        assert_eq!(s.companies.len(), 2);
        assert_eq!(s.vehicles.len(), 9);
        assert_eq!(s.vehicles.iter().filter(|v| v.freight.is_some()).count(), 1);
        // Vehicles had no kind then: loading derives it.
        let trucks = s.vehicles.iter().filter(|v| v.kind() == VehicleKind::Truck);
        assert_eq!(trucks.count(), 1);
        assert!(s.routes.len() >= 4);
        assert!(s.news.len() >= 10);
        let money: Vec<_> = s.companies.iter().map(|c| c.money).collect();
        for _ in 0..31 * TICKS_PER_DAY {
            d.sim.step(&d.world);
        }
        let after: Vec<_> = d.sim.companies.iter().map(|c| c.money).collect();
        assert_eq!(money, vec![897_845, 730_164]);
        // Pins behaviour: a refactor must leave this alone. A track that means
        // to change prices or the sim's rules updates it on purpose.
        assert_eq!(after, vec![900_258, 735_600]);
    }
}
