//! The same window for `sudo -A` and `ssh`, which start a program and read the answer from its output.

use crate::{
    actions::Fact,
    asker::Asker,
    order::Outcome,
    window::{Page, Window},
};
use hale_told::{Question, clean, question};
use hale_ui::{Words, same, t};

/// What is wanted from the person; ssh says it in `SSH_ASKPASS_PROMPT`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wish {
    /// Something to write.
    Answer,
    /// Yes or no.
    Consent,
    /// Only to read, such as "touch your security key". It ends when ssh does not need it any more.
    Notice,
}

impl Wish {
    /// From the variable that ssh sets.
    pub fn from_ssh(value: Option<&str>) -> Self {
        match value {
            Some("confirm") => Wish::Consent,
            Some("none") => Wish::Notice,
            _ => Wish::Answer,
        }
    }
}

/// The window for a question of `asker`, the program that started us.
pub fn window(
    prompt: &str,
    wish: Wish,
    asker: Option<&Asker>,
    tell: impl FnMut(Outcome, hale_ui::Secret) + 'static,
) -> Window {
    let (page, question, visible) = page(prompt, wish, asker);
    Window::ask(page, question, visible, tell)
}

fn page(prompt: &str, wish: Wish, asker: Option<&Asker>) -> (Page, Question, bool) {
    let program = asker.map(|a| a.command.split(' ').next().unwrap_or_default()).unwrap_or_default();
    let program = program.rsplit('/').next().unwrap_or(program);
    let sudo = matches!(program, "sudo" | "sudoedit");
    let text = clean(prompt);
    let mut asks = if sudo { Question { words: t("Parola", "Password"), password: true } } else { question(prompt) };
    let mut visible = false;
    let mut facts = Vec::new();
    let mut fact = |name: Words, value: &str| {
        if !value.is_empty() {
            facts.push(Fact { name, value: value.to_owned(), code: true });
        }
    };
    let (what, note, why);
    if sudo {
        // What runs is more telling than the question; without it only the question is left.
        let command = asker.map(|a| behind_sudo(&a.command)).unwrap_or_default();
        what = t("Bir komut yönetici haklarıyla çalışacak", "A command will run with administrator rights");
        note = None;
        why = t("Bunun için parolan gerekiyor", "This needs your password");
        fact(t("Komut", "Command"), command);
    } else if let Some(key) =
        between(&text, "passphrase for key '", "'").or_else(|| between(&text, "passphrase for ", ":"))
    {
        what = t("Bir SSH anahtarı açılacak", "An SSH key will be unlocked");
        note = None;
        why = t("Anahtarın kendi parolası gerekiyor", "This needs the password of the key");
        fact(t("Anahtar", "Key"), key);
        asks = Question { words: t("Anahtarın parolası", "Password of the key"), password: false };
    } else if let Some(host) = text.split("'s password").next().filter(|h| h.len() < text.len() && h.contains('@')) {
        what = t("Başka bir bilgisayara bağlanılacak", "A connection to another computer will be made");
        note = None;
        why = t("O bilgisayardaki parola gerekiyor", "This needs the password on that computer");
        fact(t("Hesap", "Account"), host);
        asks = Question { words: t("O bilgisayardaki parola", "Password on that computer"), password: false };
    } else if let Some(host) = between(&text, "authenticity of host '", "'") {
        what = t("Bu bilgisayara ilk kez bağlanılıyor", "This is the first connection to this computer");
        note = Some(t(
            "Anahtarı tanınmıyor. Karşıdaki bilgisayarın parmak izi buysa devam et",
            "Its key is not known. Go on if this is the fingerprint of that computer",
        ));
        why = t("Emin değilsen vazgeç", "Cancel if you are not sure");
        fact(t("Bilgisayar", "Computer"), host);
        fact(
            t("Parmak izi", "Fingerprint"),
            between(&text, "fingerprint is ", " ").unwrap_or_default().trim_end_matches('.'),
        );
        // ssh reads a word here, also through this window.
        asks = Question {
            words: t("yes yaz ya da parmak izini yapıştır", "Write yes, or paste the fingerprint"),
            password: false,
        };
        visible = true;
    } else if let Some(key) = between(&text, "Allow use of key ", "?") {
        what = t("Bir SSH anahtarı kullanılacak", "An SSH key will be used");
        note = None;
        why = Words::default();
        asks.words = Words::default();
        fact(t("Anahtar", "Key"), key);
        fact(
            t("Parmak izi", "Fingerprint"),
            text.split("fingerprint ").nth(1).unwrap_or_default().trim_end_matches('.'),
        );
    } else if let Some(key) = text.strip_prefix("Confirm user presence for key ") {
        what = t("Güvenlik anahtarına dokun", "Touch the security key");
        note = None;
        why = Words::default();
        asks.words = Words::default();
        fact(t("Anahtar", "Key"), key);
    } else {
        what = if text.is_empty() { t("Bir parola isteniyor", "A password is asked for") } else { same(text.clone()) };
        note = None;
        why = if asks.password {
            t("Parolayı yaz", "Write the password")
        } else {
            t("Yanıtını yaz", "Write your answer")
        };
        if !asks.password {
            asks.words = t("Yanıtın", "Your answer");
        }
    }
    let mut details = Vec::new();
    if let Some(a) = asker {
        details.push(Fact { name: t("Soran", "Asked by"), value: clean(&a.command), code: true });
        details.push(Fact { name: t("Süreç", "Process"), value: a.pid.to_string(), code: false });
    }
    if !text.is_empty() && what.tr != text {
        details.push(Fact { name: t("Soru", "Question"), value: text, code: false });
    }
    let page = Page {
        who: asker.map_or_else(|| t("Bir program soruyor", "A program asks"), Asker::sentence),
        what,
        note,
        facts,
        details,
        action: match wish {
            Wish::Answer if sudo => t("İzin ver", "Allow"),
            Wish::Answer => t("Devam", "Continue"),
            Wish::Consent => t("İzin ver", "Allow"),
            Wish::Notice => t("Tamam", "OK"),
        },
        why: if wish == Wish::Answer { why } else { Words::default() },
        no_answer: wish != Wish::Answer,
    };
    (page, asks, visible)
}

