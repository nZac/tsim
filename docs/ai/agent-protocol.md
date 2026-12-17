# Agent protocol

How a program (such as Claude) plays a company. The protocol is the same in
both modes: one JSON object per line in, one JSON reply per line out. Code:
`src/agent.rs` (requests), `src/headless.rs`, `src/agent_server.rs`.

## Modes

**Headless** (no window; time moves only when the agent waits):

```
sim --headless [--seed HEX] [--size 0-4] [--water 0-4] [--flat] [--rivals N] [--as ID] [--difficulty easy|normal|hard]
```

Reads requests on stdin, writes replies on stdout. The first line out is a
hello. The agent plays company `--as` (default 1, a rival; 0 is the player's
company, which sits idle). The default is one rival company. The difficulty (default normal) is in the
hello and in `observe`'s `difficulty`; it changes costs, pay, starting cash,
bankruptcy tolerance and the rivals (`docs/ai/economy.md`).

**Live** (an agent plays a rival in the game you are watching or playing):

```
sim --new-world --agent-port 7841 [--agent-company 1]
```

Listens on 127.0.0.1 only. Requests are handled between frames; time runs at
the game's speed, so `wait` answers once that many game days have passed (never
while paused). Several connections may share the company.

## Replies

```json
{"ok": true, "data": {...}}
{"ok": false, "error": "NEEDS A STRAIGHT ROAD AT 12,40", "data": {"tile": [12, 40]}}
```

## Requests

| op | fields | answer |
|---|---|---|
| `observe` | | date, your money and books (this year, last year, last 6 months' net), every company's totals, every town (centre, radius, population, riders last month, your/rival stop counts), your stops in full, rival stops' positions, your buses, the latest news id, the price list |
| `map` | `x`, `z`, `w`, `h` (max 128) | ASCII map with coordinate rulers, plus the legend |
| `quote` | `command` | `cost` (negative = refund) or the refusal; changes nothing |
| `do` | `command` | `cost`, `money`, and `station` / `vehicle` id when one was made |
| `plan_road` | `from`, `to` ([x, z]) | a buildable `path` that reuses existing road where it can, `tiles`, `new_tiles`, `cost` |
| `route` | `from`, `to` | whether buses can drive between the tiles now, and how far |
| `news` | `since` (id) | news items after that id |
| `wait` | `days` (1–365) | after the days pass: date, money, bankrupt, news meanwhile |
| `help` | | this list, the commands and the rules |

### Map legend

`~` water, `.` land, `^` too steep for road, `#` town road, `=` your road,
`r` rival road, `h` house, `H` big house (60+ people), `S` your stop,
`s` rival stop, `*` town centre. Rows are z (north at top), columns x.

## Commands

The same commands the player's tools send (`src/sim/command.rs`):

```json
{"type": "build_road", "path": [[10, 4], [11, 4], [12, 4]]}
{"type": "remove_road", "tiles": [[11, 4]]}
{"type": "build_station", "tile": [12, 4]}
{"type": "remove_station", "station": 3}
{"type": "demolish_house", "tile": [14, 6]}
{"type": "build_truck_stop", "tile": [20, 9]}
{"type": "buy_truck", "route": 2, "cargo": "ore"}
{"type": "buy_train", "route": [4, 7], "cars": ["coach", "coach", {"wagon": "ore"}]}
{"type": "create_route", "stops": [1, 2]}
{"type": "edit_route", "route": 1, "stops": [1, 2, 3]}
{"type": "delete_route", "route": 1}
{"type": "buy_bus", "route": 1}
{"type": "buy_bus", "route": [1, 2]}
{"type": "sell_bus", "vehicle": 1}
{"type": "set_route", "vehicle": 1, "route": 2}
{"type": "build_track", "path": [[10, 4], [11, 4], [12, 5]]}
{"type": "remove_track", "tiles": [[11, 4]]}
```

Track paths step to any of the eight neighbours and turn at most 45 degrees
per tile; see `docs/ai/rail.md`. The map does not show track yet.

A **route** is a numbered list of your stops; vehicles are assigned to one and
drive its stops in order, round and round. Editing a route changes every
vehicle on it. Where a command takes `route`, a number is a route id and a
list is stops (your route with exactly those stops, made if there is none).
A route can be deleted once it has no vehicles.

**Freight.** `observe` lists `industries` (kind, tile, size, what each
`produces` and `accepts`, monthly figures). A truck stop gets the cargo made by
industry within its catchment and delivers to industry there that accepts it;
each of your stations shows `kind`, `gets`, `takes` and `cargo_waiting`. A
truck route is truck stops only; `buy_truck` needs a cargo that one stop gets
and another takes. Chains: farm → food → depot; mine → ore → smelter → steel →
factory → goods → depot. Depots stand in towns (map letter `D`); food and
goods delivered there help the town grow. `observe` lists them under
`my_routes`; each vehicle's `route` is its route id and `stops` the stops.

Road paths are adjacent tiles in order; existing road along the way is free.
Stops go on a straight piece of road (anyone's) and gather passengers from
houses in the 7×7 square around them, but only while one of your buses calls.
A route needs two or more of your stops joined by road. Demolishing a house
costs money and public opinion (`me.public_opinion`); below `prices.opinion_low`
fewer people ride your buses (`me.ridership_pct`). Opinion recovers a point a
month.

## A first game

1. `observe`; pick two big towns close together.
2. `plan_road` between their centres, then `do` a `build_road` with the path.
3. `map` around each centre; `do` `build_station` on straight street tiles
   near the middle (the most `h`/`H` in the 7×7 square).
4. `do` `buy_bus` with the two stop ids; add a second bus when stops show many
   waiting.
5. `wait` 30 days, `observe`, repeat. Watch `my_vehicles[].profit_this_year`
   and sell buses that lose money.
