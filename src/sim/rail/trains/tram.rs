//! Streetcars: trams are trains of one `CarKind::Tram` on `TrackKind::Tram`
//! track laid in a road. They share the consist, motion and reservation code;
//! this file is what differs: stops, connectivity and buying. The design
//! (and the road-sharing simplification) is in `docs/ai/rail.md` ("Trams").
//!
//! A tram calls at an ordinary road stop (`StationKind::Bus`) that has tram
//! track on its tile. There are no platforms: the stop is the tile, the tram
//! stands with its nose at the tile's centre and its body on the track behind
//! it (`tram_stops` walks that track back, round corners if need be).

use super::*;
use crate::sim::rail::step8;

/// The four ways a tram can face at a stop: along the street.
const FACINGS: [Dir8; 4] = [Dir8::N, Dir8::E, Dir8::S, Dir8::W];

impl Sim {
    /// Whether `id` is a road stop (where trams may call, if the track is
    /// there).
    pub(in crate::sim) fn is_tram_stop(&self, id: StationId) -> bool {
        self.station(id)
            .is_some_and(|s| s.kind == StationKind::Bus && s.platforms.is_empty())
    }

    /// Whether a road stop stands on tram track at tile `t` (a tram may turn
    /// round there).
    pub(super) fn tram_stop_at(&self, t: Tile) -> bool {
        self.rail.kind(t) == Some(crate::sim::rail::TrackKind::Tram)
            && self
                .stations
                .iter()
                .any(|s| s.tile == t && s.kind == StationKind::Bus)
    }

    /// The tiles behind a tram nose at `t` facing `heading`, `need` of them
    /// in all (front first): each step goes back along the link the tram
    /// would have come in by, straight on if the track has it, else round a
    /// corner. `None` if the track runs out first or loops onto itself.
    fn tram_tiles(&self, t: Tile, heading: Dir8, need: usize) -> Option<Vec<Tile>> {
        use crate::sim::rail::TrackKind;
        if self.rail.kind(t) != Some(TrackKind::Tram) || !self.rail.connects(t, heading.opposite())
        {
            return None;
        }
        let mut tiles = vec![t];
        let (mut cur, mut dir) = (t, heading);
        while tiles.len() < need {
            let back = dir.opposite();
            if !self.rail.connects(cur, back) {
                return None;
            }
            let prev = step8(cur, back, self.size)?;
            // How a tram came into `prev` on the way to `cur`: straight if
            // the track has it, else the first link that makes a piece.
            let links = self.rail.links(prev);
            let came = if links & back.bit() != 0 {
                back
            } else {
                Dir8::in_bits(links).find(|&a| TrackKind::Tram.joins(a, dir))?
            };
            if tiles.contains(&prev) {
                return None;
            }
            tiles.push(prev);
            cur = prev;
            dir = came.opposite();
        }
        Some(tiles)
    }

    /// Where a tram `length_m` long can stand at road stop `id`: its tile, one
    /// way or the other along the street, with enough track behind.
    pub(super) fn tram_stops(&self, id: StationId, length_m: f32) -> Vec<PlatformStop> {
        let Some(s) = self.station(id).filter(|_| self.is_tram_stop(id)) else {
            return Vec::new();
        };
        let need = self.scale.tiles(length_m).ceil().max(1.0) as usize;
        FACINGS
            .into_iter()
            .filter_map(|h| {
                let tiles = self.tram_tiles(s.tile, h, need)?;
                Some(PlatformStop {
                    platform: 0,
                    node: (s.tile, h),
                    tiles,
                })
            })
            .collect()
    }

    /// Whether a tram can run from stop `a` to stop `b`: tram track leads
    /// from `a` (as a tram stands there, or turned round) to `b`'s tile.
    pub fn tram_connected(&self, a: StationId, b: StationId) -> bool {
        let (Some(_), Some(sb)) = (self.station(a), self.station(b)) else {
            return false;
        };
        let g = TrackGraph {
            rail: &self.rail,
            scale: self.scale,
            size: self.size,
        };
        let mut starts: Vec<TrackNode> = self
            .tram_stops(a, 0.0)
            .into_iter()
            .map(|s| s.node)
            .collect();
        starts.extend(starts.clone().into_iter().map(RailState::reversed));
        starts.into_iter().any(|s| g.route(s, sb.tile).is_some())
    }

    /// Whether these stops make a tram route: each has tram track on its
    /// tile and each is connected by tram track to the next (round to the
    /// first). Why not, if not.
    pub fn tram_route(&self, stops: &[StationId]) -> Result<(), String> {
        let name = |id| self.station(id).map_or("?".to_string(), |s| s.name.clone());
        for &id in stops {
            if self.tram_stops(id, 0.0).is_empty() {
                return Err(format!("NO TRAM TRACK AT {}", name(id)));
            }
        }
        for i in 0..stops.len() {
            let (a, b) = (stops[i], stops[(i + 1) % stops.len()]);
            if !self.tram_connected(a, b) {
                return Err(format!("NO TRAM TRACK FROM {} TO {}", name(a), name(b)));
            }
        }
        Ok(())
    }

    /// `Command::BuyTram`: one tram at the route's first stop.
    pub(in crate::sim) fn quote_buy_tram(
        &self,
        company: CompanyId,
        route: &RouteSpec,
    ) -> Result<Money, Refusal> {
        let stops = self.spec_stops(company, route).map_err(Refusal::new)?;
        self.check_route(company, &stops).map_err(Refusal::new)?;
        if self.stops_kind(&stops) != Some(StationKind::Bus) {
            return Err(Refusal::new("TRAMS NEED ROAD STOPS ON TRAM TRACK"));
        }
        self.tram_route(&stops).map_err(Refusal::new)?;
        let train = Train::new(&[CarKind::Tram]);
        for &s in &stops {
            if !self.train_fits_at(s, train.length_m(), train.track()) {
                let name = self.station(s).map_or("?", |s| s.name.as_str());
                return Err(Refusal::new(format!("NO ROOM FOR A TRAM AT {name}")));
            }
        }
        if self.free_stop(stops[0], train.length_m()).is_none() {
            let name = self.station(stops[0]).map_or("?", |s| s.name.as_str());
            return Err(Refusal::new(format!("NO FREE TRACK AT {name}")));
        }
        Ok(self.price(Price::Vehicle(VehicleKind::Tram)))
    }

    /// Buys the tram `quote_buy_tram` priced.
    pub(in crate::sim) fn apply_buy_tram(&mut self, company: CompanyId, route: &RouteSpec) {
        let line = self.resolve_route(company, route);
        let opens = self.vehicles_on(line).next().is_none();
        self.spawn_train(company, line, &[CarKind::Tram]);
        if opens {
            let stops = self.route(line).expect("resolved").stops.clone();
            let tile = self.station(stops[0]).map(|s| s.tile);
            let text = format!(
                "{} OPENS A TRAM ROUTE: {}",
                self.company(company).name,
                self.route_summary(&stops)
            );
            self.post(
                crate::sim::news::NewsKind::Company,
                text,
                Some(company),
                tile,
            );
        }
    }
}

#[cfg(test)]
mod tests;
