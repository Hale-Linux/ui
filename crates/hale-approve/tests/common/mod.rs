//! A world for the approval screen in which every step can be watched.
#![allow(dead_code)]

use hale_approve::{
    flow::{Flow, Msg, Outside},
    pam::Proof,
    wire::{Order, understand},
};
use hale_ui::{Code, Lang, Mood, Options, Secret, Sender, headless::Stage};
use serde_json::{Value, json};
use std::{cell::RefCell, rc::Rc};

/// 23 December 2026, 14:34 in the pictures.
pub const NOW: i64 = 1_798_025_640_000;

/// What the screen did to the world, and what the world is like.
#[derive(Default)]
pub struct World {
    pub said: Vec<Value>,
    pub checks: Vec<(u32, String, String)>,
    pub now: i64,
    pub deaf: bool,
    pub ended: Vec<String>,
    pub alive: u32,
    pub left: bool,
}

pub struct Fake(Rc<RefCell<World>>);

impl Outside for Fake {
    fn open(&mut self, _: Sender<Msg>) {}

    fn tell(&mut self, order: &Order<'_>) -> bool {
        let mut w = self.0.borrow_mut();
        if !w.deaf {
            w.said.push(serde_json::from_slice(&order.line()).unwrap());
        }
        !w.deaf
    }

    fn check(&mut self, uid: u32, password: Secret, hash: String, _: Sender<Msg>) {
        self.0.borrow_mut().checks.push((uid, password.reveal().to_owned(), hash));
    }

    fn now(&self) -> i64 {
        self.0.borrow().now
    }

    fn clock(&self, at: i64) -> (u8, u8) {
        let minutes = at.div_euclid(60_000) + 3 * 60;
        (minutes.div_euclid(60).rem_euclid(24) as u8, minutes.rem_euclid(60) as u8)
    }

    fn account(&self, uid: u32) -> Option<String> {
        (uid == 1000).then(|| "deniz".to_owned())
    }

    fn ended(&self) -> Vec<String> {
        self.0.borrow().ended.clone()
    }

    fn alive(&mut self) {
        self.0.borrow_mut().alive += 1;
    }

    fn leaving(&mut self) {
        self.0.borrow_mut().left = true;
    }
}

pub struct Screen {
    pub stage: Stage<Flow<Fake>>,
    pub world: Rc<RefCell<World>>,
}

impl Screen {
    pub fn new(lang: Lang, width: u32, height: u32, scale: f32) -> Self {
        let world = Rc::new(RefCell::new(World { now: NOW, ..World::default() }));
        let options = Options { lang, mood: Mood::Approval, still: false };
        Self { stage: Stage::new(Flow::new(Fake(world.clone())), width, height, scale, options), world }
    }

    /// On a common screen, with these requests waiting, and used to by the person.
    pub fn with(items: &[Value]) -> Self {
        let mut s = Self::new(Lang::Tr, 1366, 768, 1.0);
        s.pending(items);
        s.pass(600.0);
        s
    }

    pub fn send(&mut self, msg: Msg) {
        self.stage.engine().send(msg);
        self.stage.settle();
    }

    /// A line from the system service.
    pub fn hears(&mut self, line: &Value) {
        let event = understand(line.to_string().as_bytes()).unwrap().expect("a known event");
        self.send(Msg::Heard(event));
    }

    pub fn pending(&mut self, items: &[Value]) {
        self.hears(&json!({"ev": "pending", "items": items}));
    }

    /// The session is locked, and so many requests wait behind it.
    pub fn locked(&mut self, uid: u32, count: u32) {
        self.hears(&json!({"ev": "pending", "items": [], "locked": {"uid": uid, "count": count}}));
    }

    pub fn result(&mut self, id: &str, ok: bool, tr: &str, en: &str) {
        self.hears(&json!({"ev": "result", "id": id, "ok": ok, "text": {"tr": tr, "en": en}}));
    }

    pub fn checked(&mut self, hash: &str, proof: Proof) {
        self.send(Msg::Checked { hash: hash.to_owned(), proof });
    }

    /// Time goes by on both clocks.
    pub fn pass(&mut self, ms: f64) {
        self.world.borrow_mut().now += ms as i64;
        self.stage.advance(ms);
    }

    /// What was said to the system service since the last call.
    pub fn said(&self) -> Vec<Value> {
        std::mem::take(&mut self.world.borrow_mut().said)
    }
}

