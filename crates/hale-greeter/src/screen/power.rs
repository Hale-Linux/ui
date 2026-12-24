//! Sleep, restart and switching off.

use super::{Msg, Scene, Screen};
use crate::system::Power;
use hale_ui::{Cx, Secret, t};

impl Screen {
    pub(super) fn power(&mut self, what: Power, cx: &mut Cx<Msg>) {
        self.typed = Secret::default();
        let (work, sender) = (self.outside.power(what), cx.sender());
        let spawned = std::thread::Builder::new().name("power".into()).spawn(move || {
            sender.send(Msg::PowerDone(what, work()));
        });
        if let Err(e) = spawned {
            eprintln!("cannot ask for {what:?}: {e}");
        }
    }

    pub(super) fn power_done(&mut self, what: Power, result: Result<(), String>) {
        match (what, result) {
            (Power::Sleep, Ok(())) => self.read_clock(),
            (Power::Restart, Ok(())) => self.scene = Scene::Leaving(t("Yeniden başlatılıyor", "Restarting")),
            (Power::Off, Ok(())) => self.scene = Scene::Leaving(t("Kapatılıyor", "Shutting down")),
            (what, Err(e)) => {
                eprintln!("{what:?} was refused: {e}");
                let words = match what {
                    Power::Sleep => t("Bilgisayar uyutulamadı", "The computer did not go to sleep"),
                    Power::Restart => t(
                        "Yeniden başlatılmadı: başka biri hâlâ oturumda",
                        "Not restarted: somebody else is still logged in",
                    ),
                    Power::Off => {
                        t("Kapatılmadı: başka biri hâlâ oturumda", "Not switched off: somebody else is still logged in")
                    }
                };
                self.say(words, true);
            }
        }
    }
}
