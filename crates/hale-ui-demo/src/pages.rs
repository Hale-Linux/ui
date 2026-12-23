//! The pages, written as the installer's screens would be.

use crate::{Gallery, Msg};
use hale_ui::prelude::*;
use std::rc::Rc;

const NB: char = '\u{a0}';

impl Gallery {
    fn title(&self) -> Words {
        t(format!("Hale parçaları, {}. sayfa", self.page + 1), format!("Parts of Hale, page {}", self.page + 1))
    }

    fn keys(&self) -> Node<Msg> {
        row![
            key_cap("F1"),
            key_cap("F2"),
            text(t("sayfa", "page")).size(14.0).ink(Ink::Text2),
            key_cap("F3"),
            text(t("renk", "colour")).size(14.0).ink(Ink::Text2),
            key_cap("F4"),
            text(t("dil", "language")).size(14.0).ink(Ink::Text2)
        ]
        .gap(8.0)
        .items(Align::Center)
    }

    pub(crate) fn form(&self, env: &Env) -> Node<Msg> {
        let wrong = self.name.contains('-');
        let left = col![
            heading(t("Seni nasıl çağıralım?", "What should we call you?")).size(env.pick(44.0, 62.0)),
            text(t(
                "Bu ad giriş ekranında ve dosyalarının sahibi olarak görünür.",
                "This name is shown on the login screen and as the owner of your files."
            ))
            .size(18.0)
            .ink(Ink::Text2),
            col![
                field("name", t("Adın", "Your name"), &*self.name, Msg::Name)
                    .placeholder(t("Örneğin Elif Yılmaz", "For example Ada Byron"))
                    .hint(t("Sonradan değiştirebilirsin.", "You can change it later."))
                    .error(if wrong { t("Tire olamaz.", "No dashes, sorry.") } else { Words::default() }),
                password("pass", t("Şifren", "Your password"), &self.pass, Msg::Pass).reveal(self.shown, Msg::Reveal),
                field("host", t("Bilgisayarın adı", "Name of this computer"), "hale evi", Msg::Name)
                    .error(t("Boşluk olamaz. Yerine “-” yaz.", "Spaces are not allowed. Use “-” instead.")),
            ]
            .gap(env.pick(10.0, 18.0))
            .width(520.0),
        ]
        .gap(env.pick(16.0, 24.0));
        page(left)
            .title(self.title())
            .top(self.keys())
            .horizon(
                horizon(RingState::Waiting)
                    .word(t("Seni bekliyor", "Waiting for you"))
                    .detail(t("4 adımın 2’ncisi", "step 2 of 4"))
                    .right(link(t("Bilgi", "About"), Msg::Sheet(true)).pad_each(0.0, 0.0, 0.0, 10.0))
                    .right(action(t("Devam", "Continue"), Msg::Next)),
            )
            .into()
    }