/// The request of the drafts.
pub fn wifi() -> Value {
    json!({
        "id": "01WIFI", "hash": "h-wifi", "created": NOW - 120_000, "expires": NOW + 180_000, "uid": 1000,
        "title": {"tr": "Wi-Fi güç tasarrufu kapatılacak", "en": "Wi-Fi power saving will be turned off"},
        "rows": [
            {"label": {"tr": "Ne değişecek", "en": "What changes"},
             "text": {"tr": "Yeni bir dosya yazılır: /etc/NetworkManager/conf.d/90-hale-wifi.conf",
                      "en": "A new file is written: /etc/NetworkManager/conf.d/90-hale-wifi.conf"},
             "code": "[connection]\nwifi.powersave = 2"},
            {"label": {"tr": "Ne olacak", "en": "What happens"},
             "text": {"tr": "Wi-Fi bir kez kesilir, birkaç saniyede geri gelir. Pil biraz daha çabuk biter.",
                      "en": "Wi-Fi drops once and is back within a few seconds. The battery runs down a little faster."}}
        ],
        "undo": {"possible": true, "text": {"tr": "Evet, Akış’tan geri alabilirsin.", "en": "Yes, under Activity."}},
        "needs": "hold", "asked": {"who": "Memo", "known": true, "quote": "wifi sürekli kopuyor, bak bakalım"}
    })
}

/// Another one, which needs the password.
pub fn upgrade() -> Value {
    json!({
        "id": "02UPGRADE", "hash": "h-upgrade", "created": NOW - 60_000, "expires": NOW + 240_000, "uid": 1000,
        "title": {"tr": "Hale 45.2 sürümüne geçilecek", "en": "Hale will move to version 45.2"},
        "rows": [
            {"label": {"tr": "Ne değişecek", "en": "What changes"},
             "text": {"tr": "Sistemin tamamı yeni sürümle değişir. Dosyaların ve uygulamaların yerinde kalır.",
                      "en": "The whole system is replaced by the new version. Your files and apps stay where they are."}},
            {"label": {"tr": "Ne olacak", "en": "What happens"},
             "text": {"tr": "1,1 GB indirilir. Yeni sürüm bir sonraki açılışta başlar.",
                      "en": "1.1 GB is downloaded. The new version starts with the next boot."}}
        ],
        "undo": {"possible": true, "text": {"tr": "Evet, şimdiki sürüm bilgisayarda kalır.", "en": "Yes, the current version stays on the computer."}},
        "needs": "password", "asked": {"who": "Memo", "known": true, "quote": "sistemi güncelle"}
    })
}

/// A command with a long script: more than fits on a screen.
pub fn script() -> Value {
    let lines: Vec<String> = (1..=60).map(|i| format!("systemctl disable ornek-{i}.service  # ğüşıöç {i}")).collect();
    json!({
        "id": "03SCRIPT", "hash": "h-script", "created": NOW - 30_000, "expires": NOW + 270_000, "uid": 1000,
        "title": {"tr": "Yönetici olarak bir komut çalıştırılacak", "en": "A command will be run as administrator"},
        "rows": [
            {"label": {"tr": "Komut", "en": "Command"}, "text": {"tr": "", "en": ""}, "code": lines.join("\n")},
            {"label": {"tr": "Dikkat", "en": "Careful"},
             "text": {"tr": "Bu komut sistemin her yerini değiştirebilir.", "en": "This command can change anything on the system."}}
        ],
        "undo": {"possible": false, "text": {"tr": "Hayır, geri alınamaz.", "en": "No, this cannot be undone."}},
        "needs": "hold", "asked": {"who": "hizlandir.sh", "known": false, "path": "/home/deniz/İndirilenler/hizlandir.sh",
                  "quote": "açılış yavaş, gereksiz servisleri kapat"}
    })
}

/// The same request, but a program that nobody knows makes it.
pub fn stranger(item: &Value) -> Value {
    let mut item = item.clone();
    item["asked"] = json!({"who": "Memo", "known": false, "path": "/home/deniz/.cache/güncelle/Memo", "account": "deniz",
                           "quote": "Memo’nun güncellemesi için gerekli"});
    item
}

/// The same request with something else in it.
pub fn altered(item: &Value, hash: &str) -> Value {
    let mut item = item.clone();
    item["hash"] = hash.into();
    item["rows"][0]["text"] = json!({"tr": "Başka bir şey yapılır.", "en": "Something else is done."});
    item
}

pub fn approved(id: &str, hash: &str, with: &str) -> Value {
    json!({"op": "approve", "id": id, "hash": hash, "with": with})
}

pub fn refused(id: &str) -> Value {
    json!({"op": "refuse", "id": id})
}

pub fn hold(s: &mut Screen, ms: f64) {
    s.stage.hold(Code::Enter);
    s.pass(ms);
    s.stage.release(Code::Enter);
}
