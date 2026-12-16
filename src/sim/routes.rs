//! Routes: a company's named lists of stops. Vehicles are assigned to a route
//! and drive its stops in order, round and round; editing the route changes
//! every vehicle on it.

use super::Sim;
use super::command::Refusal;
use super::company::CompanyId;
use super::economy::Money;
use super::stations::{StationId, StationKind};
use serde::{Deserialize, Serialize};

pub type RouteId = u32;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Route {
    pub id: RouteId,
    pub owner: CompanyId,
    /// Numbered per company: "ROUTE 3".
    pub number: u32,
    pub stops: Vec<StationId>,
    /// Orders for each stop, by its place in `stops` (missing ones are the
    /// default). Older saves have none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub orders: Vec<StopOrder>,
}

/// What a vehicle on a route does at one of its stops, beyond calling there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct StopOrder {
    /// "Load until full": stay at the stop, loading, until full or until
    /// nothing more can come for it (see `Sim::can_fill`).
    #[serde(default)]
    pub wait_full: bool,
}

impl Route {
    pub fn name(&self) -> String {
        format!("ROUTE {}", self.number)
    }

    /// The orders at the `i`th stop.
    pub fn order(&self, i: usize) -> StopOrder {
        self.orders.get(i).copied().unwrap_or_default()
    }

    fn set_order(&mut self, i: usize, order: StopOrder) {
        if self.orders.len() < self.stops.len() {
            self.orders.resize(self.stops.len(), StopOrder::default());
        }
        if let Some(o) = self.orders.get_mut(i) {
            *o = order;
        }
        if self.orders.iter().all(|o| *o == StopOrder::default()) {
            self.orders.clear();
        }
    }

    /// New stops; each keeps the orders it had (a stop on the route twice
    /// takes its earlier places' orders in turn).
    fn restop(&mut self, stops: Vec<StationId>) {
        let mut old: Vec<(StationId, StopOrder)> = self
            .stops
            .iter()
            .enumerate()
            .map(|(i, &s)| (s, self.order(i)))
            .collect();
        let orders: Vec<StopOrder> = stops
            .iter()
            .map(|&s| match old.iter().position(|o| o.0 == s) {
                Some(k) => old.remove(k).1,
                None => StopOrder::default(),
            })
            .collect();
        self.stops = stops;
        self.orders = if orders.iter().all(|o| *o == StopOrder::default()) {
            Vec::new()
        } else {
            orders
        };
    }
}

/// Which route a command means: an existing one by id, or a list of stops (the
/// company's route with exactly those stops, made if there is none yet).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RouteSpec {
    Id(RouteId),
    Stops(Vec<StationId>),
}

impl Sim {
    pub fn route(&self, id: RouteId) -> Option<&Route> {
        self.routes.iter().find(|r| r.id == id)
    }

