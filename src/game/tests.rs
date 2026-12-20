use super::*;

fn lit(canvas: &Canvas) -> usize {
    canvas.pixels.iter().filter(|&&p| p != 0).count()
}

fn angle(g: &Game) -> f32 {
    g.scene().expect("a world is open").1.angle
}

#[test]
fn fps_tracks_frame_rate() {
    let mut g = Game::new();
    for _ in 0..120 {
        g.update(1.0 / 60.0);
    }
    assert_eq!(g.fps, 60);
    for _ in 0..60 {
        g.update(1.0 / 30.0);
    }
    assert_eq!(g.fps, 30);
}

/// Presses a key and releases it.
fn tap(g: &mut Game, key: Key) {
    g.key_down(key);
    g.key_up(key);
}

#[test]
fn corner_buttons_toggle_drawer_and_help() {
    let mut g = Game::new();
    g.start_new_world();
    g.set_view(1280.0, 720.0);
    let l = Layout::new(1280.0, 720.0, &Settings::default());
    let click = |g: &mut Game, b: UiButton| {
        let (x, y) = l.center(b);
        g.mouse_move(x as f32, y as f32);
        g.mouse_button(true);
        g.mouse_button(false);
    };
    let open = |g: &Game| match &g.screen {
        Screen::Play(s) => (s.panels.debug, s.panels.help),
        _ => unreachable!(),
    };
    assert_eq!(open(&g), (false, false));
    click(&mut g, UiButton::Debug);
    assert_eq!(open(&g), (true, false));
    click(&mut g, UiButton::Help);
    assert_eq!(open(&g), (true, true));
    let mut canvas = Canvas::new(1280, 720);
    g.update(0.016);
    g.draw(&mut canvas);
    assert!(lit(&canvas) > 0);
    assert_eq!(g.hover(), None, "no tile hover over a button");
    click(&mut g, UiButton::Debug);
    click(&mut g, UiButton::Help);
    assert_eq!(open(&g), (false, false));
}

#[test]
fn settings_page_edits_and_returns_to_the_pause_menu() {
    let mut g = Game::new();
    g.start_new_world();
    tap(&mut g, Key::Escape);
    tap(&mut g, Key::Down);
    tap(&mut g, Key::Down); // Settings
    tap(&mut g, Key::Enter);
    assert!(matches!(g.screen, Screen::Settings { .. }));
    assert!(g.scene().is_some(), "the world stays visible behind it");
    let before = g.settings.text_size;
    tap(&mut g, Key::Right); // first row: text size
    assert!(g.settings.text_size > before);
    let mut canvas = Canvas::new(1280, 720);
    g.draw(&mut canvas);
    assert!(lit(&canvas) > 0);
    tap(&mut g, Key::Up); // wraps to Back
    tap(&mut g, Key::Up); // Reset
    tap(&mut g, Key::Enter);
    assert_eq!(g.settings, Settings::default());
    tap(&mut g, Key::Escape);
    match &g.screen {
        Screen::Play(s) => assert_eq!(s.paused, Some(2), "back on the pause menu"),
        _ => panic!("expected the world"),
    }
}

#[test]
fn settings_open_from_the_main_menu() {
    let mut g = Game::new();
    tap(&mut g, Key::Down);
    tap(&mut g, Key::Down);
    tap(&mut g, Key::Enter);
    assert!(matches!(g.screen, Screen::Settings { .. }));
    assert!(g.scene().is_none());
    tap(&mut g, Key::Escape);
    assert!(matches!(g.screen, Screen::Main { .. }));
}

#[test]
fn new_world_screen_sets_options_and_seed() {
    let mut g = Game::new();
    tap(&mut g, Key::Enter); // New World -> options (cursor starts on Generate)
    assert!(g.scene().is_none(), "still choosing options");
    tap(&mut g, Key::Up); // rivals row (the cursor starts on Generate)
    tap(&mut g, Key::Left); // 2 -> 1
    tap(&mut g, Key::Up); // difficulty row
    tap(&mut g, Key::Left); // Normal -> Easy (which starts with one rival)
    tap(&mut g, Key::Up); // seed row
    for _ in 0..3 {
        tap(&mut g, Key::Backspace);
    }
    g.text_input("ab1");
    g.text_input("xyz!"); // non-hex is ignored
    tap(&mut g, Key::Up);
    tap(&mut g, Key::Up); // size row
    tap(&mut g, Key::Left);
    tap(&mut g, Key::Left); // L -> M -> S
    tap(&mut g, Key::Left); // clamps at S
    tap(&mut g, Key::Down);
    tap(&mut g, Key::Right);
    tap(&mut g, Key::Right); // water: 30 -> 50 -> 70
    for _ in 0..4 {
        tap(&mut g, Key::Down); // generate
    }
    tap(&mut g, Key::Enter);
    assert_eq!(
        play(&mut g).sim.companies.len(),
        2,
        "the player and one rival"
    );
    let sim = &play(&mut g).sim;
    assert_eq!(sim.difficulty, crate::sim::Difficulty::Easy);
    assert_eq!(sim.company(PLAYER).money, sim.difficulty.rules().start_cash);
    let (world, _) = g.scene().expect("generated");
    assert_eq!(world.size_label(), "S");
    assert_eq!(world.size, 128, "0.8 km on the 6 m grid");
    assert_eq!(world.water_pct(), 70);
    assert_eq!(
        world.seed & 0xFFF,
        0xAB1,
        "typed hex lands in the low digits"
    );
}

#[test]
fn same_options_regenerate_the_same_terrain() {
    let a = World::generate(0xABC, 0, 2);
    let b = World::generate(0xABC, 0, 2);
    assert_ne!(a.id, b.id, "each world still gets its own id");
    assert_eq!(a.sea_level, b.sea_level);
    assert_eq!(a.height_at(31.5, 17.25), b.height_at(31.5, 17.25));
}

