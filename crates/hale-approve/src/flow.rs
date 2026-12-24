//! Which request is on the screen, and what becomes of it.
//!
//! One rule stands above the rest: an approval only ever leaves for exactly the request that is on the
//! screen, read to its end, unchanged, not expired, and with the password where one is asked for.

use crate::{
    pam::Proof,
    wire::{Event, Needs, Order, Pending},
};
use hale_ui::{App, Code, Cx, Env, Key, Node, Press, Secret, Sender, Words, t};

/// How long the key has to be held.
pub const HOLD: f32 = hale_ui::tokens::MOTION_HOLD_TO_APPROVE;
/// Keys in the first moment of a page were meant for what was there before.
const BLINK: f64 = 500.0;
/// Wrong passwords before the screen closes.
const TRIES: u8 = 5;
/// Seconds without any keyboard before the desktop comes back.
const DEAF: u8 = 12;

/// Everything that is not the screen itself.
pub trait Outside {
    /// Begins to listen to the system service; what it says arrives as [`Msg::Heard`].
    fn open(&mut self, to: Sender<Msg>);
    /// Says something to the system service. False when it does not hear us.
    fn tell(&mut self, order: &Order<'_>) -> bool;
    /// Checks a password; the answer arrives as [`Msg::Checked`] with the same `hash`.
    fn check(&mut self, uid: u32, password: Secret, hash: String, to: Sender<Msg>);
    /// Milliseconds since 1970.
    fn now(&self) -> i64;
    /// The hour and minute on the wall at that time.
    fn clock(&self, at: i64) -> (u8, u8);
    /// The name of an account.
    fn account(&self, uid: u32) -> Option<String>;
    /// Called every second: the screen still works.
    fn alive(&mut self);
    /// The screen is about to close.
    fn leaving(&mut self);
}

/// What can happen.
#[derive(Clone, Debug)]
pub enum Msg {
    /// The system service said something.
    Heard(Event),
    /// The system service is gone.
    Lost,
    /// A second went by.
    Tick,
    /// The time of the page with this number is over.
    Due(u32),
    /// The password as typed so far.
    Typed(Secret),
    /// Show or hide the password.
    Reveal,
    /// Check the password.
    Submit,
    /// The password was checked for the request with this hash.
    Checked {
        /// The request that was on the screen.
        hash: String,
        /// What came out.
        proof: Proof,
    },
    /// The key was held to the end on this request.
    Approve {
        /// Its name.
        id: String,
        /// Its content.
        hash: String,
    },
}

/// Where the person is with the request on the screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Typing the password.
    Password {
        /// What is typed.
        typed: Secret,
        /// It can be read.
        shown: bool,
        /// What was wrong with the last one.
        wrong: Words,
    },
    /// The password, so many letters long, is being checked.
    Checking(usize),
    /// The key can be held.
    Hold,
}

/// The request on the screen.
#[derive(Clone, Debug)]
pub struct Asking {
    /// Exactly what is shown.
    pub item: Pending,
    /// What comes next.
    pub step: Step,
    /// The password was right for this very request.
    pub proven: bool,
    /// It is not the same any more as a moment ago.
    pub changed: bool,
}

impl Asking {
    fn new(item: Pending, changed: bool) -> Self {
        let step = match item.needs {
            Needs::Hold => Step::Hold,
            Needs::Password => Step::typing(Words::default()),
        };
        Self { item, step, proven: false, changed }
    }
}

impl Step {
    fn typing(wrong: Words) -> Self {
        Step::Password { typed: Secret::default(), shown: false, wrong }
    }
}

/// How something ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// Approved.
    Yes,
    /// Refused; nothing changed.
    No,
    /// Something did not work.
    Bad,
}

/// What the screen shows.
#[derive(Clone, Debug)]
pub enum Page {
    /// The system service has not said anything yet. `true`: this takes longer than it should.
    Opening(bool),
    /// A request.
    Asking(Box<Asking>),
    /// The answer is on its way.
    Sent {
        /// The request.
        id: String,
        /// The person agreed.
        yes: bool,
    },
    /// How it ended.
    Said {
        /// Well or not.
        end: End,
        /// In a few words.
        title: Words,
        /// What else to know.
        text: Words,
        /// The screen closes even when more is waiting.
        last: bool,
    },
    /// Nothing is waiting.
    Nothing,
}

