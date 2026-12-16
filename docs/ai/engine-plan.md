# Engine plan: time, money, roads, towns, buses, rivals

Generated plan for the "Wheels" milestone. Each numbered step is one commit, so
the work can be reviewed in order.

## Core decision: a fixed-tick simulation, separate from rendering

Yes, the engine should tick independently of rendering. The simulation lives in
`src/sim/` and knows nothing about windows, the GPU or the UI:

- `Sim::step()` advances the world by exactly one **tick**. Same state plus the
  same commands always gives the same result (own seeded RNG, no wall clock),
  which is what makes saves, tests, replays, AI play and later multiplayer work.
- The game loop keeps a time accumulator: each frame adds `dt * speed` and runs
  as many whole ticks as fit (capped so a slow frame can't spiral). Rendering
  runs at whatever frame rate the machine manages and interpolates vehicle
  positions between the last two ticks, so motion is smooth at any FPS.
- Everything that changes the world goes through one `Command` enum applied by
  `Sim::apply(company, command)`. The mouse, the built-in rivals and an external
  AI agent all use that same door, with the same costs and rules.

### Time scale

- **1 tick = 1 game hour, 24 ticks = 1 day.**
- **At 1x, 1 day = 1 real second**, so a month is ~30 s and a year ~6 minutes
  (Transport Tycoon's year is ~13 minutes; this is a bit brisker).
- Speeds: paused, 1x, 2x, 4x, 8x. Space pauses, `,` / `.` change speed.
- Calendar starts 1 Jan 1950 with real month lengths and leap years. Daily,
  monthly and yearly hooks drive passenger generation, running costs, ratings,
  town growth and the yearly books.

## Steps

1. **Clock.** `sim` module, calendar, fixed-step accumulator, speed control,
   top bar with date and speed buttons.
2. **Money.** Companies (player + rivals), `$1,000,000` start, a ledger by
   category (construction, vehicles, running costs, property, income) for this
   year and last, a Finances panel (`C`). Save format v5 stores the sim state
   as JSON; older saves load with a fresh company.
3. **Roads.** Road grid (per-tile connection bits + owner), `BuildRoad` /
   `RemoveRoad` commands with slope-aware cost, road meshes that hug the
   terrain (asphalt, kerbs, dashed centre line). Toolbar along the bottom
   (`1`–`5`). Road tool: drag to build an L-shaped run, or click, click, click
   to lay connected segments; a ghost and the price follow the cursor;
   right-click or Esc ends the chain. Bulldoze tool.
4. **Towns.** Generated with the world from the seed: names, a street grid,
   houses with population. Buildings rendered as little blocks; floating labels
   with name and population; town info panel.
5. **Stations and passengers.** Bus stops on road tiles, a catchment radius,
   daily passenger generation from the houses they cover, shared between
   competing stations by rating, ratings that fall when nobody picks up.
6. **Buses.** Buy a bus by clicking stops in order to make its route; A* over
   roads; buses drive (right-hand lane), load, unload and earn fares by
   distance and speed; running costs daily. Bus info panel (profit, load,
   route, add another bus, sell).
7. **Living world.** Town growth driven by service, news feed, bankruptcy
   (a company that stays in the red for three month-ends goes under).
8. **AI interface.** An observation (what a company can see: its own assets in
   full, towns, rivals' stations but not their books) plus an ASCII map of any
   region, and the command set, over JSON lines. Two transports: `--headless`
   (stdin/stdout, the agent controls time) and `--agent-port N` (TCP, drives a
   rival company inside the running game). This is how Claude can play.
9. **Built-in rivals.** A heuristic rival that uses exactly the observation and
   command API: connects nearby town pairs, places stops, buys buses, adds buses
   where passengers pile up. New-world option for 0–3 rivals.
10. **Docs.** How to play, the agent protocol, the developer guide.

## Starting prices (tunable, all in `sim/economy.rs`)

| Thing                  | Price                                 |
|------------------------|---------------------------------------|
| Road                   | $600 a tile, plus $400 per unit of slope |
| Remove road            | $150 a tile                           |
| Bus stop               | $5,000; $600 a year upkeep            |
| Bus                    | $30,000; $8,000 a year to run         |
| Road upkeep            | $25 a tile a year                     |
| Fare                   | $2 + $0.50 a tile, less for slow trips |

## UI principles

- Every tool shows, before you click, what will happen and what it costs; red
  when you can't afford it or it isn't allowed, with the reason.
- Shortcuts are listed in the `?` tooltip and on the toolbar buttons.
- Esc backs out one level: route in progress, then tool, then panel, then menu.
- Information is where you look: town labels in the world, a station's waiting
  passengers on its label, the date and money always on top.

## Status

All ten steps are built and committed in order on the `3d` branch: time and
clock, companies and money, roads, towns, stops and passengers, buses, town
growth with news and bankruptcy, the agent protocol, built-in rivals, docs.

Second round (from review feedback), also committed in order: the Road
button with a menu, first-class routes (`sim/routes.rs`), the Timetable and
Assets windows (`game/window.rs`), house demolition with public opinion,
industry (`sim/industry.rs`, `render/industry.rs`) and trucking
(`sim/freight.rs`).

Next candidates: built-in rivals that run trucks, loans, more vehicle types,
servicing, ratings that reward vehicle age and speed, an agent-driven rival
launched from the menu, and a balance pass on prices.
