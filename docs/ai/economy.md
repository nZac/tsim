# Economy: 1950 prices and inflation

Generated doc. What things cost, where the numbers come from, and how they
move with inflation. The numbers live in `src/sim/economy.rs`; everything a
company pays goes through `Sim::price`, `Sim::delivery_pay`,
`Sim::demolish_cost` and `Sim::resale`.

## Units

- Money is whole nominal US dollars: the dollars of the game's current year.
- Base values are 1950 dollars. Linear things (road) are per kilometre and
  turned into a per-tile price with `Sim::scale`, so they stay right if the
  metres per tile change. Everything else is per unit.
- Fares and freight rates are real 1950 rates per km times `TRAFFIC_FACTOR`
  (below), in cents (fare base) and mills, a tenth of a cent (per km).

## Base prices (1950)

| Item | Old (game units) | New (1950 $) | At 12 m/tile | Reasoning |
|---|---|---|---|---|
| Road, level | $600 / tile | $45,000 / km | $540 / tile | Federal-aid two-lane rural highways cost about $50k–100k a mile in 1950 with grading and drainage; $72k a mile is the middle |
| Road, slope extra | $400 / tile / height unit | 50% of level / height unit | $270 | Cut, fill and retaining walls; steepest buildable tile costs 2.5x |
| Road removal | $150 / tile | $6,000 / km | $72 / tile | Breaking up and hauling away pavement, a fraction of building |
| Road upkeep | $25 / tile / yr | $1,000 / km / yr | $12 / tile / yr | State highway maintenance ran about $1,000–2,000 a mile a year; urban streets more, rural less |
| Rail track, level | | $120,000 / km | $1,440 / straight tile | A 1950 single-track main line cost about $100k–150k a km with grading, ballast, sleepers and 100 lb rail. Charged by length laid: a diagonal tile is 1.41x |
| Rail, slope extra | | 50% of a level tile / height unit | $720 | Per tile getting its first track; cut and fill |
| Rail removal | | $12,000 / km | $144 / tile | Lifting rail and sleepers |
| Rail upkeep | | $2,500 / km / yr | $30 / tile / yr | Track gangs, ballast and sleeper renewal; roughly twice a road's |
| Rail station | | $25,000 building + $400,000 / km of platform | $2,400 / platform tile | Booking hall, shelters, signage, then edge, surfacing and canopy by length |
| Monorail track | | $400,000 / km | $2,400 / 6 m tile | Elevated beam on pillars, over roads; dearer than heavy rail to lay (`Price::MonoTrack`). Slope extra 30%, removal $40,000 / km, upkeep $1,500 / km / yr (cheaper than rail) |
| Monorail station | | $60,000 building + $900,000 / km of platform | $5,400 / platform tile | Elevated platform (`Price::MonoStation`, `MonoPlatform`); removal $90,000 / km |
| Platform removal | | $40,000 / km | $240 / tile | Taking up the platform; the station also pays `Stop removal` |
| Bus stop | $5,000 | $1,500 | | Sign, shelter and a paved bay |
| Truck stop | $6,000 | $5,000 | | A paved loading yard with a small dock |
| Stop removal | $1,000 | $400 | | |
| Stop upkeep | $600 / yr | $120 / yr | | Cleaning and repairs |
| Bus | $30,000 | $16,000 | | A 1950 GM "old look" 35–45 seat city bus sold for about $15k–18k |
| Bus running | $8,000 / yr | $10,000 / yr | | Drivers (about $6,000 for the hours a bus is out), fuel (about 8,000 gallons at 20c), tyres and repairs, insurance |
| Truck | $40,000 | $14,000 | | Tractor (about $9,000) plus semi-trailer (about $4,500) |
| Truck running | $10,000 / yr | $10,000 / yr | | Driver about $3,600, fuel about $2,200, repairs and tyres $2,500, insurance, licences and taxes $1,700 |
| Locomotive | | $120,000 | | A 1950 diesel-electric road switcher or freight unit cost $110-200k |
| Locomotive running | | $40,000 / yr | | Crew, fuel and servicing |
| Monorail driving car | | $150,000 | | `Price::MonoPower`; running $24,000 / yr (`MonoPowerRunning`) |
| Monorail car | | $60,000 | | `Price::Car(CarClass::Monorail)`; 80 passengers; running $2,500 / yr |
| Passenger coach | | $45,000 (60 seats) | | Running $4,000 / yr |
| Freight wagon | | $6,000 (40 t) | | Running $800 / yr |
| Resale | 60% of today's price | 75% new, minus 8 points a year, at least 10% | | Used vehicles follow today's (inflated) prices and lose value with age |
| House demolition | $2,000 + $150 / resident | $800 + $1,500 / resident | | Wrecking plus buying out the property: the 1950 median home was worth $7,354 (Census) and held 3.4 people |
| Passenger fare | $2 + 50c / tile | 10c + 1.1c / km x factor | 10c + 35c / tile | City fares were 10c; intercity coaches about 1.8c a mile |
| Freight, food | $4 + $1.20 / tile / t | $1.50 + 3.0c / t-km x factor | $1.50 + 96c / tile / t | Motor freight averaged about 5.5c a ton-mile (3.4c a tonne-km) in 1950 |
| Freight, ore | $3 + $1.00 | $1.00 + 2.0c | $1.00 + 64c | Bulk pays less |
| Freight, steel | $5 + $1.50 | $2.00 + 3.5c | $2.00 + $1.12 | |
| Freight, goods | $6 + $1.80 | $2.50 + 4.5c | $2.50 + $1.44 | Finished goods pay more |
| Starting cash | $1,000,000 | $300,000 | | A small bus or haulage firm; a first road, two stops and two buses come to about $60k |

