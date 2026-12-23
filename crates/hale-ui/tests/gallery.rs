//! Draws the components in both moods and languages. With `HALE_UI_OUT` set, the pictures are kept.

use hale_ui::prelude::*;
use std::rc::Rc;

#[derive(Clone)]
enum Msg {
    Name(String),
    Pass(Secret),
    Reveal,
    Pick(usize),
    Tick(usize),
    Switch,
    Next,
}

struct Gallery {
    page: u8,
    name: String,
    pass: Secret,
    shown: bool,
    disk: usize,
    apps: Vec<bool>,
    on: bool,
    pressed: u32,
}

impl Gallery {
    fn new(page: u8) -> Self {
        Self {
            page,
            name: "Işıl Çağdaş".into(),
            pass: Secret::new("gizli şifre".into()),
            shown: false,
            disk: 0,
            apps: vec![true, false, true],
            on: true,
            pressed: 0,
        }
    }

    fn form(&self, env: &Env) -> Node<Msg> {
        let left = col![
            heading(t("Seni nasıl çağıralım?", "What should we call you?")).size(env.pick(44.0, 62.0)),
            text(t(
                "Bu ad giriş ekranında ve dosyalarının sahibi olarak görünür.",
                "This name is shown on the login screen and as the owner of your files."
            ))
            .size(18.0)
            .ink(Ink::Text2),
            field("name", t("Adın", "Your name"), &*self.name, Msg::Name)
                .hint(t("Sonradan değiştirebilirsin.", "You can change it later.")),
            password("pass", t("Şifren", "Your password"), &self.pass, Msg::Pass).reveal(self.shown, Msg::Reveal),
            field("host", t("Bilgisayarın adı", "Name of this computer"), "hale evi", Msg::Name)
                .error(t("Boşluk olamaz. Yerine “-” yaz.", "Spaces are not allowed. Use “-” instead.")),
        ]
        .gap(24.0)
        .width(620.0);
        page(left)
            .title(t("Hale kurulumu", "Installing Hale"))
            .top(text(t("24 Aralık Perşembe, 14:34", "Thursday 24 December, 14:34")).ink(Ink::Text2))
            .horizon(
                horizon(RingState::Waiting)
                    .word(t("Seni bekliyor", "Waiting for you"))
                    .detail(t("4 adımın 2’ncisi", "step 2 of 4"))
                    .right(link(t("Geri", "Back"), Msg::Next).pad_each(0.0, 0.0, 0.0, 10.0))
                    .right(action(t("Devam", "Continue"), Msg::Next)),
            )
            .into()
    }

    fn lists(&self, env: &Env) -> Node<Msg> {
        let disks: Rc<Vec<_>> = Rc::new(vec![
            item(t("Bütün diski kullan", "Use the whole disk"))
                .detail(t("Samsung 980 PRO, içindekiler silinir", "Samsung 980 PRO, everything on it is erased"))
                .right("1\u{a0}TB")
                .icon(Icon::Disk),
            item(t("Windows’un yanına kur", "Install next to Windows"))
                .detail(t("Boş alandan 240\u{a0}GB ayrılır", "Takes 240\u{a0}GB of the free space"))
                .right("240\u{a0}GB")
                .icon(Icon::Disk),
            item(t("USB bellek", "USB stick"))
                .detail(t("Çok küçük, en az 32\u{a0}GB gerekir", "Too small, 32\u{a0}GB are needed"))
                .right("16\u{a0}GB")
                .icon(Icon::Disk)
                .off(true),
        ]);
        let apps: Rc<Vec<_>> = Rc::new(vec![
            item("Firefox").right("92\u{a0}MB"),
            item("LibreOffice").right("310\u{a0}MB"),
            item("VLC").right("41\u{a0}MB"),
        ]);
        let left = col![
            heading(t("Hale nereye kurulsun?", "Where should Hale go?")).size(env.pick(32.0, 44.0)),
            choice("disk", disks, Some(self.disk), Msg::Pick),
            disk_bar([
                segment("Windows", 420_000_000_000, Some(Ink::Text3)),
                segment("Hale", 240_000_000_000, Some(Ink::Accent)),
                segment(t("Boş", "Free"), 340_000_000_000, None),
            ]),
        ]
        .gap(28.0)
        .width(FILL);
        let right = col![
            heading(t("Uygulamalar", "Apps")).size(26.0),
            choices("apps", apps, self.apps.clone(), Msg::Tick),
            toggle("wifi", t("Kablosuz ağ", "Wireless network"), self.on, Msg::Switch)
                .detail(t("Ev, güçlü sinyal", "Ev, strong signal")),
            toggle("sync", t("Konum", "Location"), !self.on, Msg::Switch),
        ]
        .gap(20.0)
        .width(env.pick(420.0, 520.0));
        page(row![left, right].gap(env.pick(48.0, 96.0)).items(Align::Start))
            .title(t("Hale kurulumu", "Installing Hale"))
            .horizon(horizon(RingState::Waiting).right(action(t("Kur", "Install"), Msg::Next)))
            .into()
    }

