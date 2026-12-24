//! What the agent tells the window, and what the window answers.

use serde::{Deserialize, Serialize};

/// What polkit wants to know, with everything the window needs to ask it. One line of JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Order {
    /// The action, such as `org.freedesktop.systemd1.manage-units`.
    pub action: String,
    /// What polkit would say about it, in the language of the session.
    pub message: String,
    /// More about it: names and values as the asking service gave them.
    pub details: Vec<(String, String)>,
    /// Stands for the question between polkit and its helper.
    pub cookie: String,
    /// The numbers of everybody whose password would do.
    pub people: Vec<u32>,
    /// How many other questions wait behind this one.
    pub waiting: usize,
}

impl Order {
    /// A detail by its name.
    pub fn detail(&self, name: &str) -> Option<&str> {
        self.details.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }

    /// The number of the program that wants the change. The one that called polkit may be a service in between.
    pub fn asking(&self) -> Option<u32> {
        let pid = |name| self.detail(name)?.parse().ok().filter(|pid| *pid > 1);
        pid("polkit.subject-pid").or_else(|| pid("polkit.caller-pid"))
    }
}

/// Written by the window as soon as it knows how it went; it may stay a moment longer to leave quietly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The password was right; polkit knows it from its helper.
    Granted,
    /// The person said no.
    Refused,
    /// It could not be asked at all.
    Failed,
}

impl Outcome {
    /// Its word on the way back.
    pub fn word(self) -> &'static str {
        match self {
            Outcome::Granted => "granted",
            Outcome::Refused => "refused",
            Outcome::Failed => "failed",
        }
    }

    /// From the first line the window wrote. No word means that it fell.
    pub fn from_word(word: &str) -> Self {
        [Outcome::Granted, Outcome::Refused].into_iter().find(|o| o.word() == word.trim()).unwrap_or(Outcome::Failed)
    }
}

/// A later line of the agent to the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Waiting {
    /// How many other questions wait now.
    pub waiting: usize,
}