    pub(crate) fn lists(&self, env: &Env) -> Node<Msg> {
        let disks: Rc<Vec<_>> = Rc::new(vec![
            item(t("Bütün diski kullan", "Use the whole disk"))
                .detail(t("Samsung 980 PRO, içindekiler silinir", "Samsung 980 PRO, everything on it is erased"))
                .right(format!("1{NB}TB"))
                .icon(Icon::Disk),
            item(t("Windows’un yanına kur", "Install next to Windows"))
                .detail(t(format!("Boş alandan 240{NB}GB ayrılır"), format!("Takes 240{NB}GB of the free space")))
                .right(format!("240{NB}GB"))
                .icon(Icon::Disk),
            item(t("USB bellek", "USB stick"))
                .detail(t(format!("Çok küçük, en az 32{NB}GB gerekir"), format!("Too small, 32{NB}GB are needed")))
                .right(format!("16{NB}GB"))
                .icon(Icon::Disk)
                .off(true),
        ]);
        let apps: Rc<Vec<_>> = Rc::new(vec![
            item("Firefox").right(format!("92{NB}MB")),
            item("LibreOffice").right(format!("310{NB}MB")),
            item("VLC").right(format!("41{NB}MB")),
        ]);
        let languages: Rc<Vec<_>> = Rc::new(
            [
                "Türkçe",
                "English",
                "Azərbaycanca",
                "Čeština",
                "Dansk",
                "Deutsch",
                "Español",
                "Français",
                "Italiano",
                "Magyar",
                "Nederlands",
                "Norsk",
                "Polski",
                "Português",
                "Română",
                "Suomi",
                "Svenska",
                "Tiếng Việt",
            ]
            .into_iter()
            .map(item)
            .collect(),
        );
        let left = col![
            heading(t("Hale nereye kurulsun?", "Where should Hale go?")).size(env.pick(32.0, 44.0)),
            choice("disk", disks, Some(self.disk), Msg::Pick).autofocus(),
            disk_bar([
                segment("Windows", 420_000_000_000, Some(Ink::Text3)),
                segment("Hale", 240_000_000_000, Some(Ink::Accent)),
                segment(t("Boş", "Free"), 340_000_000_000, None),
            ]),
            toggle("wifi", t("Kablosuz ağ", "Wireless network"), self.on, Msg::Switch)
                .detail(t("Ev, güçlü sinyal", "Home, strong signal")),
        ]
        .gap(env.pick(18.0, 28.0))
        .width(FILL);
        let right = col![
            heading(t("Uygulamalar", "Apps")).size(22.0),
            choices("apps", apps, self.apps.clone(), Msg::Tick),
            heading(t("Dil", "Language")).size(22.0),
            choice("language", languages, self.language, Msg::Language).height(FILL),
        ]
        .gap(env.pick(10.0, 18.0))
        .height(FILL)
        .width(env.pick(380.0, 520.0));
        page(row![left, right].gap(env.pick(48.0, 96.0)).items(Align::Start).fill())
            .title(self.title())
            .top(self.keys())
            .horizon(horizon(RingState::Waiting).right(action(t("Kur", "Install"), Msg::Next)))
            .into()
    }

    pub(crate) fn work(&self, env: &Env) -> Node<Msg> {
        let list = steps(
            env.pick(190.0, 230.0),
            [
                step(t("Diski böldü", "Divided the disk"))
                    .done()
                    .found(t("Üç bölüm açıldı.", "Three partitions were made.")),
                step(t("Sistemi kopyalıyor", "Copying the system"))
                    .working()
                    .found(t("En uzun adım bu; bitince kendi geçer.", "The longest step; it goes on by itself.")),
                step(t("Ayarları yazacak", "Will write settings")),
                step(t("Uygulamayı kuramadı", "Could not install"))
                    .failed()
                    .found(t("Ağ kesildi, sonra yeniden denenir.", "The network was gone, it will be tried again.")),
            ],
        );
        let total = 3_380_000_000u64;
        let done = (total as f64 * f64::from(self.part)) as u64;
        let rate = 24_000_000;
        let body = col![
            heading(t("Hale kuruluyor", "Hale is being installed")).size(env.pick(44.0, 62.0)),
            progress(self.part)
                .words(t("Sistem kopyalanıyor", "Copying the system"))
                .bytes(done, total)
                .rate(rate)
                .eta((total - done) / rate),
            list,
            note(
                Tone::Bad,
                t("Firefox kurulamadı.", "Firefox was not installed."),
                t(
                    "Ağ bağlantısı kesildi. Kurulum bitince yeniden dene.",
                    "The network was lost. Try again after the installation."
                )
            ),
            note(
                Tone::Plain,
                t("Fişe tak.", "Plug it in."),
                t("Pil yarıdan az, kurulum sırasında bitebilir.", "The battery is below half and might run out.")
            ),
        ]
        .gap(env.pick(20.0, 32.0))
        .width(env.pick(760.0, 980.0));
        page(body)
            .title(self.title())
            .top(self.keys())
            .horizon(
                horizon(RingState::Progress(self.part))
                    .word(t("Kuruyor", "Installing"))
                    .detail(t("fişten çekme", "do not unplug"))
                    .ring_size(64.0),
            )
            .into()
    }