    fn work(&self, env: &Env) -> Node<Msg> {
        let list = steps(
            env.pick(190.0, 230.0),
            [
                step(t("Diski böldü", "Divided the disk"))
                    .done()
                    .found(t("Üç bölüm açıldı.", "Three partitions were made.")),
                step(t("Sistemi kopyalıyor", "Copying the system"))
                    .working()
                    .found(t("Bu en uzun adım, bitince kendi geçer.", "This is the longest step.")),
                step(t("Ayarları yazacak", "Will write settings")),
                step(t("Uygulamayı kuramadı", "Could not install"))
                    .failed()
                    .found(t("Ağ kesildi, sonra yeniden denenir.", "The network was gone, it will be tried again.")),
            ],
        );
        let body = col![
            heading(t("Hale kuruluyor", "Hale is being installed")).size(env.pick(44.0, 62.0)),
            progress(0.42)
                .words(t("Sistem kopyalanıyor", "Copying the system"))
                .bytes(1_420_000_000, 3_380_000_000)
                .rate(24_000_000)
                .eta(84),
            list,
            note(
                Tone::Bad,
                t("Firefox kurulamadı.", "Firefox was not installed."),
                t(
                    "Ağ bağlantısı kesildi. Kurulum bitince yeniden dene.",
                    "The network connection was lost. Try again after the installation."
                )
            ),
            note(
                Tone::Plain,
                t("Fişe tak.", "Plug it in."),
                t("Pil yarıdan az, kurulum sırasında bitebilir.", "The battery is below half and might run out.")
            ),
            row![
                key_cap("Ctrl"),
                key_cap("Alt"),
                key_cap("Shift"),
                key_cap("Esc"),
                key_cap("Esc").medium(),
                key_cap("Enter").large().icon(Icon::Return)
            ]
            .gap(8.0)
            .items(Align::End),
        ]
        .gap(env.pick(20.0, 32.0))
        .width(env.pick(760.0, 980.0));
        let rings = row![
            ring(RingState::Idle).size(120.0),
            ring(RingState::Working).size(120.0),
            ring(RingState::Waiting).size(120.0),
            ring(RingState::Failed).size(120.0),
            ring(RingState::Progress(0.42)).size(120.0),
            ring(RingState::Closing(0.6)).size(120.0),
        ]
        .gap(24.0);
        let small = row![
            ring(RingState::Working).size(20.0),
            ring(RingState::Working),
            ring(RingState::Waiting),
            ring(RingState::Failed)
        ]
        .gap(16.0);
        page(stack![body, col![rings, small].gap(24.0).items(Align::End).at(Align::End, Align::Start)].fill())
            .horizon(
                horizon(RingState::Working)
                    .word(t("Kuruyor", "Installing"))
                    .detail(t("yaklaşık 2 dakika kaldı", "about 2 minutes left"))
                    .ring_size(64.0),
            )
            .into()
    }
}

impl App for Gallery {
    type Msg = Msg;

    fn view(&self, env: &Env) -> Node<Msg> {
        match self.page {
            0 => self.form(env),
            1 => self.lists(env),
            _ => self.work(env),
        }
    }

    fn update(&mut self, msg: Msg, _: &mut Cx<Msg>) {
        match msg {
            Msg::Name(n) => self.name = n,
            Msg::Pass(p) => self.pass = p,
            Msg::Reveal => self.shown = !self.shown,
            Msg::Pick(i) => self.disk = i,
            Msg::Tick(i) => self.apps[i] = !self.apps[i],
            Msg::Switch => self.on = !self.on,
            Msg::Next => self.pressed += 1,
        }
    }
}

#[test]
fn every_page_can_be_drawn() {
    let out = std::env::var("HALE_UI_OUT").ok();
    for page in 0..3 {
        for (w, h, scale) in [(1920, 1080, 1.0), (1366, 768, 1.0), (3840, 2160, 2.0)] {
            for (mood, lang) in [(Mood::Night, Lang::Tr), (Mood::Day, Lang::En), (Mood::Approval, Lang::Tr)] {
                if scale == 2.0 && mood != Mood::Night {
                    continue;
                }
                let options = Options { lang, mood, still: false };
                let mut stage = Stage::new(Gallery::new(page), w, h, scale, options);
                stage.advance(700.0);
                if let Some(dir) = &out {
                    stage.save(format!("{dir}/{page}-{w}-{mood:?}-{}.png", lang.code())).unwrap();
                }
                assert!(stage.is_consistent(), "partial drawing left something behind on page {page}");
            }
        }
    }
}
