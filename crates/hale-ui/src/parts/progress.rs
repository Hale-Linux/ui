use crate::{
    env::Id,
    lang::{Words, bytes, percent, rate, remaining},
    make::{column, row, space, stack},
    node::{Align, FILL, Length, Node},
    parts::text,
    tokens::{Ink, LINE_FOCUS, LINE_REST, MOTION_SLOW},
};

/// How far something is.
pub struct Progress {
    part: f32,
    words: Words,
    done: u64,
    total: u64,
    rate: u64,
    eta: Option<u64>,
}

/// A line that grows heavier as `part` goes from 0 to 1, with the figures under it.
pub fn progress(part: f32) -> Progress {
    Progress { part: part.clamp(0.0, 1.0), words: Words::default(), done: 0, total: 0, rate: 0, eta: None }
}

impl Progress {
    /// What is happening right now.
    pub fn words(mut self, words: impl Into<Words>) -> Self {
        self.words = words.into();
        self
    }

    /// Bytes so far and in all. A total of 0 means that nobody knows.
    pub fn bytes(mut self, done: u64, total: u64) -> Self {
        (self.done, self.total) = (done, total);
        self
    }

    /// Bytes per second.
    pub fn rate(mut self, rate: u64) -> Self {
        self.rate = rate;
        self
    }

    /// Seconds that are left.
    pub fn eta(mut self, seconds: u64) -> Self {
        self.eta = Some(seconds);
        self
    }
}

impl<M: Clone + 'static> From<Progress> for Node<M> {
    fn from(p: Progress) -> Self {
        crate::part(move |look| {
            let at = look.env.ease(Id::new("progress"), p.part, p.part, MOTION_SLOW);
            let line = stack([
                space().width(FILL).height(LINE_REST).back(Ink::Border).at(Align::Start, Align::End),
                row([
                    space().width(Length::Fill(at.max(0.0001))).height(LINE_FOCUS).back(Ink::Accent),
                    space().width(Length::Fill((1.0 - at).max(0.0001))),
                ])
                .width(FILL)
                .at(Align::Start, Align::End),
            ])
            .width(FILL);
            let figures = |w: Words| Node::from(text(w).size(15.0).figures().ink(Ink::Text2));
            let mut under = Vec::new();
            if p.done > 0 || p.total > 0 {
                let (d, t) = (bytes(p.done), bytes(p.total));
                let words = if p.total > 0 {
                    crate::t(format!("{} / {}", d.tr, t.tr), format!("{} / {}", d.en, t.en))
                } else {
                    d
                };
                under.push(figures(words));
            }
            if p.rate > 0 {
                under.push(figures(rate(p.rate)));
            }
            if let Some(s) = p.eta {
                under.push(figures(remaining(s)));
            }
            let head = row([
                Node::from(text(p.words).size(16.0).medium().lines(1)).width(FILL),
                text(percent(p.part)).size(16.0).figures().strong().into(),
            ]);
            let mut rows = vec![head.gap(24.0).width(FILL), line];
            if !under.is_empty() {
                rows.push(row(under).gap(24.0));
            }
            column(rows).gap(10.0).width(FILL)
        })
        .width(FILL)
    }
}