impl Page {
    /// How long it stays without a key.
    fn time(&self) -> Option<f64> {
        match self {
            Page::Opening(false) => Some(700.0),
            Page::Opening(true) => Some(8000.0),
            Page::Asking(_) => None,
            Page::Sent { .. } => Some(20_000.0),
            Page::Said { end: End::Yes, .. } => Some(1600.0),
            Page::Said { end: End::No, .. } => Some(1300.0),
            Page::Said { end: End::Bad, .. } => Some(12_000.0),
            Page::Nothing => Some(3000.0),
        }
    }
}

/// The program behind the screen.
pub struct Flow<O> {
    pub(crate) outside: O,
    /// Everything the system service says is waiting.
    items: Vec<Pending>,
    /// Requests that are settled as far as this screen is concerned.
    settled: Vec<String>,
    /// The last request that was shown; it stays in view while its answer is on the way.
    pub(crate) last: Option<Pending>,
    pub(crate) page: Page,
    turn: u32,
    pub(crate) since: f64,
    tries: u8,
    deaf: u8,
}

impl<O: Outside> Flow<O> {
    /// A screen that has not heard of anything yet.
    pub fn new(outside: O) -> Self {
        let page = Page::Opening(false);
        let (items, settled) = (Vec::new(), Vec::new());
        Self { outside, items, settled, last: None, page, turn: 0, since: 0.0, tries: 0, deaf: 0 }
    }

    /// What is on the screen.
    pub fn page(&self) -> &Page {
        &self.page
    }

    /// The world outside, for tests.
    pub fn outside(&self) -> &O {
        &self.outside
    }

    /// Which request this is, and how many there are.
    pub(crate) fn count(&self) -> (usize, usize) {
        let now = self.settled.len() + 1;
        (now, now + self.waiting().count().saturating_sub(1))
    }

    fn waiting(&self) -> impl Iterator<Item = &Pending> {
        self.items.iter().filter(|i| !self.settled.contains(&i.id) && !self.expired(i))
    }

    fn turn_to(&mut self, page: Page, cx: &mut Cx<Msg>) {
        if let Page::Asking(a) = &page {
            self.last = Some(a.item.clone());
        }
        self.page = page;
        self.turn += 1;
        self.since = cx.now();
        cx.unfocus();
        if let Some(ms) = self.page.time() {
            cx.after(ms, Msg::Due(self.turn));
        }
    }

    fn leave(&mut self, cx: &mut Cx<Msg>) {
        self.outside.leaving();
        cx.quit(0);
    }

    /// The oldest request that still waits, or the end.
    fn next(&mut self, cx: &mut Cx<Msg>) {
        let oldest = self.waiting().min_by(|a, b| (a.created, &a.id).cmp(&(b.created, &b.id))).cloned();
        match oldest {
            Some(item) => self.turn_to(Page::Asking(Box::new(Asking::new(item, false))), cx),
            None if self.last.is_none() => self.turn_to(Page::Nothing, cx),
            None => self.leave(cx),
        }
    }

    fn say(&mut self, end: End, title: Words, text: Words, cx: &mut Cx<Msg>) {
        self.turn_to(Page::Said { end, title, text, last: false }, cx);
    }

    /// The request on the screen is no longer one that can be answered.
    fn gone(&mut self, title: Words, cx: &mut Cx<Msg>) {
        if let Page::Asking(a) = &self.page {
            self.settled.push(a.item.id.clone());
        }
        self.say(End::No, title, t("Hiçbir şey değişmedi.", "Nothing was changed."), cx);
    }

    fn expired(&self, item: &Pending) -> bool {
        item.expires <= self.outside.now()
    }

