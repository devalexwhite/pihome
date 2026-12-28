mod draw;
use super::ui::Rect;
use serde_json::Value;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum State {
    Input,
    Working,
    Pr,
    Idle,
}
impl State {
    pub fn classify(status: &str, pending: bool, pr: Option<u64>) -> Option<Self> {
        if pending || status == "waiting" {
            Some(Self::Input)
        } else if matches!(status, "preparing" | "queued" | "starting" | "running") {
            Some(Self::Working)
        } else {
            pr.map(|_| Self::Pr)
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    pub id: String,
    pub title: String,
    pub device: String,
    pub state: State,
    pub pr: Option<u64>,
    pub environment: Option<String>,
    pub endpoint: Option<String>,
}
impl Session {
    fn same_thread(&self, other: &Self) -> bool {
        self.id == other.id
            && self.environment == other.environment
            && self.endpoint == other.endpoint
    }
}
#[derive(PartialEq, Debug)]
pub struct Question {
    pub id: String,
    prompt: String,
    choices: Vec<String>,
}
impl Question {
    pub fn parse(id: String, v: &Value) -> Option<Self> {
        let mut choices = vec![];
        let mut prompts = vec![];
        if let Some(qs) = v["questions"].as_array() {
            for q in qs {
                let mut prompt = q["question"].as_str()?.to_owned();
                for opt in q["options"].as_array().into_iter().flatten() {
                    let label = opt["label"].as_str().or_else(|| opt.as_str())?;
                    if qs.len() == 1 {
                        choices.push(label.into())
                    }
                    prompt.push_str(&format!("\n• {label}"));
                    if let Some(desc) = opt["description"].as_str().filter(|d| !d.is_empty()) {
                        prompt.push_str(&format!(" — {desc}"))
                    }
                }
                prompts.push(prompt);
            }
        }
        let prompt = if prompts.is_empty() {
            v["text"].as_str()?.to_owned()
        } else {
            prompts.join("\n")
        };
        if prompt.trim().is_empty() {
            return None;
        }
        Some(Self {
            id,
            prompt,
            choices,
        })
    }
}
#[derive(PartialEq)]
pub struct Chat {
    pub messages: Vec<(bool, String)>,
    pub question: Option<Question>,
}
pub enum Action {
    List,
    Read(Session),
    Answer(Session, String, String),
    Install,
}
pub enum Reply {
    Missing,
    List(Option<Vec<Session>>),
    Chat(Session, Option<Chat>),
    Answered(Session, bool),
    Installed(bool),
}

const PANEL: i32 = 368;
const ROW: i32 = 64;
const GAP: i32 = 16;
const MAX_HEIGHT: i32 = super::HEIGHT as i32 / 2;
const WINDOW: Rect = Rect(64, 32, 672, 416);
const CLOSE: Rect = Rect(608, 8, 56, 48);
const INSTALL: Rect = Rect(176, 312, 320, 56);
const ANSWER: Rect = Rect(464, 352, 192, 48);
const CANCEL: Rect = Rect(16, 352, 136, 48);
const POP: Duration = Duration::from_millis(240);
const SLIDE: Duration = Duration::from_millis(180);

#[derive(Default, PartialEq)]
enum Setup {
    #[default]
    Missing,
    Installing,
    Failed,
    Installed,
}

#[derive(Default)]
pub struct Module {
    pub open: bool,
    slide: Duration,
    pop: Duration,
    closing: bool,
    origin: i32,
    origin_x: i32,
    sessions: Option<Vec<Session>>,
    list_offset: i32,
    pressed: Option<(Session, i32, i32)>,
    list_failed: bool,
    setup: Option<Setup>,
    selected: Option<Session>,
    chat: Option<Chat>,
    scroll: i32,
    lines: Vec<(String, String)>,
    error: Option<&'static str>,
    editing: bool,
    draft: String,
    symbols: bool,
    choice_page: usize,
    pending: Option<Action>,
    busy: bool,
    sending: bool,
    now: Duration,
    next: Duration,
}

impl Module {
    pub fn toggle(&mut self) {
        self.open = !self.open;
        self.list_offset = 0;
        self.pressed = None;
        self.next = Duration::ZERO;
        if self.open {
            self.sessions = None;
            self.list_failed = false
        }
    }
    pub fn modal(&self) -> bool {
        self.selected.is_some() || self.setup.is_some()
    }
    pub fn update(&mut self, now: Duration) {
        let dt = now.saturating_sub(self.now);
        self.now = now;
        self.slide = if self.open {
            (self.slide + dt).min(SLIDE)
        } else {
            self.slide.saturating_sub(dt)
        };
        if self.closing {
            self.pop = self.pop.saturating_sub(dt);
            if self.pop.is_zero() {
                self.closing = false;
                self.selected = None;
                self.setup = None;
                self.chat = None;
                self.lines.clear();
                self.error = None;
                self.scroll = 0;
                self.reset_answer();
                self.next = Duration::ZERO;
            }
        } else if self.modal() {
            self.pop = (self.pop + dt).min(POP)
        }
    }
    pub fn animating(&self) -> bool {
        self.slide != if self.open { SLIDE } else { Duration::ZERO }
            || self.closing
            || (self.modal() && self.pop < POP)
    }
    pub fn request(&mut self) -> Option<Action> {
        if self.busy || self.closing {
            return None;
        }
        let job = if let Some(job) = self.pending.take() {
            job
        } else if !self.open || self.setup.is_some() || self.now < self.next || self.editing {
            return None;
        } else if let Some(s) = &self.selected {
            Action::Read(s.clone())
        } else {
            Action::List
        };
        self.sending = matches!(job, Action::Answer(..));
        self.busy = true;
        Some(job)
    }
    pub fn receive(&mut self, reply: Reply) {
        self.sending = false;
        self.busy = false;
        // Poll from completion so a slow request never creates a backlog.
        let interval = match &reply {
            Reply::List(Some(_)) | Reply::Chat(_, Some(_)) => 1,
            _ => 4,
        };
        self.next = self.now + Duration::from_secs(interval);
        match reply {
            Reply::Missing if self.open => {
                self.open = false;
                self.selected = None;
                self.setup = Some(Setup::Missing);
                self.origin = 328;
                self.origin_x = 536;
            }
            Reply::Installed(ok) => {
                self.setup = Some(if ok { Setup::Installed } else { Setup::Failed })
            }
            Reply::List(list) if self.open => {
                if self.selected.is_some() {
                    self.next = Duration::ZERO;
                    return;
                }
                self.list_failed = list.is_none();
                self.sessions = list;
                self.list_offset = self.list_offset.min(self.list_max());
            }
            Reply::Chat(s, chat)
                if self
                    .selected
                    .as_ref()
                    .is_some_and(|current| current.same_thread(&s)) =>
            {
                if let Some(rows) = &mut self.sessions {
                    rows.retain_mut(|row| {
                        if row.same_thread(&s) {
                            if s.state == State::Idle {
                                return false;
                            }
                            row.clone_from(&s);
                        }
                        true
                    });
                    self.list_offset = self.list_offset.min(self.list_max());
                }
                self.selected = Some(s);
                if self.chat == chat {
                    return;
                }
                if self.chat.as_ref().and_then(|c| c.question.as_ref())
                    != chat.as_ref().and_then(|c| c.question.as_ref())
                {
                    self.reset_answer();
                    self.error = None;
                }
                let old_max = self.max_scroll();
                self.lines = chat.as_ref().map(draw::lines).unwrap_or_default();
                self.chat = chat;
                if self.scroll > 0 {
                    self.scroll =
                        (self.scroll + self.max_scroll() - old_max).clamp(0, self.max_scroll())
                }
            }
            Reply::Answered(s, ok) if self.selected.as_ref() == Some(&s) => {
                if ok {
                    self.reset_answer();
                    self.chat = None;
                    self.lines.clear();
                }
                self.error = (!ok).then_some("Answer failed");
                self.next = Duration::ZERO;
            }
            _ => self.next = Duration::ZERO,
        }
    }
    fn reset_answer(&mut self) {
        self.editing = false;
        self.draft.clear();
        self.symbols = false;
        self.choice_page = 0
    }
    fn count(&self) -> usize {
        self.sessions.as_ref().map_or(0, Vec::len)
    }
    fn content_height(&self) -> i32 {
        self.count().max(1) as i32 * ROW - GAP
    }
    fn list_max(&self) -> i32 {
        (self.content_height() - MAX_HEIGHT).max(0)
    }
    pub fn panel_size(&self) -> (i32, i32) {
        (PANEL, self.content_height().min(MAX_HEIGHT))
    }
    pub fn progress(&self) -> f64 {
        self.slide.as_secs_f64() / SLIDE.as_secs_f64()
    }
    pub fn panel_bounds(&self, anchor: Option<(i32, i32)>) -> Rect {
        let (w, height) = self.panel_size();
        let ease = (1. - self.progress()).powi(3);
        if let Some((x, y)) = anchor {
            let p = super::widgets::clamp(x, y, w, height);
            let y = if p.y + height / 2 < super::HEIGHT as i32 / 2 {
                p.y - ((p.y + height) as f64 * ease).round() as i32
            } else {
                p.y + ((super::HEIGHT as i32 - p.y) as f64 * ease).round() as i32
            };
            Rect(p.x, y, w, height)
        } else {
            Rect(
                720 - PANEL,
                464 - height + ((height + 16) as f64 * ease).round() as i32,
                PANEL,
                height,
            )
        }
    }
    #[cfg(test)]
    fn panel(&self) -> Rect {
        self.panel_bounds(None)
    }
    pub fn cancel_press(&mut self) {
        self.pressed = None;
    }
    fn question(&self) -> Option<&Question> {
        self.chat.as_ref()?.question.as_ref()
    }
    fn max_scroll(&self) -> i32 {
        (self.lines.len() as i32 * 24 + 16 - if self.question().is_some() { 264 } else { 328 })
            .max(0)
    }
    pub fn scroll(&mut self, delta: i32) {
        if !self.editing {
            self.scroll = self
                .scroll
                .saturating_sub(delta)
                .clamp(0, self.max_scroll())
        }
    }
    fn row_at_in(&self, bounds: Rect, x: i32, y: i32) -> Option<(&Session, i32)> {
        let (_, local) = bounds.local(x, y)?;
        let at = local + self.list_offset;
        if at % ROW >= ROW - GAP {
            return None;
        }
        let s = self.sessions.as_ref()?.get((at / ROW) as usize)?;
        Some((s, bounds.1 + at / ROW * ROW - self.list_offset + 24))
    }
    #[cfg(test)]
    pub fn tap_panel(&mut self, x: i32, y: i32) -> bool {
        self.tap_panel_in(self.panel(), x, y)
    }
    pub fn tap_panel_in(&mut self, bounds: Rect, x: i32, y: i32) -> bool {
        self.pressed = None;
        if !self.open || bounds.local(x, y).is_none() {
            return false;
        }
        if self.list_failed {
            self.next = Duration::ZERO
        } else if let Some((s, _)) = self.row_at_in(bounds, x, y) {
            self.pressed = Some((s.clone(), x, y));
        }
        true
    }
    #[cfg(test)]
    pub fn scroll_panel(&mut self, x: i32, y: i32, delta: i32) {
        self.scroll_panel_in(self.panel(), x, y, delta);
    }
    pub fn scroll_panel_in(&mut self, bounds: Rect, x: i32, y: i32, delta: i32) {
        if !self.open || bounds.local(x, y).is_none() {
            return;
        }
        self.list_offset = self
            .list_offset
            .saturating_add(delta)
            .clamp(0, self.list_max());
        if let Some((_, _, start)) = &mut self.pressed {
            *start = start.saturating_sub(delta);
            if start.abs_diff(y) > 6 {
                self.pressed = None
            }
        }
    }
    #[cfg(test)]
    pub fn release(&mut self, x: i32, y: i32) {
        self.release_in(self.panel(), x, y);
    }
    pub fn release_in(&mut self, bounds: Rect, x: i32, y: i32) {
        let Some((pressed, start_x, start_y)) = self.pressed.take() else {
            return;
        };
        if start_x.abs_diff(x) > 8 || start_y.abs_diff(y) > 12 {
            return;
        }
        if let Some((s, origin)) = self.row_at_in(bounds, x, y) {
            if *s == pressed {
                self.selected = Some(pressed);
                self.origin = origin;
                self.origin_x = bounds.0 + bounds.2 / 2;
                self.next = Duration::ZERO;
            }
        }
    }
    pub fn tap_modal(&mut self, x: i32, y: i32) {
        if self.sending || self.pop < POP || self.closing || self.setup == Some(Setup::Installing) {
            return;
        }
        let Some((x, y)) = WINDOW.local(x, y) else {
            self.close();
            return;
        };
        if CLOSE.local(x, y).is_some() {
            self.close();
            return;
        }
        if let Some(stage) = &self.setup {
            if INSTALL.local(x, y).is_some() {
                if *stage == Setup::Installed {
                    self.close()
                } else {
                    self.setup = Some(Setup::Installing);
                    self.pending = Some(Action::Install)
                }
            }
        } else if self.editing {
            if CANCEL.local(x, y).is_some() {
                self.reset_answer();
                self.error = None
            } else if ANSWER.local(x, y).is_some() && !self.draft.trim().is_empty() && !self.busy {
                if let (Some(s), Some(q)) = (&self.selected, self.question()) {
                    self.pending =
                        Some(Action::Answer(s.clone(), q.id.clone(), self.draft.clone()));
                    self.error = None;
                }
            } else if let Some((rect, key)) = self
                .keys()
                .into_iter()
                .find(|(r, _)| r.local(x, y).is_some())
            {
                if self.choosing() && rect.1 < 296 {
                    self.draft = key;
                    return;
                }
                match key.as_str() {
                    "DEL" => {
                        self.draft.pop();
                    }
                    "123" | "ABC" => self.symbols = !self.symbols,
                    "SPACE" => self.draft.push(' '),
                    "MORE" => {
                        self.choice_page = (self.choice_page + 3)
                            % self.question().unwrap().choices.len().next_multiple_of(3)
                    }
                    "TYPE" => self.choice_page = usize::MAX,
                    _ => self.draft.push_str(&key),
                }
            }
        } else if ANSWER.local(x, y).is_some() && self.question().is_some() {
            self.editing = true
        }
    }
    fn close(&mut self) {
        self.closing = true
    }
    fn choosing(&self) -> bool {
        self.question()
            .is_some_and(|q| self.choice_page < q.choices.len())
    }
    fn keys(&self) -> Vec<(Rect, String)> {
        let mut keys = vec![];
        if self.choosing() {
            let choices = &self.question().unwrap().choices;
            for (i, label) in choices.iter().skip(self.choice_page).take(3).enumerate() {
                keys.push((Rect(16, 128 + i as i32 * 56, 640, 48), label.clone()))
            }
            keys.push((Rect(16, 296, 144, 48), "TYPE".into()));
            if choices.len() > 3 {
                keys.push((Rect(512, 296, 144, 48), "MORE".into()))
            }
        } else {
            let rows = if self.symbols {
                ["1234567890", "-/:;()$&@?", ".,!_+=#"]
            } else {
                ["qwertyuiop", "asdfghjkl", "zxcvbnm"]
            };
            for (i, row) in rows.iter().enumerate() {
                for (j, ch) in row.chars().enumerate() {
                    keys.push((
                        Rect(
                            20 + (10 - row.len() as i32) * 30 + j as i32 * 64,
                            128 + i as i32 * 56,
                            56,
                            48,
                        ),
                        ch.to_string(),
                    ))
                }
            }
            keys.push((
                Rect(20, 296, 120, 48),
                if self.symbols { "ABC" } else { "123" }.into(),
            ));
            keys.push((Rect(148, 296, 376, 48), "SPACE".into()));
            keys.push((Rect(532, 296, 120, 48), "DEL".into()));
        }
        keys
    }
}
pub use draw::icon;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn session(state: State) -> Session {
        Session {
            id: "id".into(),
            title: "A long title with enough words to reach the edge".into(),
            device: "Studio".into(),
            state,
            pr: (state == State::Pr).then_some(42),
            environment: None,
            endpoint: None,
        }
    }
    fn open() -> Module {
        let mut m = Module::default();
        m.toggle();
        assert!(matches!(m.request(), Some(Action::List)));
        m.receive(Reply::List(Some(vec![
            session(State::Input),
            session(State::Working),
            session(State::Pr),
        ])));
        m.update(SLIDE);
        m
    }
    #[test]
    fn refreshes_list_and_open_chat_without_taps_or_overlapping_reads() {
        let mut m = open();
        m.update(Duration::from_secs(1));
        assert!(matches!(m.request(), Some(Action::List)));
        m.receive(Reply::List(Some(vec![session(State::Working)])));
        assert!(m.tap_panel(560, 440));
        m.release(560, 440);
        let Some(Action::Read(mut s)) = m.request() else {
            panic!()
        };
        let chat = || {
            Some(Chat {
                messages: vec![(true, "Check build".into())],
                question: None,
            })
        };
        m.receive(Reply::Chat(s.clone(), chat()));
        m.update(Duration::from_secs(2));
        assert!(matches!(m.request(), Some(Action::Read(_))));
        m.update(Duration::from_secs(4));
        assert!(m.request().is_none());
        s.title = "Build report".into();
        s.state = State::Idle;
        m.receive(Reply::Chat(s.clone(), chat()));
        assert_eq!(m.selected.as_ref(), Some(&s));
        assert_eq!(m.count(), 0);
        m.update(Duration::from_secs(5));
        assert!(matches!(m.request(), Some(Action::Read(target)) if target == s));
        let mut updated = chat().unwrap();
        updated.messages.push((false, "Passed".into()));
        m.receive(Reply::Chat(s, Some(updated)));
        assert!(m.lines.iter().any(|(_, text)| text == "Passed"));
        assert_eq!(m.scroll, 0);
    }

    #[test]
    fn only_pending_questions_allow_answers() {
        let mut m = open();
        assert!(m.tap_panel(560, 324));
        m.release(560, 324);
        m.update(SLIDE + POP);
        let Some(Action::Read(s)) = m.request() else {
            panic!()
        };
        assert_eq!(s.state, State::Input);
        m.receive(Reply::Chat(
            s.clone(),
            Some(Chat {
                messages: vec![],
                question: None,
            }),
        ));
        m.tap_modal(600, 410);
        assert!(!m.editing);
        let question = Question::parse(
            "q".into(),
            &json!({"questions":[{"question":"Which release?","options":[{"label":"Preview"}]}]}),
        );
        m.receive(Reply::Chat(
            s.clone(),
            Some(Chat {
                messages: vec![],
                question,
            }),
        ));
        m.tap_modal(600, 410);
        m.tap_modal(400, 182);
        assert!(m.request().is_none());
        m.tap_modal(600, 410);
        assert!(
            matches!(m.request(),Some(Action::Answer(target,id,text)) if target==s && id=="q" && text=="Preview")
        );
        m.tap_modal(600, 410);
        assert!(m.request().is_none());
    }
    #[test]
    fn installation_requires_explicit_tap() {
        let mut m = Module::default();
        m.toggle();
        m.receive(Reply::Missing);
        m.update(POP);
        assert!(m.modal() && m.request().is_none());
        m.tap_modal(400, 370);
        assert!(matches!(m.request(), Some(Action::Install)));
        m.receive(Reply::Installed(true));
        m.tap_modal(400, 370);
        m.update(POP * 2);
        assert!(!m.modal() && !m.open);
    }
    #[test]
    fn active_or_open_pr_only() {
        assert_eq!(State::classify("completed", false, None), None);
        assert_eq!(
            State::classify("completed", false, Some(42)),
            Some(State::Pr)
        );
        assert_eq!(
            State::classify("running", false, None),
            Some(State::Working)
        );
        assert_eq!(
            State::classify("running", true, Some(42)),
            Some(State::Input)
        );
    }
    #[test]
    fn overflow_scrolls_without_opening_then_taps_the_visible_session() {
        let mut m = open();
        let mut rows = vec![session(State::Working); 7];
        rows[6].id = "last".into();
        m.receive(Reply::List(Some(rows)));
        assert_eq!(m.panel().3, 240);
        assert!(m.tap_panel(600, 438));
        m.scroll_panel(600, 438, 192);
        m.release(600, 246);
        assert!(!m.modal());
        assert_eq!(m.list_offset, 192);
        m.tap_panel(600, 438);
        m.release(600, 438);
        assert_eq!(m.selected.unwrap().id, "last");
    }
    #[test]
    fn overlay_preserves_landscape_and_separates_rows() {
        use crate::dashboard::ui::Fonts;
        use cairo::{Context, Format, ImageSurface};
        let m = open();
        let fonts = Fonts::load().unwrap();
        for dark in [true, false] {
            let image = ImageSurface::create(Format::ARgb32, 800, 480).unwrap();
            let c = Context::new(&image).unwrap();
            m.draw_panel(&c, &fonts, dark).unwrap();
            image
                .with_data(|bytes| {
                    let pixel =
                        |x: usize, y: usize| &bytes[(y * 800 + x) * 4..(y * 800 + x + 1) * 4];
                    assert_eq!(pixel(496, 284), [0; 4]);
                    for y in [344, 408] {
                        assert_eq!(pixel(376, y), [0; 4]);
                        assert_ne!(pixel(496, y), [0; 4]);
                        assert_eq!(pixel(496, y + 1), [0; 4]);
                    }
                    assert_eq!(pixel(496, 468), [0; 4]);
                })
                .unwrap();
        }
    }
}