/// The command that sudo was started with, without the options of sudo itself.
fn behind_sudo(command: &str) -> &str {
    // Options that take a value of their own.
    const WITH: &[&str] = &["-C", "-D", "-g", "-h", "-p", "-R", "-r", "-t", "-T", "-U", "-u"];
    let mut rest = command.split_once(' ').map_or("", |(_, rest)| rest).trim_start();
    while rest.starts_with('-') || rest.split(' ').next().is_some_and(|w| w.contains('=')) {
        let (word, after) = rest.split_once(' ').unwrap_or((rest, ""));
        rest = after.trim_start();
        if word == "--" {
            break;
        }
        if WITH.contains(&word) {
            rest = rest.split_once(' ').map_or("", |(_, after)| after).trim_start();
        }
    }
    rest
}

fn between<'a>(text: &'a str, before: &str, after: &str) -> Option<&'a str> {
    let rest = &text[text.find(before)? + before.len()..];
    Some(&rest[..rest.find(after).unwrap_or(rest.len())]).filter(|v| !v.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use hale_ui::Lang;

    fn asker(command: &str) -> Asker {
        Asker { name: same("x"), within: None, command: command.into(), pid: 42 }
    }

    #[test]
    fn sudo_says_what_it_runs() {
        let a = asker("sudo -A -u root -- systemctl restart cups");
        let (page, asks, visible) = page("[sudo] password for deniz: ", Wish::Answer, Some(&a));
        assert_eq!(page.facts[0].value, "systemctl restart cups");
        assert_eq!((asks.password, visible), (true, false));
        assert_eq!(page.action.get(Lang::Tr), "İzin ver");
        assert_eq!(behind_sudo("sudo -A LANG=C dnf install x"), "dnf install x");
        assert_eq!(behind_sudo("sudo"), "");
        assert_eq!(behind_sudo("/usr/bin/sudo -A -v"), "");
    }

    #[test]
    fn the_questions_of_ssh_are_known() {
        let ask = |prompt: &str| page(prompt, Wish::Answer, Some(&asker("ssh depo")));
        let (key, _, visible) = ask("Enter passphrase for key '/home/deniz/.ssh/id_ed25519': ");
        assert_eq!((key.facts[0].value.as_str(), visible), ("/home/deniz/.ssh/id_ed25519", false));
        let (host, asks, _) = ask("deniz@example.org's password: ");
        assert_eq!((host.facts[0].value.as_str(), asks.password), ("deniz@example.org", false));
        let (new, _, visible) =
            ask("The authenticity of host 'depo (10.0.0.7)' can't be established.\nED25519 key fingerprint is \
             SHA256:abc.\nAre you sure you want to continue connecting (yes/no/[fingerprint])? ");
        assert_eq!(
            (new.facts[0].value.as_str(), new.facts[1].value.as_str(), visible),
            ("depo (10.0.0.7)", "SHA256:abc", true)
        );
        let (other, ..) = ask("What is the answer?");
        assert_eq!(other.what.get(Lang::Tr), "What is the answer?");
    }

    #[test]
    fn ssh_can_want_a_yes_only() {
        assert_eq!(Wish::from_ssh(Some("confirm")), Wish::Consent);
        assert_eq!(Wish::from_ssh(Some("none")), Wish::Notice);
        assert_eq!(Wish::from_ssh(None), Wish::Answer);
        let (page, ..) = page("Allow use of key x?", Wish::Consent, None);
        assert!(page.no_answer && page.what.get(Lang::Tr) == "Bir SSH anahtarı kullanılacak");
        assert_eq!(page.facts[0].value, "x");
    }
}
