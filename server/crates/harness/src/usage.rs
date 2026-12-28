//! What was used, day by day.

use crate::store;
use harnex_models::{Price, Usage};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::PathBuf, sync::Mutex};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Used {
    pub at: u64,
    pub project: String,
    pub chat: String,
    /// Empty for Harnex's own.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub agent: String,
    pub endpoint: String,
    pub model: String,
    #[serde(flatten)]
    pub usage: Usage,
    #[serde(default)]
    pub cost: f64,
    /// Without a price the cost is not known, which is not the same as nothing.
    #[serde(default)]
    pub priced: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Day {
    pub day: u64,
    pub usage: Usage,
    pub cost: f64,
    pub asked: u32,
}

pub struct Book {
    path: PathBuf,
    /// Tokens of the current day, for the limit.
    today: Mutex<(u64, u64)>,
}

const DAY: u64 = 86_400_000;

impl Book {
    pub fn open(path: PathBuf) -> Self {
        let day = store::now() / DAY;
        let used = store::lines::<Used>(&path).iter().filter(|used| used.at / DAY == day).map(|used| used.usage.total()).sum();
        Self { path, today: Mutex::new((day, used)) }
    }

    pub fn add(&self, mut used: Used, price: Option<Price>) -> f64 {
        used.priced = price.is_some();
        used.cost = price.map_or(0.0, |price| used.usage.cost(price));
        self.note(used)
    }

    /// With a cost that is known already.
    pub fn note(&self, used: Used) -> f64 {
        let _ = store::add(&self.path, &used);
        let mut today = self.today.lock().unwrap();
        let day = used.at / DAY;
        if today.0 != day {
            *today = (day, 0);
        }
        today.1 += used.usage.total();
        used.cost
    }

    pub fn today(&self) -> u64 {
        let today = self.today.lock().unwrap();
        if today.0 == store::now() / DAY { today.1 } else { 0 }
    }

    /// Everything since then: by day, by model and by project. `zone` is the phone's distance from UTC in minutes.
    pub fn since(&self, from: u64, zone: i64) -> serde_json::Value {
        let shift = zone * 60_000;
        let (mut days, mut models, mut projects, mut agents) = (BTreeMap::<u64, Day>::new(), BTreeMap::<String, Day>::new(), BTreeMap::<String, Day>::new(), BTreeMap::<String, Day>::new());
        let mut priced = true;
        for used in store::lines::<Used>(&self.path).into_iter().filter(|used| used.at >= from) {
            priced &= used.priced;
            let day = ((used.at as i64 + shift) as u64) / DAY;
            for (map, key) in [(&mut models, used.model.clone()), (&mut projects, used.project.clone()), (&mut agents, used.agent.clone())] {
                let sum = map.entry(key).or_default();
                sum.usage.add(used.usage);
                sum.cost += used.cost;
                sum.asked += 1;
            }
            let sum = days.entry(day).or_insert_with(|| Day { day, ..Day::default() });
            sum.usage.add(used.usage);
            sum.cost += used.cost;
            sum.asked += 1;
        }
        serde_json::json!({ "days": days.into_values().collect::<Vec<_>>(), "models": models, "projects": projects, "agents": agents, "priced": priced, "today": self.today() })
    }
}