    fn heard(&mut self, event: Event, cx: &mut Cx<Msg>) {
        match event {
            // The screen is open already.
            Event::Show => {}
            Event::Pending(items) => {
                self.items = items;
                match &self.page {
                    Page::Opening(_) | Page::Nothing => {
                        if matches!(self.page, Page::Opening(_)) || self.waiting().next().is_some() {
                            self.next(cx);
                        }
                    }
                    Page::Asking(a) => match self.items.iter().find(|i| i.id == a.item.id) {
                        Some(now) if *now == a.item => {}
                        Some(now) => {
                            let now = Asking::new(now.clone(), true);
                            self.turn_to(Page::Asking(Box::new(now)), cx);
                        }
                        None if self.expired(&a.item) => self.gone(too_late(), cx),
                        None => self.gone(t("Bu istek geri çekildi.", "This request was withdrawn."), cx),
                    },
                    Page::Sent { .. } | Page::Said { .. } => {}
                }
            }
            Event::Result { id, ok, text } => {
                let Page::Sent { id: ours, yes } = &self.page else { return };
                if *ours != id {
                    return;
                }
                let yes = *yes;
                if ok || !yes {
                    self.settled.push(id);
                }
                match (ok, yes) {
                    (true, true) => {
                        let text = if text.is_empty() { t("Onayladın", "Approved") } else { text };
                        self.say(End::Yes, text, Words::default(), cx);
                    }
                    (_, false) => self.say(End::No, t("Vazgeçtin", "Refused"), text, cx),
                    // It comes again when it still waits, perhaps in another form.
                    (false, true) => {
                        let title = t("Onayın geçerli olmadı", "Your approval did not count");
                        self.say(End::Bad, title, text, cx);
                    }
                }
            }
        }
    }

    fn lost(&mut self, cx: &mut Cx<Msg>) {
        let (title, text) = match &self.page {
            Page::Said { .. } | Page::Nothing => return,
            Page::Sent { yes: true, .. } => (
                t("Yanıt gelmedi", "No answer came"),
                t(
                    "Onayın gönderildi, ama sistem ne yaptığını söylemedi. Akış’ta görebilirsin.",
                    "Your approval was sent, but the system did not say what it did. You can see it in the flow.",
                ),
            ),
            _ => (
                t("Sisteme ulaşılamıyor", "The system cannot be reached"),
                t(
                    "Hiçbir şey değişmedi. Biraz sonra yeniden dene. Yine olmazsa bilgisayarı yeniden başlat.",
                    "Nothing was changed. Try again in a moment. If it still fails, restart the computer.",
                ),
            ),
        };
        self.turn_to(Page::Said { end: End::Bad, title, text, last: true }, cx);
    }

    fn approve(&mut self, id: &str, hash: &str, cx: &mut Cx<Msg>) {
        let Page::Asking(a) = &self.page else { return };
        let item = &a.item;
        let shown = item.id == id && item.hash == hash && a.step == Step::Hold;
        let proven = item.needs == Needs::Hold || a.proven;
        if !shown || !proven || !self.items.contains(item) {
            return;
        }
        if self.expired(item) {
            return self.gone(too_late(), cx);
        }
        let sent = self.outside.tell(&Order::Approve { id, hash, with: item.needs });
        if sent { self.turn_to(Page::Sent { id: id.to_owned(), yes: true }, cx) } else { self.lost(cx) }
    }

    fn refuse(&mut self, cx: &mut Cx<Msg>) {
        let Page::Asking(a) = &self.page else { return };
        let id = a.item.id.clone();
        if self.outside.tell(&Order::Refuse { id: &id }) {
            self.turn_to(Page::Sent { id, yes: false }, cx);
        } else {
            self.lost(cx);
        }
    }

    fn submit(&mut self, cx: &mut Cx<Msg>) {
        let Page::Asking(a) = &mut self.page else { return };
        let Step::Password { typed, .. } = &a.step else { return };
        if typed.reveal().is_empty() {
            return;
        }
        let typed = typed.clone();
        a.step = Step::Checking(typed.len());
        self.outside.check(a.item.uid, typed, a.item.hash.clone(), cx.sender());
    }