    /// Vehicles on a route.
    pub fn vehicles_on(&self, id: RouteId) -> impl Iterator<Item = &super::vehicles::Vehicle> + '_ {
        self.vehicles.iter().filter(move |v| v.line == id)
    }

    /// A route's stop names joined: "A - B - C".
    pub fn route_summary(&self, stops: &[StationId]) -> String {
        stops
            .iter()
            .map(|&id| self.station(id).map_or("?", |s| s.name.as_str()))
            .collect::<Vec<_>>()
            .join(" - ")
    }

    /// The stops a spec names, if it names something real for this company.
    pub(super) fn spec_stops(
        &self,
        company: CompanyId,
        spec: &RouteSpec,
    ) -> Result<Vec<StationId>, String> {
        match spec {
            RouteSpec::Stops(s) => Ok(s.clone()),
            RouteSpec::Id(id) => match self.route(*id) {
                Some(r) if r.owner == company => Ok(r.stops.clone()),
                Some(_) => Err("NOT YOUR ROUTE".into()),
                None => Err("NO SUCH ROUTE".into()),
            },
        }
    }

    /// The route a spec names, made if it is a new list of stops.
    pub(super) fn resolve_route(&mut self, company: CompanyId, spec: &RouteSpec) -> RouteId {
        match spec {
            RouteSpec::Id(id) => *id,
            RouteSpec::Stops(stops) => self.route_for(company, stops),
        }
    }

    /// The company's route with exactly these stops, made if there is none.
    pub(super) fn route_for(&mut self, company: CompanyId, stops: &[StationId]) -> RouteId {
        if let Some(r) = self
            .routes
            .iter()
            .find(|r| r.owner == company && r.stops == stops)
        {
            return r.id;
        }
        self.new_route(company, stops.to_vec())
    }

    pub(super) fn new_route(&mut self, company: CompanyId, stops: Vec<StationId>) -> RouteId {
        let id = self.next_route_id;
        self.next_route_id += 1;
        let number = self
            .routes
            .iter()
            .filter(|r| r.owner == company)
            .map(|r| r.number)
            .max()
            .unwrap_or(0)
            + 1;
        self.routes.push(Route {
            id,
            owner: company,
            number,
            stops,
            orders: Vec::new(),
        });
        id
    }

    /// Gives a route new stops, and every vehicle on it too. Vehicles keep
    /// heading for the stop they were heading for, if it is still on the route.
    pub(super) fn set_route_stops(&mut self, id: RouteId, stops: Vec<StationId>) {
        use super::vehicles::State;
        if let Some(r) = self.routes.iter_mut().find(|r| r.id == id) {
            r.restop(stops.clone());
        }
        for v in self.vehicles.iter_mut().filter(|v| v.line == id) {
            let target = v.target();
            v.route = stops.clone();
            match stops.iter().position(|&s| s == target) {
                Some(i) => v.next = i,
                None => {
                    v.next = 0;
                    if matches!(v.state, State::Driving | State::Waiting) {
                        v.state = State::Lost(0); // re-plan next tick
                    }
                }
            }
        }
    }

    /// Takes a removed stop off every route; routes left with too few stops and
    /// no vehicles go.
    pub(super) fn drop_stop_from_routes(&mut self, stop: StationId) {
        for r in &mut self.routes {
            let mut kept: Vec<(StationId, StopOrder)> = r
                .stops
                .iter()
                .enumerate()
                .filter(|&(_, &s)| s != stop)
                .map(|(i, &s)| (s, r.order(i)))
                .collect();
            kept.dedup_by_key(|k| k.0);
            r.stops = kept.iter().map(|k| k.0).collect();
            r.orders = if kept.iter().all(|k| k.1 == StopOrder::default()) {
                Vec::new()
            } else {
                kept.iter().map(|k| k.1).collect()
            };
        }
        let used: Vec<RouteId> = self.vehicles.iter().map(|v| v.line).collect();
        self.routes
            .retain(|r| r.stops.len() >= 2 || used.contains(&r.id));
    }

    /// The kind of stop a route is made of (its first stop's).
    pub fn stops_kind(&self, stops: &[StationId]) -> Option<StationKind> {
        stops
            .first()
            .and_then(|&id| self.station(id))
            .map(|s| s.kind)
    }

    /// Whether these vehicles can drive these stops: each kind of vehicle
    /// calls at one kind of stop.
    pub(super) fn fits_vehicles<'a>(
        &self,
        stops: &[StationId],
        vehicles: impl IntoIterator<Item = &'a super::vehicles::Vehicle>,
    ) -> Result<(), String> {
        let Some(kind) = self.stops_kind(stops) else {
            return Ok(());
        };
        for v in vehicles {
            let stop = v.kind().spec().stop;
            if stop != kind {
                return Err(format!("{} NEEDS {}", v.name, stop.plural()));
            }
            if let Some(t) = &v.train
                && !self.train_fits_stops(stops, t)
            {
                return Err(format!("{} DOES NOT FIT EVERY PLATFORM", v.name));
            }
        }
        Ok(())
    }

    /// `Command::CreateRoute`: free, if the stops make a route.
    pub(super) fn quote_create_route(
        &self,
        company: CompanyId,
        stops: &[StationId],
    ) -> Result<Money, Refusal> {
        self.check_route(company, stops).map_err(Refusal::new)?;
        Ok(0)
    }

    pub(super) fn apply_create_route(&mut self, company: CompanyId, stops: &[StationId]) {
        self.new_route(company, stops.to_vec());
    }

    /// `Command::EditRoute`: free, if every vehicle on it can drive the new stops.
    pub(super) fn quote_edit_route(
        &self,
        company: CompanyId,
        route: RouteId,
        stops: &[StationId],
    ) -> Result<Money, Refusal> {
        self.spec_stops(company, &RouteSpec::Id(route))
            .map_err(Refusal::new)?;
        self.check_route(company, stops).map_err(Refusal::new)?;
        self.fits_vehicles(stops, self.vehicles_on(route))
            .map_err(Refusal::new)?;
        Ok(0)
    }

    pub(super) fn apply_edit_route(&mut self, route: RouteId, stops: &[StationId]) {
        self.set_route_stops(route, stops.to_vec());
    }

    /// `Command::DeleteRoute`: only once no vehicle is on it.
    pub(super) fn quote_delete_route(
        &self,
        company: CompanyId,
        route: RouteId,
    ) -> Result<Money, Refusal> {
        self.spec_stops(company, &RouteSpec::Id(route))
            .map_err(Refusal::new)?;
        if self.vehicles_on(route).next().is_some() {
            return Err(Refusal::new("SELL ITS VEHICLES FIRST"));
        }
        Ok(0)
    }

    /// `Command::SetWaitFull`: free, on the company's own route.
    pub(super) fn quote_set_wait_full(
        &self,
        company: CompanyId,
        route: RouteId,
        stop: usize,
    ) -> Result<Money, Refusal> {
        let stops = self
            .spec_stops(company, &RouteSpec::Id(route))
            .map_err(Refusal::new)?;
        if stop >= stops.len() {
            return Err(Refusal::new("NO SUCH STOP ON THE ROUTE"));
        }
        Ok(0)
    }

    pub(super) fn apply_set_wait_full(&mut self, route: RouteId, stop: usize, on: bool) {
        if let Some(r) = self.routes.iter_mut().find(|r| r.id == route) {
            let mut order = r.order(stop);
            order.wait_full = on;
            r.set_order(stop, order);
        }
    }

    /// The orders at the stop a vehicle is heading to or standing at (the
    /// default if its route has changed under it).
    pub fn stop_order(&self, v: &super::vehicles::Vehicle) -> StopOrder {
        match self.route(v.line) {
            Some(r) if v.next < r.stops.len() && r.stops[v.next] == v.target() => r.order(v.next),
            _ => StopOrder::default(),
        }
    }

    pub(super) fn apply_delete_route(&mut self, route: RouteId) {
        self.routes.retain(|r| r.id != route);
    }

    /// Older saves: vehicles had stops but no route.
    pub(super) fn adopt_routes(&mut self) {
        for i in 0..self.vehicles.len() {
            if self.vehicles[i].line == 0 {
                let (owner, stops) = (self.vehicles[i].owner, self.vehicles[i].route.clone());
                self.vehicles[i].line = self.route_for(owner, &stops);
            }
        }
    }
}