Not demolishable: industry (no command for it). Roads and stops are priced by
what is removed (per km of road, per stop).

## `TRAFFIC_FACTOR`: why fares are multiplied

Decision D5 slows vehicles by `TIME_SCALE` (16 000) so trips take game days.
A game bus covers about 26 km a year; a real 1950 bus covered about 50 000.
With real per-year running costs and real per-km fares the bus would earn a
few dollars a year. So one passenger-km carried in the game stands for
`TRAFFIC_FACTOR = TIME_SCALE * 3 / 13` (3 692, a divisor of about 4.3) real ones. It is tied to
`TIME_SCALE` so a vehicle's yearly takings stay the same if time compression
is retuned: a busy bus takes in about $20k a year against $10k running, about
what a 1950 bus earned. The divisor was tuned with the balance check below
(4 made rivals double their money every year; 6, used right after the 6 m grid
change, left them with $0.13-0.63M by 1958). The boarding fare and loading
charges are not multiplied.

## Inflation

- `Sim::prices.inflation_bp` is the price level in basis points (10 000 =
  1950). Integer and saved, so every machine agrees.
- Each 1 January (`Sim::end_year` calls `Sim::inflate_year`) it grows by the
  US CPI-U annual average change for the year just ended, from `CPI_BP`
  (1950–2024: 1.3%, 7.9%, 1.9% ... the 1974 and 1979–80 spikes ... 2.9%).
  Years outside the table use `CPI_DEFAULT_BP` (3%). 1950 to 2025 multiplies
  prices about 13x, as the real CPI did.
- Everything priced inflates: building, removal, upkeep, vehicles, running
  costs, demolition, fares and freight. Cash and the books are not adjusted:
  money is nominal, as it was.
- Selling a vehicle pays a share of today's new price, so a bus bought in
  1950 and sold in 1960 gets 1960 dollars, less its age.
- The finance panel shows the price level ("PRICES VS 1950 x1.08") and last
  year's rate.

## Difficulty

`Sim::difficulty` (`Easy`, `Normal`, `Hard`; saved, and old saves without it
load as Normal) picks a row of the table in `src/sim/difficulty.rs`
(`Difficulty::rules`). That table is the only place a setting changes
anything; `Sim::price`, `Sim::delivery_pay`, `grow_towns`, `check_solvency`
and the rival AI read it. Percentages scale the Normal baseline with integer
maths (`difficulty::scale`), so Normal gives exactly the prices above. The
rules apply to every company alike, rivals and agents included, so Easy
makes rivals richer too; their start delay and caution offset that.

