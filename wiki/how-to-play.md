# How to Play

A bus company game. A seeded 3D world of land and sea is dotted with towns;
you build roads, stops and bus routes to carry their people, earn fares, and
compete with rival companies.

## Start

```
cargo run --release              # windowed
cargo run --release -- --fullscreen
cargo run --release -- --new-world   # skip the menus
cargo run --release -- --new-world --seed C0FFEE --size 1 --water 1 --rivals 3
```

`--size` and `--water` take a step from 0 to 4 (see the tables below). `--seed`
is hex. `--rivals` is 0 to 3.

## Menus

Use **Up/Down** (or **W/S**) and **Enter**. **Esc** goes back.

- **New World**: opens the world options (below).
- **Load World**: lists saved worlds, newest first.
- **Toggle Fullscreen**
- **Quit**

## New world options

Move with Up/Down and change values with Left/Right.

| Option   | Choices                                                       |
|----------|---------------------------------------------------------------|
| Size     | S 0.8 km, M 1.5 km, L 3.1 km (default), XL 6.1 km, 2XL 12.3 km a side; tiles are 6 m, so L is 512x512 tiles |
| Water    | 5 steps: 10%, 30%, 50%, 70%, 90% of the world is under water  |
| Seed     | Type hex digits (Backspace deletes), or Enter for a random one |
| Rivals   | None to 3 rival bus companies (default 2)                     |

The same seed, size and water setting always produce exactly the same world, so
you can share a world by sharing those three values. Worlds saved before
the 6 m grid keep their 12 m tiles when loaded. The world's ID is separate:
every new world gets its own ID, so saves never overwrite each other.

## Playing

You run **PLAYER TRANSIT**, a bus company with $300,000. It is 1950, and prices are 1950 prices. Towns are full of
people who want to travel. Build stops in them, link them with roads, run
buses between the stops, and earn a fare for every passenger you carry. Rival
companies are doing the same.

Time runs on its own: at 1x one game day passes each second. The date and the
speed buttons are top right.

### A first route

1. Pick two towns that are close together (town labels show their population).
2. **Build Road (2)**: the road button opens a menu of Build Road, Bus Stop,
   Truck Stop and New Bus; press **2** again to move along it. Drag from one town's streets to the other's, or click
   point to point; right-click ends the road. Green tiles are new road, blue
   tiles reuse existing road, and red tiles can't be built (water, buildings, too
   steep). The price shows by the cursor before you build.
3. **Bus Stop (2 2)**: click a straight piece of road near each town's centre.
   The blue square is the catchment: everyone living in it may use the stop.
   The cursor tip says how many people it covers.
4. **Timetable (T)**: click **+ New route**, click your stops in the list in
   the order buses should visit them (**Up**/**Dn**/**X** reorder and remove),
   press **Enter** to save, then **Buy bus**. The last stop leads back to the
   first. Alternatively, **New Bus (2 2 2 2)** in the road menu: click your stops
   on the map in order, then press **Enter** (or click the first stop again).
5. Watch the money float up as passengers arrive. Click the bus to see its load
   and profit; press **N** to add another bus on the same route when stops have
   many people waiting.

### Vehicle models

Buses, trucks, trains (the locomotive) and trams come in several makes, each a
trade-off against the standard one: a minibus or light truck is cheap and
small, an articulated bus or heavy hauler carries far more but is slower and
costs more to buy and run, an express model is fast but pricey, and a heavy
duty or workhorse model is slow and dear but almost never breaks down. In the
Timetable, the button above the buy buttons (for example **BUS: STANDARD**)
cycles the make your next purchase will be; its price shows on the buy button.
A vehicle that breaks down stands still for a while, and trains hold their
track while they do. Reliability is shown in the vehicle's inspector.

### How passengers and money work

- A stop gathers passengers every day from the houses in its catchment, but
  only while one of your buses calls there. Where stops overlap (yours or a
  rival's), they share the people by rating.
- A stop's **rating** rises when buses call often and falls when passengers
  wait too long. Waiting passengers give up after a while.
- Passengers pay when they get off at a different stop: more for longer trips,
  less if the trip took too long.
- **Costs** (in 1950): road about $45,000 a km ($270 a 6 m tile, more on
  slopes), a bus stop $1,500, a truck stop $5,000, a bus $16,000 and a truck
  $14,000, each costing about $10,000 a year to run, plus yearly upkeep for
  your roads ($1,000 a km) and stops ($120 each). Selling a vehicle refunds
  75% of today's price when new, 8 points less for each year of age (at least 10%).
- **Inflation**: every 1 January prices, running costs, fares and freight
  rates rise by that year's US inflation (1.3% in 1950, 7.9% in 1951, and so
  on; 3% a year after 2024). Your cash is not adjusted. The finance panel
  shows the price level against 1950.
- **Towns grow** every month, much faster where many people ride your buses
  (see Towns below).