#[test]
fn menu_to_world_and_save_load() {
    let dir = std::env::temp_dir().join(format!("sim-test-{}", std::process::id()));
    // SAFETY: only this test touches SIM_SAVE_DIR.
    unsafe { std::env::set_var("SIM_SAVE_DIR", &dir) };

    let mut canvas = Canvas::new(1280, 720);
    let mut g = Game::new();
    assert!(g.scene().is_none(), "no 3D scene on the main menu");
    g.draw(&mut canvas);
    assert!(lit(&canvas) > 0, "main menu draws");

    tap(&mut g, Key::Enter); // New World options
    g.draw(&mut canvas);
    assert!(lit(&canvas) > 0, "options screen draws");
    tap(&mut g, Key::Enter); // Generate
    g.update(0.016);
    g.draw(&mut canvas);
    assert!(g.scene().is_some(), "world open");
    let hud = lit(&canvas);
    assert!(
        hud > 0 && hud < canvas.pixels.len() / 4,
        "play overlay is mostly transparent"
    );

    let start = angle(&g);
    g.key_down(Key::E); // rotate
    for _ in 0..60 {
        g.update(0.016);
    }
    assert!(angle(&g) > start + 1.0, "camera yaw animates");

    g.key_down(Key::PitchUp);
    let pitch = g.scene().unwrap().1.pitch;
    g.update(0.1);
    assert!(
        g.scene().unwrap().1.pitch > pitch,
        "holding R tilts the camera up"
    );
    g.key_up(Key::PitchUp);

    g.key_down(Key::Save);
    assert_eq!(save::list().len(), 1);
    let saved_seed = g.scene().unwrap().0.seed;

    g.key_down(Key::Escape); // pause
    g.key_down(Key::Down);
    g.key_down(Key::Down);
    g.key_down(Key::Down); // Main Menu
    g.key_down(Key::Enter);
    assert!(g.scene().is_none());
    g.key_down(Key::Down); // Load World
    g.key_down(Key::Enter);
    g.key_down(Key::Enter); // load first save
    let (world, cam) = g.scene().expect("loaded world");
    assert_eq!(world.seed, saved_seed, "the seed survives a save and load");
    assert_eq!(cam.rot_steps, 1);
    assert!(cam.pitch > DEFAULT_PITCH_FOR_TEST);

    assert_eq!(g.key_down(Key::Escape), Command::None);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn camera_stays_in_the_world_and_follows_terrain() {
    let mut g = Game::new();
    g.start_new_world();
    g.key_down(Key::A);
    for _ in 0..600 {
        g.update(0.05);
    }
    let (world, cam) = g.scene().unwrap();
    assert!(cam.x >= 0.0 && cam.x <= world.size as f32);
    let ground = world.height_at(cam.x, cam.y).max(world.sea_level);
    assert!(
        (cam.focus_y - ground).abs() < 0.5,
        "focus {} vs ground {ground}",
        cam.focus_y
    );
}

const DEFAULT_PITCH_FOR_TEST: f32 = crate::render::camera::DEFAULT_PITCH;

#[test]
fn flat_terrain_has_no_water_and_no_relief() {
    let w = World::flat(1, 0, 0);
    let n = w.size as i64;
    assert_eq!(w.water_pct(), 0);
    let h = w.corner(0, 0);
    assert!(h > w.sea_level, "ground is above the (unused) sea level");
    for (x, z) in [(0, 0), (n, 0), (0, n), (n, n), (n / 2, n / 3)] {
        assert_eq!(w.corner(x, z), h);
    }
}

#[test]
fn new_world_screen_offers_flat_terrain() {
    let mut g = Game::new();
    tap(&mut g, Key::Enter); // New World -> options
    for _ in 0..6 {
        tap(&mut g, Key::Up); // terrain row
    }
    tap(&mut g, Key::Right); // Generated -> Flat
    for _ in 0..6 {
        tap(&mut g, Key::Down); // generate
    }
    tap(&mut g, Key::Enter);
    let (world, _) = g.scene().expect("generated");
    assert_eq!(world.terrain, Terrain::Flat);
    assert_eq!(world.water_pct(), 0);
}

#[test]
fn time_runs_pauses_and_speeds_up() {
    let mut g = Game::new();
    g.start_new_world();
    let day = |g: &Game| g.session().unwrap().sim.day();
    for _ in 0..120 {
        g.update(1.0 / 60.0); // two seconds at 1x
    }
    assert_eq!(day(&g), 2, "one day per second");
    tap(&mut g, Key::Space);
    for _ in 0..120 {
        g.update(1.0 / 60.0);
    }
    assert_eq!(day(&g), 2, "paused");
    tap(&mut g, Key::Space);
    tap(&mut g, Key::Period); // 2x
    for _ in 0..60 {
        g.update(1.0 / 60.0);
    }
    assert_eq!(day(&g), 4);
    tap(&mut g, Key::Escape); // the pause menu stops time too
    for _ in 0..60 {
        g.update(1.0 / 60.0);
    }
    assert_eq!(day(&g), 4);
}

/// A flat world with the mouse "over" a tile, for driving tools directly.
fn flat_game() -> Game {
    let mut g = Game::new();
    g.start_world(Terrain::Flat, 1, 0, 0, 0, crate::sim::Difficulty::Normal);
    g
}

fn play(g: &mut Game) -> &mut Session {
    match &mut g.screen {
        Screen::Play(s) => s,
        _ => panic!("no world"),
    }
}

/// Presses and releases the left button with the cursor over tile `t`.
fn click_tile(g: &mut Game, t: (u32, u32)) {
    play(g).hover = Some(t);
    play(g).tool_press();
    play(g).tool_release();
}

#[test]
fn road_tool_drags_and_chains_segments() {
    let mut g = flat_game();
    tap(&mut g, Key::Tool(2));
    assert_eq!(play(&mut g).tools.tool, Tool::Road);
    // Drag from (5,5) to (9,5).
    let s = play(&mut g);
    s.hover = Some((5, 5));
    s.tool_press();
    s.hover = Some((9, 5));
    let p = s.preview().unwrap();
    assert_eq!(p.tiles.len(), 5);
    assert!(p.ok && p.detail.starts_with('$'));
    s.tool_release();
    assert!(s.sim.roads.has((7, 5)));
    assert_eq!(
        s.tools.anchor,
        Some((9, 5)),
        "the chain continues from the end"
    );
    // Click, click: a second segment turning south.
    click_tile(&mut g, (9, 8));
    assert!(play(&mut g).sim.roads.has((9, 7)));
    // Clicking the end again finishes the chain.
    click_tile(&mut g, (9, 8));
    assert_eq!(play(&mut g).tools.anchor, None);
    let spent = crate::sim::economy::START_MONEY - play(&mut g).sim.company(PLAYER).money;
    // Eight 6 m tiles of level road.
    assert_eq!(spent, 8 * crate::sim::economy::ROAD_PER_KM * 6 / 1000);
    // Esc puts the tool away, then opens the menu.
    tap(&mut g, Key::Escape);
    assert_eq!(play(&mut g).tools.tool, Tool::Inspect);
    tap(&mut g, Key::Escape);
    assert!(play(&mut g).paused.is_some());
}

#[test]
fn bulldozer_removes_own_road_and_right_click_cancels() {
    let mut g = flat_game();
    tap(&mut g, Key::Tool(2));
    click_tile(&mut g, (2, 2));
    click_tile(&mut g, (6, 2));
    g.mouse_move(640.0, 400.0); // over the world, not the UI
    g.mouse_right(true);
    g.mouse_right(false);
    assert_eq!(play(&mut g).tools.anchor, None, "right-click ends the road");
    assert_eq!(play(&mut g).tools.tool, Tool::Road);
    tap(&mut g, Key::Tool(4));
    let s = play(&mut g);
    s.hover = Some((3, 2));
    s.tool_press();
    s.hover = Some((5, 2));
    s.tool_release();
    assert!(s.sim.roads.has((2, 2)) && !s.sim.roads.has((4, 2)) && s.sim.roads.has((6, 2)));
    assert!(!s.popups.is_empty(), "the cost floats up");
}

#[test]
fn inspect_click_selects_a_town_and_esc_closes_it() {
    let mut g = flat_game();
    g.set_view(1280.0, 720.0);
    let centre = play(&mut g).sim.towns[0].center;
    g.mouse_move(640.0, 400.0);
    play(&mut g).hover = Some(centre);
    g.mouse_button(true);
    g.mouse_button(false);
    assert_eq!(play(&mut g).selected, Some(Selection::Town(0)));
    let mut canvas = Canvas::new(1280, 720);
    g.draw(&mut canvas);
    tap(&mut g, Key::Escape);
    assert_eq!(play(&mut g).selected, None);
    assert!(
        play(&mut g).paused.is_none(),
        "Esc closed the panel, not the game"
    );
}

#[test]
fn bus_tool_builds_a_route_and_the_inspector_acts_on_the_bus() {
    let mut g = flat_game();
    // A road with a stop at each end, clear of the towns' streets.
    let s = play(&mut g);
    s.sim.towns.clear();
    let road = crate::sim::command::Command::BuildRoad {
        path: crate::sim::roads::l_path((2, 60), (40, 60)),
    };
    s.sim.apply(&s.world, PLAYER, &road).unwrap();
    tap(&mut g, Key::Tool(2));
    tap(&mut g, Key::Tool(2)); // the road menu's second tool: stops
    assert_eq!(play(&mut g).tools.tool, Tool::Stop);
    click_tile(&mut g, (4, 60));
    click_tile(&mut g, (38, 60));
    assert_eq!(play(&mut g).sim.stations.len(), 2);
    tap(&mut g, Key::Tool(2)); // its third: truck stops
    tap(&mut g, Key::Tool(2)); // and its fourth: buses
    assert_eq!(play(&mut g).tools.tool, Tool::Bus);
    click_tile(&mut g, (4, 60));
    click_tile(&mut g, (38, 60));
    let p = play(&mut g).preview().unwrap();
    assert!(p.ok && p.detail.contains("ENTER TO BUY"), "{p:?}");
    tap(&mut g, Key::Enter);
    let s = play(&mut g);
    assert_eq!(s.sim.vehicles.len(), 1);
    assert!(
        matches!(s.selected, Some(Selection::Vehicle(_))),
        "the new bus is selected"
    );
    assert!(s.inspector().unwrap().rows.iter().any(|r| r.0 == "ROUTE 1"));
    tap(&mut g, Key::N);
    assert_eq!(
        play(&mut g).sim.vehicles.len(),
        2,
        "N adds another bus on the route"
    );
    tap(&mut g, Key::Delete);
    assert_eq!(play(&mut g).sim.vehicles.len(), 1, "Delete sells it");
    // Frames draw with buses in them.
    let mut canvas = Canvas::new(1280, 720);
    g.update(0.5);
    g.draw(&mut canvas);
    let f = g.frame().unwrap();
    let vehicles =
        crate::render::models::vehicles::build(f.world, f.sim, f.alpha, f.selected_vehicle);
    assert!(vehicles.vertices.len() > 8);
}

#[test]
fn news_shows_on_the_ticker_and_the_panel_jumps_to_it() {
    let mut g = flat_game();
    let s = play(&mut g);
    s.sim.post(
        crate::sim::news::NewsKind::Town,
        "SOMEWHERE PASSES 500 PEOPLE".into(),
        None,
        Some((30, 40)),
    );
    g.update(0.1);
    let s = play(&mut g);
    assert_eq!(s.ticker().unwrap().text, "SOMEWHERE PASSES 500 PEOPLE");
    tap(&mut g, Key::L);
    assert!(play(&mut g).panels.news);
    // Clicking the first row points the camera at the place.
    let l = Layout::new(g.view_w, g.view_h, &g.settings);
    let (x, y, _, _) = l.news_rect(true);
    g.mouse_move((x + l.t(60)) as f32, (y + l.t(30)) as f32);
    g.mouse_button(true);
    g.mouse_button(false);
    let s = play(&mut g);
    assert_eq!((s.camera.x, s.camera.y), (30.5, 40.5));
}

#[test]
fn the_road_button_opens_a_menu_that_remembers_the_last_tool() {
    let mut g = flat_game();
    g.set_view(1280.0, 720.0);
    let l = Layout::new(g.view_w, g.view_h, &g.settings);
    let click = |g: &mut Game, r: Rect| {
        g.mouse_move((r.0 + r.2 / 2) as f32, (r.1 + r.3 / 2) as f32);
        g.mouse_button(true);
        g.mouse_button(false);
    };
    assert_eq!(play(&mut g).tools.open_menu(), None);
    click(&mut g, l.rect(UiButton::Group(Group::Road)));
    assert_eq!(play(&mut g).tools.tool, Tool::Road);
    assert_eq!(play(&mut g).tools.open_menu(), Some(Group::Road));
    click(&mut g, l.rect(UiButton::Tool(Tool::Stop)));
    assert_eq!(play(&mut g).tools.tool, Tool::Stop);
    tap(&mut g, Key::Tool(1));
    assert_eq!(play(&mut g).tools.open_menu(), None);
    tap(&mut g, Key::Tool(2));
    assert_eq!(
        play(&mut g).tools.tool,
        Tool::Stop,
        "reopens on the last one"
    );
    let mut canvas = Canvas::new(1280, 720);
    g.draw(&mut canvas);
}

#[test]
fn the_timetable_makes_a_route_and_buys_a_bus_and_assets_list_it() {
    let mut g = flat_game();
    g.set_view(1280.0, 720.0);
    let s = play(&mut g);
    s.sim.towns.clear();
    let road = crate::sim::command::Command::BuildRoad {
        path: crate::sim::roads::l_path((2, 60), (40, 60)),
    };
    s.sim.apply(&s.world, PLAYER, &road).unwrap();
    for t in [(4, 60), (38, 60)] {
        let cmd = crate::sim::command::Command::BuildStation { tile: t };
        s.sim.apply(&s.world, PLAYER, &cmd).unwrap();
    }
    let (a, b) = (s.sim.stations[0].id, s.sim.stations[1].id);
    tap(&mut g, Key::T);
    assert!(matches!(play(&mut g).window, Some(Window::Timetable(_))));
    // Clicking a stop in the list adds it (found through the sheet, as the mouse would).
    let l = Layout::new(g.view_w, g.view_h, &g.settings);
    let click = |g: &mut Game, c: Click| {
        let sheet = play(g).sheet(&l).unwrap();
        let (x, y) = (sheet.rect.0..sheet.rect.0 + sheet.rect.2)
            .step_by(4)
            .flat_map(|x| {
                (sheet.rect.1..sheet.rect.1 + sheet.rect.3)
                    .step_by(4)
                    .map(move |y| (x, y))
            })
            .find(|&(x, y)| sheet.click_at(x as f32, y as f32) == Some(c))
            .unwrap_or_else(|| panic!("{c:?} not on screen"));
        g.mouse_move(x as f32, y as f32);
        g.mouse_button(true);
        g.mouse_button(false);
    };
    click(&mut g, Click::AddStop(a));
    click(&mut g, Click::AddStop(b));
    tap(&mut g, Key::Enter);
    assert_eq!(play(&mut g).sim.routes.len(), 1, "Enter saved it");
    click(&mut g, Click::BuyBus);
    assert_eq!(play(&mut g).sim.vehicles.len(), 1);
    // Reverse the stops and save: the bus follows.
    click(&mut g, Click::MoveUp(1));
    click(&mut g, Click::Save);
    assert_eq!(play(&mut g).sim.vehicles[0].route, vec![b, a]);
    let mut canvas = Canvas::new(1280, 720);
    g.draw(&mut canvas);
    tap(&mut g, Key::V);
    assert!(matches!(play(&mut g).window, Some(Window::Assets { .. })));
    g.draw(&mut canvas);
    let id = play(&mut g).sim.vehicles[0].id;
    click(&mut g, Click::Vehicle(id));
    let s = play(&mut g);
    assert_eq!(s.selected, Some(Selection::Vehicle(id)));
    assert!(s.window.is_none(), "it closes to show the bus");
}

#[test]
fn opening_any_panel_changes_the_redraw_key() {
    let mut g = flat_game();
    let before = g.ui_state();
    for open in [
        |p: &mut Panels| p.debug = true,
        |p: &mut Panels| p.help = true,
        |p: &mut Panels| p.finance = true,
        |p: &mut Panels| p.news = true,
    ] {
        let s = play(&mut g);
        let saved = s.panels;
        open(&mut s.panels);
        assert_ne!(g.ui_state(), before);
        play(&mut g).panels = saved;
        assert_eq!(g.ui_state(), before);
    }
}

#[test]
fn a_vehicle_is_moved_to_another_route_and_full_load_is_toggled() {
    use crate::sim::command::Command as SimCommand;
    use crate::sim::routes::RouteSpec;
    let mut g = flat_game();
    g.set_view(1280.0, 720.0);
    let s = play(&mut g);
    s.sim.towns.clear();
    let road = SimCommand::BuildRoad {
        path: crate::sim::roads::l_path((2, 60), (40, 60)),
    };
    s.sim.apply(&s.world, PLAYER, &road).unwrap();
    for t in [(4, 60), (20, 60), (38, 60)] {
        let cmd = SimCommand::BuildStation { tile: t };
        s.sim.apply(&s.world, PLAYER, &cmd).unwrap();
    }
    for t in [(30, 60), (34, 60)] {
        let cmd = SimCommand::BuildTruckStop { tile: t };
        s.sim.apply(&s.world, PLAYER, &cmd).unwrap();
    }
    let ids: Vec<_> = s.sim.stations.iter().map(|st| st.id).collect();
    let (a, b, c) = (ids[0], ids[1], ids[2]);
    let buy = SimCommand::BuyBus {
        route: RouteSpec::Stops(vec![a, b]),
    };
    s.sim.apply(&s.world, PLAYER, &buy).unwrap();
    for stops in [vec![a, c], vec![ids[3], ids[4]]] {
        let cmd = SimCommand::CreateRoute { stops };
        s.sim.apply(&s.world, PLAYER, &cmd).unwrap();
    }
    let (first, second, trucks) = (s.sim.routes[0].id, s.sim.routes[1].id, s.sim.routes[2].id);
    let bus = s.sim.vehicles[0].id;
    s.selected = Some(Selection::Vehicle(bus));

    // The inspector's button opens the picker, which lists only bus routes.
    assert_eq!(s.do_action(Action::MoveRoute), None);
    assert_eq!(s.window, Some(pick_route(bus)));
    let l = Layout::new(g.view_w, g.view_h, &g.settings);
    let on_sheet = |g: &mut Game, c: Click| {
        let sheet = play(g).sheet(&l).unwrap();
        (sheet.rect.0..sheet.rect.0 + sheet.rect.2)
            .step_by(4)
            .flat_map(|x| {
                (sheet.rect.1..sheet.rect.1 + sheet.rect.3)
                    .step_by(4)
                    .map(move |y| (x, y))
            })
            .find(|&(x, y)| sheet.click_at(x as f32, y as f32) == Some(c))
    };
    assert!(
        on_sheet(&mut g, Click::MoveTo(first)).is_none(),
        "already on it"
    );
    assert!(
        on_sheet(&mut g, Click::MoveTo(trucks)).is_none(),
        "not for buses"
    );
    let (x, y) = on_sheet(&mut g, Click::MoveTo(second)).expect("the other bus route");
    g.mouse_move(x as f32, y as f32);
    g.mouse_button(true);
    g.mouse_button(false);
    let s = play(&mut g);
    assert_eq!(s.sim.vehicle(bus).unwrap().line, second);
    assert_eq!(s.sim.vehicle(bus).unwrap().route, vec![a, c]);
    assert!(
        matches!(s.window, Some(Window::Assets { moving: None, .. })),
        "back to the list"
    );

    // A refusal (a truck route, as an outside caller might send) is shown and
    // changes nothing.
    s.window = Some(pick_route(bus));
    let msg = s.window_click(Click::MoveTo(trucks));
    assert_eq!(msg.as_deref(), Some("BUS 1 NEEDS BUS STOPS"));
    assert_eq!(s.sim.vehicle(bus).unwrap().line, second);

    // The Assets list's route button opens the picker too.
    s.window = Some((WindowKind::Assets.def().open)(s));
    assert!(on_sheet(&mut g, Click::PickRoute(bus)).is_some());
    let s = play(&mut g);
    s.window_click(Click::PickRoute(bus));
    assert_eq!(s.window, Some(pick_route(bus)));
    s.window_click(Click::CancelMove);
    assert!(matches!(
        s.window,
        Some(Window::Assets { moving: None, .. })
    ));

    // Full load in the timetable: toggled on the saved route, shown lit.
    s.window = Some(Window::Timetable(Timetable::open(&s.sim, second)));
    assert!(s.window_click(Click::WaitFull(0)).is_some());
    assert!(s.sim.route(second).unwrap().order(0).wait_full);
    assert!(
        s.inspector()
            .unwrap()
            .rows
            .iter()
            .any(|r| r.1.ends_with("(FULL LOAD)"))
    );
    s.window_click(Click::WaitFull(0));
    assert!(!s.sim.route(second).unwrap().order(0).wait_full);
    // Not while the draft has unsaved edits.
    s.window_click(Click::MoveUp(1));
    assert_eq!(
        s.window_click(Click::WaitFull(0)).as_deref(),
        Some("SAVE THE ROUTE FIRST")
    );
    assert!(s.sim.route(second).unwrap().orders.is_empty());
}

#[test]
fn rail_tool_lays_curving_track_and_the_bulldozer_lifts_it() {
    let mut g = flat_game();
    tap(&mut g, Key::Tool(3));
    assert_eq!(play(&mut g).tools.tool, Tool::Rail);
    // An open patch of the flat world, away from towns.
    let s = play(&mut g);
    let a = (2..s.sim.size - 12)
        .flat_map(|z| (2..s.sim.size - 12).map(move |x| (x, z)))
        .find(|&(x, z)| (0..10).all(|j| (0..10).all(|i| s.sim.tile_use((x + i, z + j)).is_empty())))
        .unwrap();
    // Drag east and a little south: a straight and a diagonal run.
    s.hover = Some(a);
    s.tool_press();
    s.hover = Some((a.0 + 6, a.1 + 2));
    let p = s.preview().unwrap();
    assert!(p.ok && p.detail.starts_with('$'), "{p:?}");
    assert_eq!(p.tiles.len(), 7);
    assert!(s.ghost().is_some_and(|m| !m.vertices.is_empty()));
    s.tool_release();
    assert!(s.sim.rail.has((a.0 + 6, a.1 + 2)));
    assert_eq!(s.tools.anchor, Some((a.0 + 6, a.1 + 2)));
    // Continue: the next segment must leave without a sharp turn, so the
    // tool picks the line that fits (diagonal on, then straight).
    click_tile(&mut g, (a.0 + 8, a.1 + 6));
    let s = play(&mut g);
    assert!(
        s.sim.rail.has((a.0 + 8, a.1 + 6)),
        "{:?}",
        s.sim.rail.links((a.0 + 6, a.1 + 2))
    );
    let tiles = s.sim.rail.tiles().count();
    assert_eq!(tiles, 7 + 4);
    // Finish, then bulldoze the first run.
    click_tile(&mut g, (a.0 + 8, a.1 + 6));
    assert_eq!(play(&mut g).tools.anchor, None);
    let money = play(&mut g).sim.company(PLAYER).money;
    tap(&mut g, Key::Tool(4));
    let s = play(&mut g);
    s.hover = Some(a);
    s.tool_press();
    s.hover = Some((a.0 + 2, a.1 + 2));
    assert_eq!(s.preview().unwrap().title, "REMOVE TRACK");
    s.tool_release();
    // The first run went diagonal first; the L hit both its ends, and the
    // tile between, left with no links, went too.
    assert!(!s.sim.rail.has(a) && !s.sim.rail.has((a.0 + 2, a.1 + 2)));
    assert!(!s.sim.rail.has((a.0 + 1, a.1 + 1)));
    assert!(s.sim.rail.has((a.0 + 3, a.1 + 2)));
    assert!(s.sim.company(PLAYER).money < money, "removal costs");
}

#[test]
fn rail_tool_plans_round_what_is_in_the_way() {
    let mut g = flat_game();
    tap(&mut g, Key::Tool(3));
    let s = play(&mut g);
    let a = (2..s.sim.size - 12)
        .flat_map(|z| (2..s.sim.size - 12).map(move |x| (x, z)))
        .find(|&(x, z)| (0..10).all(|j| (0..10).all(|i| s.sim.tile_use((x + i, z + j)).is_empty())))
        .unwrap();
    // A rival's short line across the way.
    let wall = (a.1 + 2..a.1 + 6).map(|z| (a.0 + 4, z)).collect();
    let cmd = crate::sim::command::Command::BuildTrack {
        path: wall,
        kind: Default::default(),
    };
    s.sim.ensure_company(1);
    s.sim.apply(&s.world, 1, &cmd).unwrap();
    s.hover = Some((a.0, a.1 + 4));
    s.tool_press();
    s.hover = Some((a.0 + 8, a.1 + 4));
    let p = s.preview().unwrap();
    assert!(p.ok, "{p:?}");
    let blocked = |t: (u32, u32)| t.0 == a.0 + 4 && (a.1 + 2..a.1 + 6).contains(&t.1);
    assert!(p.tiles.iter().all(|&(t, _)| !blocked(t)), "a detour: {p:?}");
    s.tool_release();
    assert!(s.sim.rail.owner((a.0 + 8, a.1 + 4)) == Some(PLAYER));
}

#[test]
fn long_rail_drag_defers_the_detour_until_release() {
    let mut g = Game::new();
    g.start_world(Terrain::Flat, 1, 1, 0, 0, crate::sim::Difficulty::Normal);
    tap(&mut g, Key::Tool(3));
    let s = play(&mut g);
    s.sim.towns.clear();
    s.sim.industries.clear();
    s.sim.houses.clear();
    s.sim.after_load();
    s.sim.company_mut(PLAYER).money = 50_000_000;
    s.sim.ensure_company(1);
    let barrier = crate::sim::command::Command::BuildTrack {
        path: (0..=150).map(|z| (128, z)).collect(),
        kind: Default::default(),
    };
    s.sim.apply(&s.world, 1, &barrier).unwrap();
    s.camera.zoom = 0.13;

    let (start, end) = ((50, 30), (200, 30));
    s.hover = Some(start);
    s.tool_press();
    s.hover = Some(end);
    let preview = s.preview().unwrap();
    assert_eq!(preview.detail, "RELEASE TO SEARCH FOR A DETOUR");
    assert!(
        preview
            .tiles
            .iter()
            .all(|&(_, tint)| tint == tools::NEUTRAL_TINT)
    );
    assert!(s.ghost().is_some_and(|mesh| mesh.vertices.is_empty()));

    s.tool_release();
    assert_eq!(s.tools.anchor, Some(end));
    assert_eq!(s.sim.rail.owner(end), Some(PLAYER));
    assert_eq!(s.sim.rail.owner((128, 30)), Some(1));
}

/// A flat world with a rail line between two stations, for the train UI.
fn rail_game() -> (
    Game,
    crate::sim::stations::StationId,
    crate::sim::stations::StationId,
) {
    use crate::sim::command::Command;
    use crate::sim::rail::TrackKind;
    use crate::sim::stations::PlatformSpec;
    let mut g = flat_game();
    g.set_view(1280.0, 720.0);
    let s = play(&mut g);
    s.sim.towns.clear();
    s.sim.industries.clear();
    s.sim.houses.clear();
    s.sim.after_load();
    s.sim.company_mut(PLAYER).money = 50_000_000;
    let path = (20..=120).map(|x| (x, 60)).collect();
    let cmds = [
        Command::BuildTrack {
            path,
            kind: TrackKind::Heavy,
        },
        Command::BuildRailStation {
            runs: vec![PlatformSpec {
                from: (24, 60),
                to: (37, 60),
            }],
            station: None,
        },
        Command::BuildRailStation {
            runs: vec![PlatformSpec {
                from: (100, 60),
                to: (113, 60),
            }],
            station: None,
        },
    ];
    for c in cmds {
        s.sim.apply(&s.world, PLAYER, &c).unwrap();
    }
    let (a, b) = (s.sim.stations[0].id, s.sim.stations[1].id);
    (g, a, b)
}

#[test]
fn signals_are_placed_and_taken_away_by_dragging_along_the_track() {
    let (mut g, _, _) = rail_game();
    tap(&mut g, Key::Tool(3));
    // The rail menu: track, station, then the two signals.
    for _ in 0..2 {
        tap(&mut g, Key::Tool(3));
    }
    let s = play(&mut g);
    assert_eq!(s.tools.tool, Tool::BlockSignal);
    s.hover = Some((60, 60));
    s.tool_press();
    s.hover = Some((62, 60));
    let p = s.preview().unwrap();
    assert!(p.ok && p.detail.starts_with('$'), "{p:?}");
    assert!(p.title.contains("EAST"), "{}", p.title);
    assert!(s.ghost().is_some_and(|m| !m.vertices.is_empty()));
    s.tool_release();
    let node = ((61, 60), crate::sim::rail::Dir8::E);
    assert_eq!(
        s.sim.rail.signal(node),
        Some(crate::sim::rail::SignalKind::Block)
    );
    // The same drag again takes it away; the path tool swaps the kind.
    s.hover = Some((60, 60));
    s.tool_press();
    s.hover = Some((61, 60));
    assert!(s.preview().unwrap().title.starts_with("TAKE AWAY"));
    s.tool_release();
    assert_eq!(s.sim.rail.signal(node), None);
    tap(&mut g, Key::Tool(3));
    let s = play(&mut g);
    assert_eq!(s.tools.tool, Tool::PathSignal);
    s.hover = Some((60, 60));
    s.tool_press();
    s.hover = Some((61, 60));
    s.tool_release();
    assert_eq!(
        s.sim.rail.signal(node),
        Some(crate::sim::rail::SignalKind::Path)
    );
    // A click that goes nowhere says what to do.
    s.hover = Some((70, 60));
    s.tool_press();
    assert!(s.tool_release().unwrap().contains("DRAG"));
    let mut canvas = Canvas::new(1280, 720);
    g.draw(&mut canvas);
}

#[test]
fn a_train_is_bought_from_the_timetable_and_inspected() {
    use crate::sim::rail::CarKind;
    let (mut g, a, b) = rail_game();
    let s = play(&mut g);
    s.sim
        .apply(
            &s.world,
            PLAYER,
            &crate::sim::command::Command::CreateRoute { stops: vec![a, b] },
        )
        .unwrap();
    tap(&mut g, Key::T);
    let l = Layout::new(g.view_w, g.view_h, &g.settings);
    let click = |g: &mut Game, c: Click| {
        let sheet = play(g).sheet(&l).unwrap();
        let (x, y) = (sheet.rect.0..sheet.rect.0 + sheet.rect.2)
            .step_by(2)
            .flat_map(|x| {
                (sheet.rect.1..sheet.rect.1 + sheet.rect.3)
                    .step_by(2)
                    .map(move |y| (x, y))
            })
            .find(|&(x, y)| sheet.click_at(x as f32, y as f32) == Some(c))
            .unwrap_or_else(|| panic!("{c:?} not on screen"));
        g.mouse_move(x as f32, y as f32);
        g.mouse_button(true);
        g.mouse_button(false);
    };
    click(&mut g, Click::BuildTrain);
    click(&mut g, Click::AddCar(CarKind::Coach));
    click(&mut g, Click::RemoveCar(0));
    let mut canvas = Canvas::new(1280, 720);
    g.draw(&mut canvas);
    click(&mut g, Click::BuyTrain);
    let s = play(&mut g);
    assert_eq!(s.sim.vehicles.len(), 1);
    let v = &s.sim.vehicles[0];
    assert_eq!(v.train.as_ref().unwrap().cars.len(), 2);
    let id = v.id;
    // Too many cars is refused by the sim, shown by the sheet, not bought.
    s.selected = Some(Selection::Vehicle(id));
    let i = s.inspector().unwrap();
    let has = |k: &str| i.rows.iter().any(|(l, _)| l.contains(k));
    assert!(
        has("SPEED") && has("LENGTH") && has("COACH"),
        "{:?}",
        i.rows
    );
    assert!(i.actions.contains(&Action::CloneBus));
    // Add one like it: the one platform is taken, which the sim says.
    let msg = s.do_action(Action::CloneBus).unwrap();
    assert!(msg.contains("PLATFORM"), "{msg}");
    // The station shows its platforms.
    s.selected = Some(Selection::Station(a));
    let i = s.inspector().unwrap();
    assert!(i.rows.iter().any(|(l, v)| l == "PLATFORMS" && v == "1"));
    assert!(i.rows.iter().any(|(_, v)| v.contains("14 TILES")));
    g.draw(&mut canvas);
}

#[test]
fn monorail_tool_crosses_a_road_and_a_monorail_is_bought_in_the_timetable() {
    use crate::sim::command::Command;
    use crate::sim::rail::TrackKind;
    use crate::sim::stations::PlatformSpec;
    let mut g = flat_game();
    g.set_view(1280.0, 720.0);
    let s = play(&mut g);
    s.sim.towns.clear();
    s.sim.industries.clear();
    s.sim.houses.clear();
    s.sim.after_load();
    s.sim.company_mut(PLAYER).money = 50_000_000;
    let road = (50..=70).map(|z| (60, z)).collect();
    s.sim
        .apply(&s.world, PLAYER, &Command::BuildRoad { path: road })
        .unwrap();
    // The monorail tool: drag along z=60 across the road at x=60.
    tap(&mut g, Key::Tool(3));
    let s = play(&mut g);
    s.tools.tool = Tool::Monorail;
    s.hover = Some((24, 60));
    s.tool_press();
    s.hover = Some((100, 60));
    let p = s.preview().unwrap();
    assert!(p.ok && p.detail.starts_with('$'), "{p:?}");
    assert!(p.title.starts_with("MONORAIL"), "{}", p.title);
    assert!(s.ghost().is_some_and(|m| !m.vertices.is_empty()));
    s.tool_release();
    assert_eq!(s.sim.tile_use((60, 60)).rail, Some(TrackKind::Monorail));
    assert!(s.sim.tile_use((60, 60)).road);
    // Two stations and a route, then the buy flow.
    for (from, to) in [((26, 60), (37, 60)), ((84, 60), (95, 60))] {
        s.sim
            .apply(
                &s.world,
                PLAYER,
                &Command::BuildRailStation {
                    runs: vec![PlatformSpec { from, to }],
                    station: None,
                },
            )
            .unwrap();
    }
    let (a, b) = (s.sim.stations[0].id, s.sim.stations[1].id);
    s.sim
        .apply(
            &s.world,
            PLAYER,
            &Command::CreateRoute { stops: vec![a, b] },
        )
        .unwrap();
    tap(&mut g, Key::T);
    let l = Layout::new(g.view_w, g.view_h, &g.settings);
    let click = |g: &mut Game, c: Click| {
        let sheet = play(g).sheet(&l).unwrap();
        let (x, y) = (sheet.rect.0..sheet.rect.0 + sheet.rect.2)
            .step_by(2)
            .flat_map(|x| {
                (sheet.rect.1..sheet.rect.1 + sheet.rect.3)
                    .step_by(2)
                    .map(move |y| (x, y))
            })
            .find(|&(x, y)| sheet.click_at(x as f32, y as f32) == Some(c))
            .unwrap_or_else(|| panic!("{c:?} not on screen"));
        g.mouse_move(x as f32, y as f32);
        g.mouse_button(true);
        g.mouse_button(false);
    };
    click(&mut g, Click::BuildTrain);
    let mut canvas = Canvas::new(1280, 720);
    g.draw(&mut canvas);
    click(&mut g, Click::BuyTrain);
    let s = play(&mut g);
    let v = s.sim.vehicles.last().unwrap();
    let t = v.train.as_ref().unwrap();
    assert_eq!(t.track(), TrackKind::Monorail);
    assert_eq!(t.cars.len(), crate::sim::rail::train::MONO_CARS);
    g.draw(&mut canvas);
}

#[test]
fn tram_track_is_laid_along_roads_and_a_tram_bought_from_the_timetable() {
    use crate::sim::command::Command;
    use crate::sim::rail::TrackKind;
    let mut g = flat_game();
    g.set_view(1280.0, 720.0);
    let s = play(&mut g);
    s.sim.towns.clear();
    s.sim.industries.clear();
    s.sim.houses.clear();
    s.sim.after_load();
    s.sim.company_mut(PLAYER).money = 50_000_000;
    let road: Vec<_> = (20..=70).map(|x| (x, 60)).collect();
    let cmds = [
        Command::BuildRoad { path: road },
        Command::BuildStation { tile: (30, 60) },
        Command::BuildStation { tile: (60, 60) },
    ];
    for c in cmds {
        s.sim.apply(&s.world, PLAYER, &c).unwrap();
    }
    let (a, b) = (s.sim.stations[0].id, s.sim.stations[1].id);
    // The tram tool is last in the rail menu, after the monorail's.
    for _ in 0..6 {
        tap(&mut g, Key::Tool(3));
    }
    let s = play(&mut g);
    assert_eq!(s.tools.tool, Tool::Tram);
    // Off the road it says why.
    s.hover = Some((40, 50));
    assert!(s.preview().unwrap().detail.contains("ROADS"));
    s.hover = Some((22, 60));
    s.tool_press();
    s.hover = Some((68, 60));
    let p = s.preview().unwrap();
    assert!(p.ok && p.detail.starts_with('$'), "{p:?}");
    assert!(s.ghost().is_some_and(|m| !m.vertices.is_empty()));
    s.tool_release();
    assert_eq!(s.sim.rail.kind((40, 60)), Some(TrackKind::Tram));
    assert!(s.sim.roads.has((40, 60)), "the road stays");
    // The timetable offers a tram for a route of stops on the track.
    s.sim
        .apply(
            &s.world,
            PLAYER,
            &Command::CreateRoute { stops: vec![a, b] },
        )
        .unwrap();
    tap(&mut g, Key::T);
    let l = Layout::new(g.view_w, g.view_h, &g.settings);
    let sheet = play(&mut g).sheet(&l).unwrap();
    let (x, y) = (sheet.rect.0..sheet.rect.0 + sheet.rect.2)
        .step_by(2)
        .flat_map(|x| {
            (sheet.rect.1..sheet.rect.1 + sheet.rect.3)
                .step_by(2)
                .map(move |y| (x, y))
        })
        .find(|&(x, y)| sheet.click_at(x as f32, y as f32) == Some(Click::BuyTram))
        .expect("BUY TRAM is on the sheet");
    g.mouse_move(x as f32, y as f32);
    g.mouse_button(true);
    g.mouse_button(false);
    let s = play(&mut g);
    let v = s.sim.vehicles.last().unwrap();
    assert_eq!(v.kind(), crate::sim::vehicles::VehicleKind::Tram);
    // Its inspector and "add one like it" work.
    let id = v.id;
    s.selected = Some(Selection::Vehicle(id));
    let i = s.inspector().unwrap();
    assert!(
        i.rows.iter().any(|(l, _)| l.contains("TRAM")),
        "{:?}",
        i.rows
    );
    let mut canvas = Canvas::new(1280, 720);
    g.draw(&mut canvas);
}

#[test]
fn the_industries_window_lists_industry_and_a_click_jumps_to_it() {
    use crate::sim::industry::IndustryKind;
    let mut g = flat_game();
    g.set_view(1280.0, 720.0);
    let s = play(&mut g);
    s.sim.industries.clear();
    s.sim.after_load();
    s.sim.add_industry(IndustryKind::Farm, (30, 40));
    let id = s.sim.industries[0].id;
    tap(&mut g, Key::I);
    assert!(matches!(
        play(&mut g).window,
        Some(Window::Industries { .. })
    ));
    let mut canvas = Canvas::new(1280, 720);
    g.draw(&mut canvas);
    let l = Layout::new(1280.0, 720.0, &Settings::default());
    let sheet = play(&mut g).sheet(&l).unwrap();
    let (x, y) = (sheet.rect.0..sheet.rect.0 + sheet.rect.2)
        .step_by(4)
        .flat_map(|x| {
            (sheet.rect.1..sheet.rect.1 + sheet.rect.3)
                .step_by(4)
                .map(move |y| (x, y))
        })
        .find(|&(x, y)| sheet.click_at(x as f32, y as f32) == Some(Click::Industry(id)))
        .expect("the farm's row");
    g.mouse_move(x as f32, y as f32);
    g.mouse_button(true);
    g.mouse_button(false);
    let s = play(&mut g);
    assert_eq!(s.selected, Some(Selection::Industry(id)));
    assert!(s.window.is_none());
    assert!(
        (s.camera.x - 33.0).abs() < 4.0,
        "the camera went to the farm"
    );
    // The inspector shows the service status.
    let rows = s.inspector().unwrap().rows;
    assert!(rows.iter().any(|(k, v)| k == "STATUS" && v == "NOT SERVED"));
}

fn pending(
    kind: crate::debug::CrashKind,
    name: &str,
) -> (crate::debug::Pending, std::path::PathBuf) {
    let path = std::env::temp_dir().join(format!("sim-crash-ui-{name}-{}.txt", std::process::id()));
    std::fs::write(&path, "report").unwrap();
    let p = crate::debug::Pending {
        path: path.clone(),
        text: "report".into(),
        kind,
        summary: "panicked at src/x.rs:1: boom".into(),
    };
    (p, path)
}

fn crash_game(kind: crate::debug::CrashKind, name: &str) -> (Game, std::path::PathBuf) {
    let (p, path) = pending(kind, name);
    let mut g = Game::new();
    g.screen = Screen::CrashReport(CrashScreen::new(p));
    (g, path)
}

fn wait_for_send(g: &mut Game) {
    for _ in 0..200 {
        g.update(0.016);
        if !matches!(&g.screen, Screen::CrashReport(c) if matches!(c.state, CrashState::Sending(_)))
        {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("send never finished");
}

#[test]
fn crash_screen_sends_and_shows_the_report_id() {
    let (mut g, path) = crash_game(crate::debug::CrashKind::Panic, "send");
    g.can_send = true;
    g.send = |_| Ok("abc123".into());
    let mut canvas = Canvas::new(1280, 720);
    g.draw(&mut canvas);
    assert!(lit(&canvas) > 0);
    tap(&mut g, Key::Enter); // SEND
    wait_for_send(&mut g);
    let Screen::CrashReport(c) = &g.screen else {
        panic!("still on the crash screen")
    };
    assert!(c.lines(true).iter().any(|l| l.contains("abc123")));
    g.draw(&mut canvas);
    tap(&mut g, Key::Enter); // CONTINUE
    assert!(matches!(g.screen, Screen::Main { .. }));
    let _ = std::fs::remove_file(path);
}

#[test]
fn crash_screen_offers_retry_after_a_failed_send() {
    let (mut g, path) = crash_game(crate::debug::CrashKind::Panic, "retry");
    g.can_send = true;
    g.send = |_| Err("offline".into());
    tap(&mut g, Key::Enter);
    wait_for_send(&mut g);
    let Screen::CrashReport(c) = &g.screen else {
        panic!("still on the crash screen")
    };
    assert!(
        c.lines(true)
            .iter()
            .any(|l| l == "COULD NOT SEND, SAVED ON THIS COMPUTER")
    );
    assert_eq!(c.choices(true)[0], Choice::Retry);
    g.send = |_| Ok("second".into());
    tap(&mut g, Key::Enter); // RETRY
    wait_for_send(&mut g);
    assert!(matches!(&g.screen, Screen::CrashReport(c) if matches!(c.state, CrashState::Sent(_))));
    let _ = std::fs::remove_file(path);
}

#[test]
fn crash_screen_not_now_never_and_discard() {
    use crate::debug::{Consent, CrashKind};
    let (mut g, path) = crash_game(CrashKind::Panic, "choices");
    tap(&mut g, Key::Escape); // NOT NOW keeps the file
    assert!(matches!(g.screen, Screen::Main { .. }) && path.exists());
    assert_eq!(g.consent, Consent::Ask);

    let (mut g, path) = crash_game(CrashKind::Panic, "never");
    tap(&mut g, Key::Down); // NEVER ASK (no SEND in this build)
    tap(&mut g, Key::Enter);
    assert!(matches!(g.screen, Screen::Main { .. }));
    assert_eq!(g.consent, Consent::Never);
    assert!(path.exists());

    let (mut g, path) = crash_game(CrashKind::Panic, "discard");
    tap(&mut g, Key::Up); // wraps to DISCARD
    tap(&mut g, Key::Enter);
    assert!(matches!(g.screen, Screen::Main { .. }));
    assert!(!path.exists(), "the report file is gone");
}

#[test]
fn crash_screen_without_a_dsn_does_not_offer_send() {
    use crate::debug::CrashKind;
    let (g, path) = crash_game(CrashKind::OutOfMemory, "nosend");
    let Screen::CrashReport(c) = &g.screen else {
        panic!()
    };
    assert!(!g.can_send);
    assert!(!c.choices(g.can_send).contains(&Choice::Send));
    let lines = c.lines(g.can_send);
    assert!(lines[0].contains("4 GIB"), "names the memory limit");
    assert!(lines.iter().any(|l| l.contains("CANNOT SEND")));
    let _ = std::fs::remove_file(path);
}

#[test]
fn settings_crash_rows_cycle_consent_and_confirm_delete() {
    use crate::debug::Consent;
    let mut g = Game::new();
    tap(&mut g, Key::Down);
    tap(&mut g, Key::Down);
    tap(&mut g, Key::Enter); // Settings
    for _ in 0..FIELDS.len() {
        tap(&mut g, Key::Down);
    }
    assert_eq!(g.consent, Consent::Ask);
    tap(&mut g, Key::Right);
    assert_eq!(g.consent, Consent::Always);
    tap(&mut g, Key::Enter);
    assert_eq!(g.consent, Consent::Never);
    tap(&mut g, Key::Left);
    assert_eq!(g.consent, Consent::Always);
    tap(&mut g, Key::Down); // DELETE CRASH DATA
    tap(&mut g, Key::Enter);
    assert!(g.confirm_delete, "first press asks to confirm");
    tap(&mut g, Key::Up); // moving away cancels
    assert!(!g.confirm_delete);
    tap(&mut g, Key::Down);
    tap(&mut g, Key::Enter);
    tap(&mut g, Key::Enter);
    assert!(!g.confirm_delete);
    assert!(
        g.status
            .as_ref()
            .is_some_and(|(m, _)| m.contains("DELETED"))
    );
    let mut canvas = Canvas::new(1280, 720);
    g.draw(&mut canvas);
    assert!(lit(&canvas) > 0);
}

#[test]
fn opening_the_crash_screen_marks_the_report_shown() {
    let (p, path) = pending(crate::debug::CrashKind::Panic, "shown");
    let marker = std::path::PathBuf::from(format!("{}.shown", path.display()));
    let _ = std::fs::remove_file(&marker);
    let screen = crash::open(p);
    assert!(matches!(screen, Screen::CrashReport(_)));
    assert!(marker.exists(), "marked so it is not offered again");
    assert!(path.exists(), "the report itself stays");
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(marker);
}
