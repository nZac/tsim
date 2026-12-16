//! The news feed: things worth telling every player about, newest last.

use super::Sim;
use super::company::CompanyId;
use super::roads::Tile;
use serde::{Deserialize, Serialize};

/// How many items are kept.
pub const KEEP: usize = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NewsKind {
    /// A town milestone or first bus.
    Town,
    /// A company did something: a new route, a new company.
    Company,
    /// Money trouble or bankruptcy.
    Warning,
    /// The year's results.
    Report,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct News {
    pub id: u32,
    pub day: u64,
    pub kind: NewsKind,
    pub text: String,
    /// Whose news it is, if anyone's.
    pub company: Option<CompanyId>,
    /// Where it happened, to jump the camera there.
    pub tile: Option<Tile>,
}

impl Sim {
    pub fn post(
        &mut self,
        kind: NewsKind,
        text: String,
        company: Option<CompanyId>,
        tile: Option<Tile>,
    ) {
        let id = self.news.last().map_or(1, |n| n.id + 1);
        self.news.push(News {
            id,
            day: self.day(),
            kind,
            text,
            company,
            tile,
        });
        if self.news.len() > KEEP {
            self.news.remove(0);
        }
    }
}
