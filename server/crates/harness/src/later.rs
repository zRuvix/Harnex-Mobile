//! What happens without the person: going on when a plan has room again, tasks that wait for their
//! turn, and tasks that start by the clock.

use crate::{
    chat::{Chat, Waiting},
    hub::{Hub, NewChat},
    item::{Event, Mood, What},
    store,
};
use anyhow::{Context, Result, bail};
use harnex_models::Part;
use serde::{Deserialize, Serialize};
use std::{sync::Arc, time::Duration};

const MINUTE: u64 = 60_000;
const DAY: u64 = 1440 * MINUTE;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    #[default]
    Waiting,
    Running,
    Done,
    Failed,
}

/// A task that waits for its turn.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Job {
    pub id: String,
    pub new: NewChat,
    pub state: JobState,
    pub chat: String,
    pub at: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Queue {
    pub jobs: Vec<Job>,
    pub paused: bool,
}

/// How often. Days are counted from Monday, 0 to 6.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "how", rename_all = "snake_case")]
pub enum Every {
    Once { at: u64 },
    /// Every so many hours.
    Hours { hours: u32 },
    /// On these days, at a minute of the day where the person is.
    Days { days: Vec<u8>, minute: u32 },
}
impl Default for Every {
    fn default() -> Self {
        Self::Days { days: vec![0, 1, 2, 3, 4], minute: 540 }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Schedule {
    pub id: String,
    pub name: String,
    pub on: bool,
    pub new: NewChat,
    pub every: Every,
    /// Goes on in one chat, instead of a new one each time.
    pub same: bool,
    /// Minutes that the person's clock is ahead of UTC. The phone keeps it right.
    pub zone: i64,
    pub next: u64,
    pub last: u64,
    pub chat: String,
    /// How often in a row it could not start.
    pub why: String,
}

impl Every {
    /// The next time after `now`.
    pub fn next(&self, now: u64, last: u64, zone: i64) -> Option<u64> {
        match self {
            Every::Once { at } => (*at > now || last < *at).then_some(*at),
            Every::Hours { hours } => Some((last.max(now.saturating_sub(u64::from(*hours) * 60 * MINUTE)) + u64::from((*hours).max(1)) * 60 * MINUTE).max(now + 1)),
            Every::Days { days, minute } => {
                let there = now as i64 + zone * MINUTE as i64;
                let today = there.div_euclid(DAY as i64);
                (0..8).map(|ahead| today + ahead).find_map(|day| {
                    // The first day of 1970 was a Thursday.
                    let name = (day + 3).rem_euclid(7) as u8;
                    let at = day * DAY as i64 + i64::from(*minute) * MINUTE as i64 - zone * MINUTE as i64;
                    (days.contains(&name) && at > now as i64).then_some(at as u64)
                })
            }
        }
    }
}

impl Hub {
    /// Once in a while. Everything here is quick; what takes long starts by itself.
    pub(crate) fn watch_clock(self: &Arc<Self>) {
        let hub = Arc::downgrade(self);
        tokio::spawn(async move {
            let mut round = 0u32;
            loop {
                tokio::time::sleep(Duration::from_secs(5)).await;
                let Some(hub) = hub.upgrade() else { return };
                hub.go_on_due();
                hub.start_due();
                hub.turn_over();
                round = round.wrapping_add(1);
                if round.is_multiple_of(12) {
                    hub.rest().await;
                }
                if round.is_multiple_of(4320) {
                    hub.tidy_given();
                }
            }
        });
    }

    // Limits -----------------------------------------------------------------

    pub(crate) fn limited(self: &Arc<Self>, chat: &Chat, why: &str, until: Option<u64>) {
        let now = store::now();
        let goes_on = self.config().go_on;
        let who = self.agent_name(&chat.about().agent);
        // A little later than it says, because clocks differ. Without a time it is tried again.
        let at = until.filter(|at| *at > now && *at < now + 40 * DAY).map_or(now + 30 * MINUTE, |at| at + 90_000);
        let words = match (goes_on, until) {
            (true, Some(_)) => format!("{who} has reached a limit. It goes on by itself when there is room again."),
            (true, None) => format!("{who} has reached a limit and does not say until when. It tries again every half hour."),
            (false, _) => format!("{who} has reached a limit."),
        };
        chat.note(&format!("{words} It said: {}", why.chars().take(300).collect::<String>()), true);
        chat.tell(|about| { about.mood = Mood::Limited; about.at = now; about.fresh = true; about.helpers = 0; about.now = words.clone(); about.resume_at = goes_on.then_some(at) });
        self.news("limit", chat, &words);
    }

    fn go_on_due(self: &Arc<Self>) {
        let now = store::now();
        for chat in self.all_chats() {
            let about = chat.about();
            if about.resume_at.is_some_and(|at| at <= now) && !chat.is_busy() {
                chat.note("There may be room again. It goes on.", false);
                let _ = self.again(&chat.id);
            }
        }
    }

    /// Goes on where it stopped, or tries once more what did not work.
    pub fn again(self: &Arc<Self>, id: &str) -> Result<()> {
        let chat = self.chat(id)?;
        if chat.is_busy() {
            return Ok(());
        }
        chat.tell(|about| about.resume_at = None);
        let unheard = std::mem::take(&mut *chat.unheard.lock().unwrap());
        if unheard.is_empty() && chat.about().agent.is_empty() && chat.talk.entries().last().is_some_and(|entry| entry.message.role == harnex_models::Role::User) {
            // Its own memory ends with something nobody answered.
            self.wake(&chat);
            return Ok(());
        }
        let mut waiting = chat.waiting.lock().unwrap();
        if unheard.is_empty() {
            let last = chat.everything().into_iter().rev().find_map(|item| if let What::User { text, .. } = item.what { Some(text) } else { None }).context("Nothing was said here yet")?;
            waiting.push(Waiting { item: String::new(), parts: vec![Part::Text { text: format!("[Harnex] You were interrupted. Go on where you stopped. The last thing the person asked for was:\n{last}") }] });
        } else {
            waiting.splice(0..0, unheard);
        }
        drop(waiting);
        self.wake(&chat);
        Ok(())
    }

    // The queue --------------------------------------------------------------

    pub fn queue(&self) -> Queue {
        self.queue.lock().unwrap().clone()
    }

    fn change_queue<T>(&self, change: impl FnOnce(&mut Queue) -> T) -> T {
        let done = {
            let mut queue = self.queue.lock().unwrap();
            let done = change(&mut queue);
            // What is over is kept for a while, so that one can see it.
            let over = queue.jobs.iter().filter(|job| matches!(job.state, JobState::Done | JobState::Failed)).count();
            for _ in 30..over {
                if let Some(at) = queue.jobs.iter().position(|job| matches!(job.state, JobState::Done | JobState::Failed)) { queue.jobs.remove(at); }
            }
            let _ = store::save(&self.data.join("queue.json"), &*queue);
            done
        };
        self.emit(Event::Later);
        done
    }

    pub fn queue_add(self: &Arc<Self>, new: NewChat) -> Result<()> {
        if new.text.trim().is_empty() {
            bail!("Say what should be done");
        }
        if self.queue.lock().unwrap().jobs.iter().filter(|job| job.state == JobState::Waiting).count() >= 100 {
            bail!("A hundred tasks are waiting already");
        }
        self.change_queue(|queue| queue.jobs.push(Job { id: store::new_id("j"), new, at: store::now(), ..Job::default() }));
        self.turn_over();
        Ok(())
    }

    /// Changes one that waits. It keeps its place among the others.
    pub fn queue_change(self: &Arc<Self>, id: &str, new: NewChat) -> Result<()> {
        if new.text.trim().is_empty() {
            bail!("Say what should be done");
        }
        let mut found = false;
        self.change_queue(|queue| {
            if let Some(job) = queue.jobs.iter_mut().find(|job| job.id == id && job.state == JobState::Waiting) {
                job.new = new;
                found = true;
            }
        });
        if !found {
            bail!("It has started already, so it cannot be changed");
        }
        Ok(())
    }

    pub fn queue_remove(&self, id: &str) {
        self.change_queue(|queue| queue.jobs.retain(|job| job.id != id));
    }

    pub fn queue_pause(self: &Arc<Self>, paused: bool) {
        self.change_queue(|queue| queue.paused = paused);
        self.turn_over();
    }

    /// Puts those that wait in this order.
    pub fn queue_order(&self, ids: &[String]) {
        self.change_queue(|queue| queue.jobs.sort_by_key(|job| if job.state == JobState::Waiting { ids.iter().position(|id| *id == job.id).map_or(usize::MAX, |at| at + 1) } else { 0 }));
    }

    /// Looks who is through, and starts who is next.
    pub(crate) fn turn_over(self: &Arc<Self>) {
        let most = usize::from(self.config().at_once.clamp(1, 8));
        let mut next = vec![];
        {
            let queue = self.queue.lock().unwrap();
            if queue.jobs.iter().all(|job| matches!(job.state, JobState::Done | JobState::Failed)) {
                return;
            }
            let state = |job: &Job| match self.chat(&job.chat).map(|chat| (chat.about().mood, chat.is_busy())) {
                Ok((_, true) | (Mood::Limited | Mood::Asking | Mood::Working, _)) => JobState::Running,
                Ok((Mood::Failed, _)) | Err(_) => JobState::Failed,
                Ok(_) => JobState::Done,
            };
            let over: Vec<(String, JobState)> = queue.jobs.iter().filter(|job| job.state == JobState::Running && !job.chat.is_empty()).map(|job| (job.id.clone(), state(job))).filter(|(_, state)| *state != JobState::Running).collect();
            let running = queue.jobs.iter().filter(|job| job.state == JobState::Running).count() - over.len();
            if !queue.paused {
                next = queue.jobs.iter().filter(|job| job.state == JobState::Waiting).take(most.saturating_sub(running)).map(|job| (job.id.clone(), job.new.clone())).collect();
            }
            drop(queue);
            if over.is_empty() && next.is_empty() {
                return;
            }
            self.change_queue(|queue| for job in &mut queue.jobs {
                if let Some((_, state)) = over.iter().find(|(id, _)| *id == job.id) { job.state = *state }
                if next.iter().any(|(id, _)| *id == job.id) { job.state = JobState::Running }
            });
        }
        for (id, new) in next {
            let hub = self.clone();
            tokio::spawn(async move {
                let made = hub.new_chat(new).await;
                hub.change_queue(|queue| if let Some(job) = queue.jobs.iter_mut().find(|job| job.id == id) {
                    match &made { Ok(about) => job.chat.clone_from(&about.id), Err(_) => job.state = JobState::Failed }
                });
                if let Err(why) = made {
                    hub.tell_news("failed", "", "A task from the queue could not start", &why.to_string());
                }
            });
        }
    }

    // By the clock -----------------------------------------------------------

    pub fn schedules(&self) -> Vec<Schedule> {
        self.schedules.lock().unwrap().clone()
    }

    fn change_schedules(&self, change: impl FnOnce(&mut Vec<Schedule>)) {
        {
            let mut all = self.schedules.lock().unwrap();
            change(&mut all);
            let _ = store::save(&self.data.join("schedules.json"), &*all);
        }
        self.emit(Event::Later);
    }

    pub fn schedule_set(&self, mut new: Schedule) -> Result<()> {
        if new.new.text.trim().is_empty() {
            bail!("Say what should be done");
        }
        if let Every::Days { days, .. } = &new.every && days.is_empty() {
            bail!("Choose at least one day");
        }
        let now = store::now();
        if new.id.is_empty() {
            new.id = store::new_id("s");
            new.last = if matches!(new.every, Every::Hours { .. }) { now } else { 0 };
        }
        new.next = new.every.next(now, new.last, new.zone).filter(|_| new.on).unwrap_or(0);
        if new.on && new.next == 0 {
            bail!("That time is over already");
        }
        new.why.clear();
        self.change_schedules(|all| match all.iter_mut().find(|each| each.id == new.id) { Some(old) => *old = new, None => all.push(new) });
        Ok(())
    }

    pub fn schedule_remove(&self, id: &str) {
        self.change_schedules(|all| all.retain(|each| each.id != id));
    }

    /// The person travels, or their clock changes for the summer.
    pub fn set_zone(&self, zone: i64) {
        if self.schedules.lock().unwrap().iter().all(|each| each.zone == zone) {
            return;
        }
        let now = store::now();
        self.change_schedules(|all| for each in all { each.zone = zone; if each.on { each.next = each.every.next(now, each.last, zone).unwrap_or(0) } });
    }

    /// Now, besides its usual times.
    pub fn schedule_run(self: &Arc<Self>, id: &str) -> Result<()> {
        let one = self.schedules().into_iter().find(|each| each.id == id).context("That is not there any more")?;
        self.fire(one);
        Ok(())
    }

    fn start_due(self: &Arc<Self>) {
        let now = store::now();
        let due: Vec<Schedule> = self.schedules.lock().unwrap().iter().filter(|each| each.on && each.next > 0 && each.next <= now).cloned().collect();
        for one in due {
            self.change_schedules(|all| if let Some(each) = all.iter_mut().find(|each| each.id == one.id) {
                each.last = now;
                each.next = each.every.next(now, now, each.zone).unwrap_or(0);
                each.on = each.next > 0;
            });
            // The server was off for a long time. A morning's work is not wanted at night.
            if now > one.next + 6 * 60 * MINUTE && !matches!(one.every, Every::Once { .. }) {
                continue;
            }
            self.fire(one);
        }
    }

    fn fire(self: &Arc<Self>, one: Schedule) {
        let hub = self.clone();
        tokio::spawn(async move {
            let before = hub.chat(&one.chat).ok();
            if before.as_ref().is_some_and(|chat| chat.is_busy()) {
                hub.change_schedules(|all| if let Some(each) = all.iter_mut().find(|each| each.id == one.id) { each.why = "The last one was still at work, so this one was left out.".into() });
                return;
            }
            let done = match before.filter(|_| one.same) {
                Some(chat) => hub.say(&chat.id, &one.new.text, one.new.images.clone(), &one.new.files).map(|()| chat.id.clone()),
                None => hub.new_chat(NewChat { title: one.name.clone(), ..one.new.clone() }).await.map(|about| about.id),
            };
            let why = done.as_ref().err().map(|why| format!("{why:#}")).unwrap_or_default();
            if !why.is_empty() {
                hub.tell_news("failed", "", &format!("{} could not start", if one.name.is_empty() { "A scheduled task" } else { &one.name }), &why);
            }
            hub.change_schedules(|all| if let Some(each) = all.iter_mut().find(|each| each.id == one.id) { each.why = why; if let Ok(chat) = done { each.chat = chat } });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_time_is_right() {
        // Sunday, 27 December 2026, 20:16 UTC, which is Monday 01:46 in India.
        let now = 1_798_402_560_000;
        let work = Every::Days { days: vec![0, 1, 2, 3, 4], minute: 9 * 60 };
        let at = work.next(now, 0, 330).unwrap();
        assert_eq!((at - now) / MINUTE, 7 * 60 + 14);
        assert_eq!(work.next(at, at, 330).unwrap() - at, DAY);
        // In London it is still Sunday.
        assert_eq!((work.next(now, 0, 0).unwrap() - now) / MINUTE, 12 * 60 + 44);
        let sundays = Every::Days { days: vec![6], minute: 60 };
        assert_eq!((sundays.next(now, 0, 330).unwrap() - now) / MINUTE, 6 * 1440 - 46);
        assert_eq!(Every::Hours { hours: 6 }.next(now, now, 0), Some(now + 360 * MINUTE));
        assert!(Every::Hours { hours: 1 }.next(now, now - DAY, 0).unwrap() > now);
        assert_eq!(Every::Once { at: now + 5 }.next(now, 0, 0), Some(now + 5));
        assert_eq!(Every::Once { at: now - 5 }.next(now, now, 0), None);
    }
}
