//! Industry report: for every industry, what it makes and takes, how much
//! moved, and how the company serves it. A pure query over the sim, so the
//! Industries window and the inspector show the same facts.

use super::Sim;
use super::company::CompanyId;
use super::industry::{Cargo, Industry, IndustryId, IndustryKind};
use super::roads::Tile;
use super::routes::RouteId;
use super::stations::StationId;
use super::towns::TownId;
use super::vehicles::VehicleId;

/// Share of last month's output (per cent) that must leave for a producer to
/// count as served rather than partly served.
pub const SERVED_PERCENT: u32 = 50;

/// How well a company serves one industry. Declared worst first, so the
/// derived order puts what needs attention at the top.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum ServiceStatus {
    /// No truck or train of the company carries its cargo.
    NotServed,
    /// Carried, but under half of the output (or nothing delivered yet).
    Partly,
    /// A smelter or factory with no input and nothing in stock.
    NoOutput,
    Served,
}

impl ServiceStatus {
    pub fn label(self) -> &'static str {
        match self {
            ServiceStatus::NotServed => "NOT SERVED",
            ServiceStatus::Partly => "PARTLY",
            ServiceStatus::NoOutput => "NO OUTPUT",
            ServiceStatus::Served => "SERVED",
        }
    }
}

/// One industry and how a company serves it.
#[derive(Clone, Debug, PartialEq)]
pub struct IndustryRow {
    pub id: IndustryId,
    pub kind: IndustryKind,
    pub name: String,
    pub town: Option<TownId>,
    pub tile: Tile,
    pub produces: Option<Cargo>,
    pub accepts: Vec<Cargo>,
    pub produced_month: u32,
    pub produced_last_month: u32,
    pub transported_month: u32,
    pub transported_last_month: u32,
    pub received_month: u32,
    pub received_last_month: u32,
    /// Delivered input waiting to be processed.
    pub stock: u32,
    /// The company's cargo stops that reach it.
    pub stops: Vec<StationId>,
    /// Routes (and their vehicles) that carry what it makes away from those stops.
    pub routes_out: Vec<RouteId>,
    pub vehicles_out: Vec<VehicleId>,
    /// Routes (and their vehicles) that bring it what it accepts.
    pub routes_in: Vec<RouteId>,
    pub vehicles_in: Vec<VehicleId>,
    pub status: ServiceStatus,
}

impl IndustryRow {
    /// Per cent of last month's output carried away (this month's if nothing
    /// was made last month).
    pub fn transported_percent(&self) -> u32 {
        let (made, taken) = if self.produced_last_month > 0 {
            (self.produced_last_month, self.transported_last_month)
        } else {
            (self.produced_month, self.transported_month)
        };
        (taken * 100).checked_div(made).unwrap_or(0)
    }

    /// Whether it only takes cargo (a depot).
    pub fn is_sink(&self) -> bool {
        self.produces.is_none()
    }

    fn compute_status(&self) -> ServiceStatus {
        if self.produces.is_some() {
            let made = self.produced_month + self.produced_last_month;
            if !self.accepts.is_empty() && made == 0 && self.stock == 0 {
                return ServiceStatus::NoOutput;
            }
            if self.vehicles_out.is_empty() {
                ServiceStatus::NotServed
            } else if self.transported_percent() < SERVED_PERCENT {
                ServiceStatus::Partly
            } else {
                ServiceStatus::Served
            }
        } else if self.vehicles_in.is_empty() {
            ServiceStatus::NotServed
        } else if self.received_month + self.received_last_month == 0 {
            ServiceStatus::Partly
        } else {
            ServiceStatus::Served
        }
    }
}

impl Sim {
    /// Every industry with how `company` serves it, worst served first:
    /// producers before depots, then by status, then by id.
    pub fn industry_report(&self, company: CompanyId) -> Vec<IndustryRow> {
        let mut rows: Vec<IndustryRow> = self
            .industries
            .iter()
            .map(|i| self.industry_row(company, i))
            .collect();
        rows.sort_by_key(|r| (r.is_sink(), r.status, r.id));
        rows
    }