- **Demolishing buildings**: the bulldozer (**4**) knocks down a building you
  click, to make room for a road. It costs money (in 1950, $800 to wreck it
  plus $1,500 per resident or worker to buy them out), the people leave town,
  the town council marks you down and may fine you (see Town councils), and
  **public opinion** of your company falls (3 points plus one per 15 people).
  Opinion shows in the top bar. Below 50% it turns red and fewer people ride
  your buses (down to a quarter at 0%). It recovers by a point a month, up to
  70%, or 80% while you run buses.
- **Bankruptcy**: end three months in a row with negative cash and the company
  goes bankrupt.

### Towns

Every building in a town stands on its own lot and is one of four kinds:

| Zone     | Tiers (small to large)               | Holds     |
|----------|--------------------------------------|-----------|
| Homes    | Cottage, terrace, apartment block    | Residents |
| Shops    | Shop, high street                    | Jobs      |
| Offices  | Office, office tower                 | Jobs      |
| Industry | Workshop, works                      | Jobs      |

Residents and workers both travel: a stop near offices and shops fills up as
well as one near homes. Towns want jobs in proportion to their people (shops
and works always, offices once a town has 600 people) and put new buildings
where they are wanted: shops and offices in the centre, works on the
outskirts, homes anywhere. Buildings fill up, then go up a tier when the town
is served well enough and big enough: terraces need any service (or a spot
right in the middle), apartment blocks a town of 2,500 with plenty of riders,
office towers 3,000. Old homes in the centre give way to shops and offices
when the town wants them. When a town runs out of room it lays new streets on
its grid, out from its dead ends and across from its main streets, but never
over your roads, stops or other property. Towns want food and goods too,
about one tonne a month per 20 residents plus half a tonne per shop job;
deliveries beyond that don't help them grow. Click a town to see its
buildings by zone and tier, last month's growth, what it wants most, and the
food and goods it took.

### Town councils

Every town's council rates every company from 0 to 1000; everyone starts at
500 (mediocre). Building road and stops in town costs a few points (the
noise), demolishing a building costs many (more for a full one), and a stop
left unserved for two months costs points every month. Serving the town well
earns points every month: stops with good ratings and passengers carried.
Ratings drift slowly back towards 500.

- Below 700 the council **fines** demolition, more the lower your rating.
- Below 400 (poor) it **refuses demolition** in town.
- Below 250 (very poor) it **refuses any building** in town: roads, stops.

Building outside town limits needs no permit. Rivals are rated by the same
rules, so a rival who bulldozes its way through a town gets shut out of it
too. The town panel shows your rating, what the council will let you do, and
every rival's rating; the news reports when a council refuses a company or
lets it back.

### Industry

Every world has industry as well as towns:

| Industry | Makes            | Takes          |
|----------|------------------|----------------|
| Farm     | Food             |                |
| Mine     | Ore              |                |
| Smelter  | Steel (from ore) | Ore            |
| Factory  | Goods (from steel) | Steel        |
| Depot    |                  | Food and goods |

Depots stand in towns; a town gets another for every 800 people. Farms and
mines produce every day; smelters and factories make only what is delivered to
them. Click an industry to see what it makes, how much last month, and how
much of it was carried away.

Press **I** (or the toolbar button) for the **Industries** window: one entry
for every industry, with its town, what it makes and takes, output this month
and last, stock waiting, and a status: **NOT SERVED** (no truck or train of
yours carries its cargo), **PARTLY** (less than half of last month's output
was carried, or nothing delivered yet), **SERVED**, or **NO OUTPUT** (a
smelter or factory with no input). The line under each shows the truck stops
of yours that reach it, how many routes and vehicles carry its cargo, and the
tonnes moved. Unserved producers are listed first. Click an entry to select the
industry and jump the camera to it.

### Trucking

1. **Truck Stop (2 2 2)** in the road menu: click a straight road within 3
   tiles of an industry. The cursor tip says what the stop would **get** (made
   nearby) and **take** (wanted nearby). Build one by a farm or mine, and one by
   the industry or town depot that takes its cargo, joined by road.
2. **Timetable (T)**: make a route of the two truck stops, save it, then **Buy
   … truck**. A route offers one button per cargo it can carry. Each truck
   carries one cargo, 20 tonnes at a time.
3. Cargo pays on delivery: more per tonne than a passenger, more for longer
   trips, less if slow. Ore delivered to a smelter becomes steel waiting at the
   smelter's stop; steel to a factory becomes goods; food and goods delivered
   to a depot help its town grow.

Industry output is shared among the truck stops that reach it, by rating;
what nobody picks up is lost. Bus stops and truck stops can't share a route.

### Rivals

New worlds start with rival companies (choose none to 3 on the New World
screen). They build their own roads, stops and buses, and may set up next to
your stops to take your passengers. Their stops and buses are in their colours;
the finance panel (**C**) lists every company's cash and fleet. An outside
program, such as Claude, can also play a rival: see
`docs/ai/agent-protocol.md`.