| Setting | Easy | Normal | Hard |
|---|---|---|---|
| Starting cash (every company) | $500,000 | $300,000 | $200,000 |
| Fares and freight pay | 115% | 100% | 90% |
| Building, removing, buying vehicles, demolition | 80% | 100% | 115% |
| Vehicle running costs | 85% | 100% | 110% |
| Upkeep of roads, track and stops | 70% | 100% | 125% |
| Served towns' growth (monthly building attempts) | 130% | 100% | 80% |
| Month-ends in the red before bankruptcy | 6 | 4 | 3 |
| Rivals idle for the first | 240 days | 60 days | 0 |
| Rival turn every | 10 days | 7 days | 5 days |
| Rival cash reserve | 150% | 100% | 60% |
| Waiting passengers that make a rival add a bus | 90 | 60 | 45 |
| Most buses a rival puts on a route | 4 | 6 | 8 |
| Rivals in a new game (new-world screen default) | 1 | 2 | 3 |

Choose it on the new-world screen (it also resets the rivals row to the
difficulty's default), with `--difficulty easy|normal|hard` for
`--new-world` and `--headless`. The finances panel title shows it; the
agent protocol reports it in the headless hello and in `observe`.

## Balance round (difficulty work)

Measured with `first_line_report` (a player-style first line: best town pair,
road, two stops, 2 or 4 buses, then nothing more) and `balance_report`.

- A first line costs $57-64K (the road is half or more); each bus adds about
  $13K a year net (about $23K takings less $10K running) and costs $16K, so a
  bus pays back in about 14 months and a 4-bus line in about 1.8 years.
  Prices and fares were already right, so none moved.
- Served towns more than double in three years (500 to 1,000 people); unserved
  ones grow about 30%. Growth was left alone.
- Rivals never went bankrupt and hoarded: $0.5-1.5M idle by 1958 at 26-30
  buses, with their route-building starved. Changed at Normal: add a bus at 60
  waiting (was 70), up to 6 buses a route (was 5). By 1958 rivals run 30-40
  buses (was 26-31) with $0.2-1.1M in hand (was $0.5-1.5M); none went bankrupt.
- Rivals started on day 0 while a person is still reading the map; Normal now
  gives them 60 days.
- Three months in the red ended the game with no way back (there are no
  loans); Normal now allows four.

## Balance check

`cargo test --release balance_report -- --ignored --nocapture` runs three
rivals on four worlds for eight years and prints each one's cash, buses,
yearly income and running costs.

Re-tuned after the 6 m grid change. Only `TRAFFIC_FACTOR` moved (divisor 6 to
about 4.3); no 1950 price was touched. On the 6 m grid the same trips are
twice as many tiles but the networks are sparser per square km and rivals
build slower, so fares per passenger-km had to rise to bring takings back.
Divisors 5 and 4 were tried: 5 left a rival at $0.37M on the small world, 4
pushed one to $2.5M. Cash at 1 January 1958, three rivals per world, $300,000
start, none bankrupt:

| World (seed, size) | 1953 | 1955 | 1958 | Buses 1958 |
|---|---|---|---|---|
| c0ffee, 2 | $100-221K | $328-587K | $1.0-1.5M | 26-27 |
| 7, 2 | $96-115K | $466-631K | $1.4M | 30-35 |
| 42, 3 | $269-307K | $700-819K | $1.5-1.9M | 26-29 |
| 99, 1 | $135-240K | $269-394K | $0.52-0.68M | 7-9 |

A mature network clears about $10k a bus a year (income about $22k a bus,
running about $11k at mid-1950s prices).
Under the old prices the same rivals had $2.5-4.2M by 1956.

First-line check (`cargo test --release first_line_report -- --ignored
--nocapture`): cash after each quarter for a 4-bus first line, seed c0ffee:
Easy $428K rising to $628K after three years, Normal $205K to $343K, Hard
$88K to $174K. All three stay solvent.
