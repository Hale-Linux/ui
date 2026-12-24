//! What PAM asks and tells, in plain words.
//!
//! PAM's modules write their sentences for a terminal, in English or in the language of the system. The
//! usual ones are said here the way the rest of Hale speaks, in the language on screen. Everything
//! unknown is passed on as it came, without anything that could disturb the screen.

use hale_ui::{Words, same, t};

/// A question of PAM.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    /// What it asks for: `Parola`, `Doğrulama kodu`, or a whole sentence.
    pub words: Words,
    /// It is the ordinary question for the person's password.
    pub password: bool,
}

/// The longest text that is shown.
const LONGEST: usize = 280;

/// Understands a question.
pub fn question(text: &str) -> Question {
    let text = clean(text);
    let text = text.trim_end_matches([':', ' ', '.']);
    let low = text.to_lowercase();
    let has = |part: &str| low.contains(part);
    let ask = |words| Question { words, password: false };

    if low.is_empty() {
        return Question { words: t("Parola", "Password"), password: true };
    }
    if has("one-time") || has("otp") || has("verification code") || has("doğrulama kodu") || has("tek kullanımlık") {
        return ask(t("Doğrulama kodu", "Verification code"));
    }
    if has("password") || has("parola") || has("passphrase") {
        let again = has("retype") || has("again") || has("yeniden") || has("tekrar");
        return if again {
            ask(t("Yeni parola, bir daha", "New password, once more"))
        } else if has("new") || has("yeni") {
            ask(t("Yeni parola", "New password"))
        } else if has("current") || has("old ") || has("şimdiki") || has("geçerli") || has("mevcut") {
            Question { words: t("Şimdiki parola", "Current password"), password: true }
        } else if low.len() <= 40 {
            // "Password", "Parola", "Password for deniz", "deniz's password"
            Question { words: t("Parola", "Password"), password: true }
        } else {
            ask(same(text.to_owned()))
        };
    }
    if low == "pin" || has("pin code") || has("enter pin") || has("smartcard pin") {
        return ask(t("PIN kodu", "PIN"));
    }
    if low == "login" || has("user name") || has("username") {
        return ask(t("Kullanıcı adı", "User name"));
    }
    ask(same(text.to_owned()))
}

/// Understands a sentence that needs no answer.
pub fn notice(text: &str) -> Words {
    let text = clean(text);
    let low = text.to_lowercase();
    let has = |part: &str| low.contains(part);
    let number = low.split(|c: char| !c.is_ascii_digit()).find_map(|n| n.parse::<u32>().ok());

    if has("fingerprint") || has("finger") || has("parmak") {
        return if has("swipe") {
            t("Parmağını okuyucudan geçir", "Swipe your finger across the reader")
        } else if has("place") || has("touch") || has("scan") || has("koy") {
            t("Parmağını okuyucuya koy", "Put your finger on the reader")
        } else if has("too short") || has("again") || has("not centered") || has("remove") {
            t("Parmak okunamadı, bir daha dene", "The finger could not be read, try again")
        } else {
            t("Parmak tanınmadı", "The finger was not recognised")
        };
    }
    if has("verification timed out") {
        return t("Parmak okunmadı, parolanı yaz", "No finger was read, type your password");
    }
    if has("account is locked") || has("account locked") {
        return t("Çok kez yanlış yazıldı, hesap bir süre kilitli", "Too many wrong tries, the account is locked");
    }
    if has("left to unlock") {
        let minutes = number.unwrap_or(1).max(1);
        let plural = if minutes == 1 { "minute" } else { "minutes" };
        return t(format!("{minutes} dakika sonra yeniden dene"), format!("Try again in {minutes} {plural}"));
    }
    if has("account has expired") {
        return t(
            "Bu hesabın süresi dolmuş, yalnızca bir yönetici açabilir",
            "This account has expired, only an administrator can open it again",
        );
    }
    if has("required to change your password") || has("password has expired") || has("password expired") {
        return t("Parolanın süresi dolmuş, yenisini belirle", "Your password has expired, choose a new one");
    }
    if has("password will expire") {
        let days = number.unwrap_or(0);
        let plural = if days == 1 { "day" } else { "days" };
        return if days == 0 {
            t("Parolanın süresi yakında doluyor", "Your password expires soon")
        } else {
            t(format!("Parolanın süresi {days} gün sonra doluyor"), format!("Your password expires in {days} {plural}"))
        };
    }
    if has("system is booting up") {
        return t("Bilgisayar henüz açılıyor, birazdan yeniden dene", "The computer is still starting, try again soon");
    }
    if has("system is going down") {
        return t("Bilgisayar kapanıyor", "The computer is shutting down");
    }
    if has("passwords do not match") || has("sorry, passwords") {
        return t("İki parola aynı değil", "The two passwords are not the same");
    }
    if has("bad password") || has("weak password") {
        return bad_password(&low);
    }
    if has("password unchanged") || has("password change") && has("abort") {
        return t("Parola değişmedi", "The password was not changed");
    }
    if has("authentication failure") || has("permission denied") || has("incorrect password") {
        return t("Parola doğru değil", "Wrong password");
    }
    same(text.trim_end_matches('.').to_owned())
}