### Rail track

**Rail (3)** builds railway track. There are no trains yet; they come later.

- Drag, or click point to point, as with roads; right-click ends. Track runs
  in eight directions, diagonals included, and turns at most 45 degrees per
  tile, so a right-angle bend takes two tiles. A drag lays one straight run and
  one diagonal run; if neither way is clear, the tool plans a way around.
- A see-through preview of the track follows the cursor, with the price.
  Green tiles are new track, blue tiles your existing track, red can't be
  built (water, buildings, stops, a rival's track, too steep).
- Joining new track onto your line makes a junction. Crossing two straight
  lines at right angles makes a diamond crossing.
- Track crosses a road only straight and at right angles: a level crossing.
  It can't run along a road or end on one.
- Track costs more on slopes and has yearly upkeep per tile. The bulldozer
  (**4**) removes your track: drag over it.

### Routes

A route is a numbered list of your stops. Every bus is on one route, and
editing a route in the timetable changes every bus on it. A route can be
deleted once its buses are sold. The bus panel's **Route [T]** button opens its
route; a stop panel's **New route** starts one from that stop.

**Full load.** Each stop on a saved route has a **Full load** button in the
timetable (lit when on). A bus or truck at such a stop doesn't leave after
loading: it waits, boarding passengers or cargo as they arrive, until it is
full. Its status reads **Waiting for passengers** (or the cargo), and the
vehicle panel marks the stop **(Full load)**. It gives up and moves on if
nothing more can come: no one lives near a bus stop, or no industry in reach
of a truck stop makes its cargo (a smelter or factory that has made nothing
this month or last counts as making nothing). Use it at the pick-up end of a
route, where a full vehicle pays best; turning it off sends waiting vehicles
on their way.

**Moving a vehicle to another route.** Click the route button on a vehicle's
row in **Assets (V)**, or **Change route** in its panel. The list shows your
routes that kind of vehicle can run on; click one to move it there. It sets
off for the new route's first stop, keeping what it carries.

### Getting information

- **Assets (V)**: every route (its stops, buses and profit), every vehicle
  (its route, what it is doing, its load and profit) and every stop (waiting
  passengers, rating, routes). Click a route to open it in the timetable, a
  vehicle's route button to move it to another route, or a bus or stop to go
  to it. The mouse wheel scrolls.
- **Inspect (1)**: click a town, stop or bus for details in the panel on the
  right. Bus panels have **Follow** (the camera rides along), **Route [T]**,
  **Add one [N]**, **Change route** and **Sell [Del]**. Stop panels have **New route** and **Remove [Del]**.
- Stop labels show how many passengers are waiting.
- **Finances (C, or click your cash)**: income and costs this year and last,
  cash, prices against 1950 and last year's inflation, profit by month, and
  the company standings.
- **News (L)**: first buses into towns, new routes, towns growing past
  milestones, council fines and refusals, money warnings and yearly results. The newest item shows bottom
  left for a few seconds; click a news item to go there.

## Keys

| Input                       | Action                                    |
|-----------------------------|-------------------------------------------|
| 1 / 2 / 3 / 4               | Inspect / Road menu / Rail / Bulldoze. Pressing 2 again moves along the menu (Build Road, Bus Stop, Truck Stop, New Bus); it reopens on the one last used |
| Left click / drag           | Use the tool (Inspect: select / pan)      |
| Right click                 | Cancel: end a road or track, back out of a tool |
| Right drag                  | Pan the camera                            |
| Enter                       | Buy the bus for the route being picked    |
| N / Delete                  | Add a bus to the selected route / sell or remove the selection |
| Space                       | Pause / resume                            |
| , / .                       | Slower / faster (1x, 2x, 4x, 8x)          |
| T                           | Timetable: make and edit routes, buy buses (Enter saves) |
| V                           | Assets: all routes, vehicles and stops    |
| I                           | Industries: every industry, what it makes and takes, and how you serve it (click a row to go to it) |
| C                           | Finances                                  |
| L                           | News                                      |
| W A S D / arrow keys        | Move the camera                           |
| R / F                       | Tilt the camera up / down                 |
| Q / E                       | Rotate the world 90°                      |
| `+` / `-` / mouse wheel     | Zoom                                      |
| F5                          | Save                                      |
| F11                         | Toggle fullscreen                         |
| Esc                         | Back out one step; then the pause menu    |

The **?** button bottom left lists the shortcuts; the bug button bottom right
shows debug details about the tile under the mouse.

The pause menu offers Resume, Save, Main Menu and Quit. Saving writes
`world-<ID>.sav`, overwriting the previous save of the same world; the
companies, roads, towns, stops and buses are all saved.

## Where saves live

- Linux: `$XDG_DATA_HOME/sim` (default `~/.local/share/sim`)
- macOS: `~/Library/Application Support/sim`
- Override with the `SIM_SAVE_DIR` environment variable.