    pub(crate) fn rings(&self, env: &Env) -> Node<Msg> {
        let size = env.pick(120.0, 180.0);
        let one = |state: RingState, name: Words| {
            col![
                ring(state).size(size),
                row![ring(state), ring(state).size(20.0)].gap(16.0).items(Align::Center),
                text(name).size(15.0).ink(Ink::Text2),
            ]
            .gap(20.0)
            .items(Align::Center)
        };
        let all = [
            (RingState::Idle, state_word(RingState::Idle)),
            (RingState::Working, state_word(RingState::Working)),
            (RingState::Waiting, state_word(RingState::Waiting)),
            (RingState::Failed, state_word(RingState::Failed)),
            (RingState::Closing(self.part), t("Kapanıyor", "Closing")),
            (RingState::Progress(self.part), t("İlerliyor", "Going on")),
        ];
        let signs = row(Icon::ALL.iter().map(|i| hale_ui::icon(*i, 24.0, 1.5, Ink::Text2))).gap(18.0);
        let body = col![
            heading(t("Halka", "The ring")).size(env.pick(44.0, 62.0)),
            row(all.into_iter().map(|(s, n)| one(s, n))).gap(env.pick(48.0, 96.0)),
            signs,
            row![
                key_cap("Ctrl"),
                key_cap("Alt"),
                key_cap("Shift"),
                key_cap("Esc"),
                key_cap("Esc").medium(),
                key_cap("Enter").large().icon(Icon::Return),
            ]
            .gap(8.0)
            .items(Align::End),
        ]
        .gap(env.pick(24.0, 48.0));
        page(body).title(self.title()).top(self.keys()).horizon(horizon(RingState::Idle)).into()
    }

    pub(crate) fn hold(&self, env: &Env) -> Node<Msg> {
        let done = t(format!("{} kez tutuldu.", self.held), format!("Held {} times.", self.held));
        let body = col![
            heading(t("Enter’ı basılı tut", "Hold Enter")).size(env.pick(44.0, 62.0)),
            text(t(
                "Halka iki saniyede kapanır. Erken bırakırsan açılır.",
                "The ring closes in two seconds. Let go early and it opens."
            ))
            .size(18.0)
            .ink(Ink::Text2),
            ring(match env.held("hold") {
                0.0 => RingState::Waiting,
                part => RingState::Closing(part),
            })
            .size(env.pick(220.0, 320.0)),
            text(done).size(16.0),
        ]
        .gap(28.0);
        let first: Node<Msg> = page(body)
            .title(self.title())
            .top(self.keys())
            .horizon(
                horizon(RingState::Waiting)
                    .right(link(t("Bilgi", "About"), Msg::Sheet(true)).pad_each(0.0, 0.0, 0.0, 10.0))
                    .right(action(t("Basılı tut", "Hold"), Msg::Held).id("hold").hold(2000.0)),
            )
            .into();
        if !self.sheet {
            return first;
        }
        let words = col![
            heading(t("Bu bir levha", "This is a sheet")).size(26.0),
            text(t(
                "Alttan yükselir, ufka oturur. Esc kapatır.",
                "It rises from below and rests on the horizon. Esc closes it."
            ))
            .size(16.0)
            .ink(Ink::Text2),
            link(t("Kapat", "Close"), Msg::Sheet(false)).autofocus(),
        ]
        .gap(16.0);
        stack![first, sheet("about", [words]).floating().at(Align::Center, Align::Center)].fill()
    }
    /// How the question for a password looks above the desktop.
    pub(crate) fn question(&self) -> Node<Msg> {
        let words = col![
            row![ring(RingState::Waiting), heading(t("Şifren gerekiyor", "Your password is needed")).size(26.0)]
                .gap(16.0)
                .items(Align::Center),
            text(t("Hale, Docker’ı kurmak istiyor.", "Hale wants to install Docker.")).size(16.0).ink(Ink::Text2),
            password("pass", t("Şifren", "Your password"), &self.pass, Msg::Pass)
                .reveal(self.shown, Msg::Reveal)
                .autofocus(),
            row![
                key_cap("Esc"),
                text(t("Vazgeç", "Cancel")).size(15.0).ink(Ink::Text2),
                spring(),
                action(t("Sürdür", "Continue"), Msg::Next)
            ]
            .gap(10.0)
            .items(Align::Center),
        ]
        .gap(20.0);
        let ground = space().fill().back(Ink::Raw(Mood::Night.palette().sky.fade(0.6)));
        stack![ground, sheet("prompt", [words]).floating().width(520.0).at(Align::Center, Align::Center)].fill()
    }
}