    /// One industry's row.
    pub fn industry_row(&self, company: CompanyId, ind: &Industry) -> IndustryRow {
        let stops: Vec<StationId> = self
            .stations
            .iter()
            .filter(|s| {
                s.owner == company && s.kind.gathers_cargo() && self.station_reaches(s, ind)
            })
            .map(|s| s.id)
            .collect();
        // Vehicles of the company that carry one of `cargoes` and call at a stop.
        let carriers = |cargoes: &[Cargo]| -> (Vec<RouteId>, Vec<VehicleId>) {
            let mut routes = Vec::new();
            let mut vehicles = Vec::new();
            for v in &self.vehicles {
                if v.owner == company
                    && v.freight.is_some_and(|c| cargoes.contains(&c))
                    && v.route.iter().any(|s| stops.contains(s))
                {
                    vehicles.push(v.id);
                    routes.push(v.line);
                }
            }
            routes.sort_unstable();
            routes.dedup();
            vehicles.sort_unstable();
            (routes, vehicles)
        };
        let out_cargo: Vec<Cargo> = ind.kind.produces().into_iter().collect();
        let (routes_out, vehicles_out) = carriers(&out_cargo);
        let (routes_in, vehicles_in) = carriers(ind.kind.accepts());
        let mut row = IndustryRow {
            id: ind.id,
            kind: ind.kind,
            name: ind.name.clone(),
            town: ind.town,
            tile: ind.tile,
            produces: ind.kind.produces(),
            accepts: ind.kind.accepts().to_vec(),
            produced_month: ind.produced_month,
            produced_last_month: ind.produced_last_month,
            transported_month: ind.transported_month,
            transported_last_month: ind.transported_last_month,
            received_month: ind.received_month,
            received_last_month: ind.received_last_month,
            stock: ind.stock,
            stops,
            routes_out,
            vehicles_out,
            routes_in,
            vehicles_in,
            status: ServiceStatus::NotServed,
        };
        row.status = row.compute_status();
        row
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::command::Command;
    use crate::sim::company::PLAYER;
    use crate::sim::roads::l_path;
    use crate::sim::routes::RouteSpec;
    use crate::world::World;

    /// A farm, a mine, a depot and a smelter, with a truck stop at each end.
    fn yard() -> (World, Sim, StationId, StationId) {
        let w = World::flat(1, 77, 1);
        let mut s = Sim::new(&w, 0);
        s.industries.clear();
        s.houses.clear();
        s.roads = crate::sim::roads::Roads::new(w.size);
        s.after_load();
        s.add_industry(IndustryKind::Farm, (10, 12));
        s.add_industry(IndustryKind::Mine, (14, 12));
        s.add_industry(IndustryKind::Depot, (40, 12));
        s.add_industry(IndustryKind::Smelter, (43, 12));
        let road = Command::BuildRoad {
            path: l_path((8, 10), (46, 10)),
        };
        s.apply(&w, PLAYER, &road).unwrap();
        for t in [(12, 10), (42, 10)] {
            s.apply(&w, PLAYER, &Command::BuildTruckStop { tile: t })
                .unwrap();
        }
        let (a, b) = (s.stations[0].id, s.stations[1].id);
        (w, s, a, b)
    }

    fn row(s: &Sim, kind: IndustryKind) -> IndustryRow {
        s.industry_report(PLAYER)
            .into_iter()
            .find(|r| r.kind == kind)
            .unwrap()
    }

    #[test]
    fn nothing_is_served_before_any_truck() {
        let (_, s, a, _) = yard();
        let report = s.industry_report(PLAYER);
        assert_eq!(report.len(), 4);
        assert!(
            report
                .iter()
                .all(|r| matches!(r.status, ServiceStatus::NotServed | ServiceStatus::NoOutput))
        );
        let farm = row(&s, IndustryKind::Farm);
        assert_eq!(
            farm.stops,
            vec![a],
            "the stop covers it, but no truck calls"
        );
        assert!(farm.vehicles_out.is_empty());
        assert_eq!(
            row(&s, IndustryKind::Smelter).status,
            ServiceStatus::NoOutput
        );
        // Producers come before depots.
        assert!(report.last().unwrap().is_sink());
        // Another company has no stops here.
        assert!(s.industry_report(1)[0].stops.is_empty());
    }

    #[test]
    fn trucks_make_a_producer_served_and_a_depot_receive() {
        let (w, mut s, a, b) = yard();
        for cargo in [Cargo::Food, Cargo::Ore] {
            let buy = Command::BuyTruck {
                route: RouteSpec::Stops(vec![a, b]),
                cargo,
            };
            s.apply(&w, PLAYER, &buy).unwrap();
        }
        let farm = row(&s, IndustryKind::Farm);
        assert_eq!(farm.vehicles_out.len(), 1, "only the food truck");
        assert_eq!(farm.routes_out.len(), 1);
        assert_eq!(
            row(&s, IndustryKind::Depot).vehicles_in.len(),
            1,
            "the food truck delivers"
        );
        for _ in 0..60 * crate::sim::TICKS_PER_DAY {
            s.step(&w);
        }
        assert_eq!(row(&s, IndustryKind::Farm).status, ServiceStatus::Served);
        assert_eq!(row(&s, IndustryKind::Mine).status, ServiceStatus::Served);
        assert_eq!(row(&s, IndustryKind::Depot).status, ServiceStatus::Served);
        let smelter = row(&s, IndustryKind::Smelter);
        assert!(smelter.received_month + smelter.received_last_month > 0);
        assert_eq!(
            smelter.status,
            ServiceStatus::NotServed,
            "steel goes nowhere"
        );
        // Worst first among producers.
        let report = s.industry_report(PLAYER);
        assert_eq!(report[0].kind, IndustryKind::Smelter);
        assert_eq!(report.last().unwrap().kind, IndustryKind::Depot);
        assert_eq!(report, s.industry_report(PLAYER), "deterministic");
    }

    #[test]
    fn little_carried_is_partly() {
        let (w, mut s, a, b) = yard();
        let buy = Command::BuyTruck {
            route: RouteSpec::Stops(vec![a, b]),
            cargo: Cargo::Food,
        };
        s.apply(&w, PLAYER, &buy).unwrap();
        let farm = &mut s.industries[0];
        farm.produced_last_month = 100;
        farm.transported_last_month = 10;
        assert_eq!(row(&s, IndustryKind::Farm).status, ServiceStatus::Partly);
        assert_eq!(row(&s, IndustryKind::Farm).transported_percent(), 10);
        s.industries[0].transported_last_month = 80;
        assert_eq!(row(&s, IndustryKind::Farm).status, ServiceStatus::Served);
    }
}
