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
}

impl Route {
    pub fn name(&self) -> String {
        format!("ROUTE {}", self.number)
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
        });
        id
    }

    /// Gives a route new stops, and every vehicle on it too. Vehicles keep
    /// heading for the stop they were heading for, if it is still on the route.
    pub(super) fn set_route_stops(&mut self, id: RouteId, stops: Vec<StationId>) {
        if let Some(r) = self.routes.iter_mut().find(|r| r.id == id) {
            r.stops = stops.clone();
        }
        for v in self.vehicles.iter_mut().filter(|v| v.line == id) {
            let target = v.target();
            v.route = stops.clone();
            match stops.iter().position(|&s| s == target) {
                Some(i) => v.next = i,
                None => {
                    v.next = 0;
                    if v.state == super::vehicles::State::Driving {
                        v.state = super::vehicles::State::Lost(0); // re-plan next tick
                    }
                }
            }
        }
    }

    /// Takes a removed stop off every route; routes left with too few stops and
    /// no vehicles go.
    pub(super) fn drop_stop_from_routes(&mut self, stop: StationId) {
        for r in &mut self.routes {
            r.stops.retain(|&s| s != stop);
            r.stops.dedup();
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