/// Why pam_pwquality does not like a new password.
fn bad_password(low: &str) -> Words {
    let has = |part: &str| low.contains(part);
    if has("shorter than") || has("too short") {
        t("Yeni parola çok kısa", "The new password is too short")
    } else if has("same as the old") || has("too similar to the old") || has("just rotated") {
        t("Yeni parola eskisine çok benziyor", "The new password is too similar to the old one")
    } else if has("user name") || has("words from the real name") {
        t("Yeni parolada adın geçiyor", "The new password contains your name")
    } else if has("dictionary") || has("too simplistic") || has("not enough") || has("palindrome") {
        t("Yeni parola kolay tahmin edilir", "The new password is easy to guess")
    } else {
        t("Bu parola yeterince güçlü değil", "This password is not strong enough")
    }
}

/// A text from outside without control characters and without anything that goes on for ever.
pub fn clean(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        // Signs that turn the direction of writing could make a text read as something else.
        let steers =
            matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}');
        if steers {
            continue;
        }
        if c.is_control() || c.is_whitespace() {
            if !out.ends_with(' ') && !out.is_empty() {
                out.push(' ');
            }
        } else {
            out.push(c);
        }
        if out.chars().count() >= LONGEST {
            out.push('…');
            break;
        }
    }
    out.trim_end().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use hale_ui::Lang;

    #[test]
    fn the_usual_questions_are_known() {
        let is = |text: &str, tr: &str, password: bool| {
            let q = question(text);
            assert_eq!((q.words.get(Lang::Tr), q.password), (tr, password), "{text}");
        };
        is("Password: ", "Parola", true);
        is("Parola: ", "Parola", true);
        is("", "Parola", true);
        is("Password for deniz: ", "Parola", true);
        is("Current password: ", "Şimdiki parola", true);
        is("(current) UNIX password: ", "Şimdiki parola", true);
        is("New password: ", "Yeni parola", false);
        is("Retype new password: ", "Yeni parola, bir daha", false);
        is("Verification code: ", "Doğrulama kodu", false);
        is("One-time password (OATH) for `deniz': ", "Doğrulama kodu", false);
        is("Enter PIN for 'My Card': ", "PIN kodu", false);
        is("What is\tthe\nanswer? ", "What is the answer?", false);
    }

    #[test]
    fn the_usual_sentences_are_known() {
        let is = |text: &str, tr: &str| assert_eq!(notice(text).get(Lang::Tr), tr, "{text}");
        is("Place your right index finger on the fingerprint reader", "Parmağını okuyucuya koy");
        is("Swipe your finger across the fingerprint reader", "Parmağını okuyucudan geçir");
        is("Failed to match fingerprint", "Parmak tanınmadı");
        is("Verification timed out", "Parmak okunmadı, parolanı yaz");
        is("(10 minutes left to unlock)", "10 dakika sonra yeniden dene");
        is("Warning: your password will expire in 5 days.", "Parolanın süresi 5 gün sonra doluyor");
        is(
            "You are required to change your password immediately (password expired).",
            "Parolanın süresi dolmuş, yenisini belirle",
        );
        is("BAD PASSWORD: The password is shorter than 8 characters", "Yeni parola çok kısa");
        is("Sorry, passwords do not match.", "İki parola aynı değil");
        is("Hoş geldin.", "Hoş geldin");
    }

    #[test]
    fn a_text_from_outside_cannot_disturb() {
        assert_eq!(clean("a\u{1b}[31mb\r\n\tc \u{202e}d"), "a [31mb c d");
        assert!(clean(&"x".repeat(5000)).chars().count() <= LONGEST + 1);
    }
}
