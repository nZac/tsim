//! Inspect: click something to see its details in the inspector; drag to pan.

use super::*;

pub(super) const TOOL: ToolDef = ToolDef {
    tool: Tool::Inspect,
    group: Group::Inspect,
    name: "INSPECT",
    icon: Icon::Pointer,
    hint: "CLICK TO SEE DETAILS, DRAG TO PAN",
    preview: |_, _| None,
    press: None,
    release: |_, _, _| None,
    enter: None,
    ghost: None,
};

impl Session {
    /// Selects whatever is under the mouse for the inspector (or clears it).
    pub(in crate::game) fn select_at_hover(&mut self) {
        if let Some(p) = self.hover_point {
            let near = self
                .sim
                .vehicles
                .iter()
                .map(|v| (v.id, (v.pos[0] - p[0]).hypot(v.pos[1] - p[1])))
                .filter(|&(_, d)| d < 0.6)
                .min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((id, _)) = near {
                self.selected = Some(Selection::Vehicle(id));
                return;
            }
        }
        self.selected = self.hover.and_then(|t| {
            if let Some(st) = self.sim.station_at(t) {
                return Some(Selection::Station(st.id));
            }
            if let Some(ind) = self.sim.industry_at(t) {
                return Some(Selection::Industry(ind.id));
            }
            self.sim.town_at(t).map(Selection::Town)
        });
    }
}
