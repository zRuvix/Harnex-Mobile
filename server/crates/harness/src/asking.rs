//! Asking the person, and waiting for what they say. It is the same for every agent.

use crate::{
    allow::Verdict,
    chat::{Answer, Chat},
    hub::Hub,
    item::{Asks, Mood, State, What},
    store,
    tools::first_line,
};
use tokio_util::sync::CancellationToken;

impl Hub {
    /// Asks on the item of the tool that needs it, and waits. Gives back whether it runs in the sandbox.
    pub(crate) async fn permit(&self, chat: &Chat, stop: &CancellationToken, item: &str, verdict: Verdict) -> Result<bool, String> {
        let (why, always, grave, boxed) = match verdict {
            Verdict::Go { boxed } => return Ok(boxed),
            Verdict::No(why) => return Err(why),
            Verdict::Ask { why, always, grave, boxed } => (why, always, grave, boxed),
        };
        let id = store::new_id("q");
        let rule = always.clone();
        chat.tool(item, true, |tool| { tool.state = State::Asking; tool.asks = Some(Asks { id: id.clone(), why, always, grave }) });
        let tool = chat.item(item).and_then(|item| if let What::Tool(tool) = item.what { Some(*tool) } else { None }).unwrap_or_default();
        let about = if tool.detail.is_empty() { tool.title.clone() } else { first_line(&tool.detail, 120) };
        // A notification only offers a yes to what it shows whole, and to nothing that cannot be taken back.
        let wants = if !grave && (tool.detail.is_empty() || about == tool.detail.trim()) { "yes" } else { "look" };
        let answer = self.wait_for(chat, stop, &id, &about, wants).await;
        let ok = matches!(answer, Some(Answer::Yes | Answer::Always));
        chat.tool(item, true, |tool| { tool.state = if ok { State::Running } else { State::Denied }; tool.asks = None });
        match answer {
            Some(Answer::Yes) => Ok(boxed),
            Some(Answer::Always) => {
                if let Some(rule) = rule {
                    let project = chat.about().project;
                    if tool.name == "run" && !project.is_empty() { self.allow_command(&project, &rule) } else { chat.always.lock().unwrap().insert(rule); }
                }
                Ok(boxed)
            }
            Some(Answer::No { text } | Answer::Text { text }) if !text.trim().is_empty() => Err(format!("The person said no, and: {text}")),
            Some(_) => Err("The person does not want this. Do not try to get there another way. Go on without it, or ask what they want instead.".into()),
            None => Err("Stopped before the person answered.".into()),
        }
    }

    pub(crate) async fn wait_for(&self, chat: &Chat, stop: &CancellationToken, id: &str, about: &str, wants: &str) -> Option<Answer> {
        let (tell, wait) = tokio::sync::oneshot::channel();
        chat.asks.lock().unwrap().insert(id.into(), tell);
        chat.tell(|chat| { chat.mood = Mood::Asking; chat.now = about.into(); chat.fresh = true });
        self.news_asks(chat, about, id, wants);
        let answer = tokio::select! {
            answer = wait => answer.ok(),
            () = stop.cancelled() => None,
        };
        let left = { let mut asks = chat.asks.lock().unwrap(); asks.remove(id); asks.len() };
        if left == 0 {
            chat.mood(Mood::Working);
        }
        answer
    }
}