    fn checked(&mut self, hash: &str, proof: &Proof, cx: &mut Cx<Msg>) {
        let Page::Asking(a) = &mut self.page else { return };
        if !matches!(a.step, Step::Checking(_)) || a.item.hash != hash {
            return;
        }
        let wrong = match proof {
            Proof::Right => {
                (a.proven, a.step) = (true, Step::Hold);
                self.since = cx.now();
                return;
            }
            Proof::Wrong => t("Parola yanlış. Yeniden yaz.", "Wrong password. Type it again."),
            Proof::Broken(_) => {
                t("Parola denetlenemedi. Yeniden dene.", "The password could not be checked. Try again.")
            }
        };
        a.step = Step::typing(wrong);
        self.tries += 1;
        if self.tries >= TRIES {
            let title = t("Parola beş kez yanlış yazıldı", "The password was wrong five times");
            let text = t(
                "Hiçbir şey değişmedi. İstek beklemeye devam ediyor.",
                "Nothing was changed. The request is still waiting.",
            );
            self.turn_to(Page::Said { end: End::Bad, title, text, last: true }, cx);
        }
    }

    fn tick(&mut self, cx: &mut Cx<Msg>) {
        cx.after(1000.0, Msg::Tick);
        self.outside.alive();
        self.deaf = if cx.keyboard() { 0 } else { self.deaf + 1 };
        if self.deaf >= DEAF {
            return self.leave(cx);
        }
        if let Page::Asking(a) = &self.page
            && self.expired(&a.item)
        {
            self.gone(too_late(), cx);
        }
    }

    /// The page has been up long enough for keys to be meant for it.
    fn settled_in(&self, now: f64) -> bool {
        now - self.since >= BLINK
    }

    fn go_on(&mut self, cx: &mut Cx<Msg>) {
        match &self.page {
            Page::Opening(false) => self.turn_to(Page::Opening(true), cx),
            Page::Opening(true) => self.lost(cx),
            Page::Sent { yes: true, .. } => self.lost(cx),
            // No word about a refusal is as good as a refusal: nothing was approved.
            Page::Sent { .. } | Page::Nothing | Page::Said { last: true, .. } => self.leave(cx),
            Page::Said { .. } => self.next(cx),
            Page::Asking(_) => {}
        }
    }
}

fn too_late() -> Words {
    t("Bu isteğin süresi doldu", "This request has expired")
}

impl<O: Outside + 'static> App for Flow<O> {
    type Msg = Msg;

    fn start(&mut self, cx: &mut Cx<Msg>) {
        self.outside.open(cx.sender());
        self.turn_to(Page::Opening(false), cx);
        self.tick(cx);
    }

    fn view(&self, env: &Env) -> Node<Msg> {
        crate::view::view(self, env)
    }

    fn update(&mut self, msg: Msg, cx: &mut Cx<Msg>) {
        match msg {
            Msg::Heard(event) => self.heard(event, cx),
            Msg::Lost => self.lost(cx),
            Msg::Tick => self.tick(cx),
            Msg::Due(turn) if turn == self.turn => self.go_on(cx),
            Msg::Due(_) => {}
            Msg::Typed(new) => {
                let ready = self.settled_in(cx.now());
                if let Page::Asking(a) = &mut self.page
                    && let Step::Password { typed, wrong, .. } = &mut a.step
                    && ready
                {
                    *typed = new;
                    *wrong = Words::default();
                }
            }
            Msg::Reveal => {
                if let Page::Asking(a) = &mut self.page
                    && let Step::Password { shown, .. } = &mut a.step
                {
                    *shown = !*shown;
                }
            }
            Msg::Submit => self.submit(cx),
            Msg::Checked { hash, proof } => self.checked(&hash, &proof, cx),
            Msg::Approve { id, hash } => self.approve(&id, &hash, cx),
        }
    }

    fn key(&mut self, key: &Key, cx: &mut Cx<Msg>) {
        if key.press != Press::Down || !self.settled_in(cx.now()) {
            return;
        }
        match (key.code, &self.page) {
            (Code::Escape, Page::Asking(_)) => self.refuse(cx),
            (Code::Escape, Page::Opening(true)) => self.leave(cx),
            (Code::Escape | Code::Enter, Page::Said { .. } | Page::Nothing) => self.go_on(cx),
            _ => {}
        }
    }
}
