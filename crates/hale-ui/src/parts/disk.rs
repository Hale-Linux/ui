use crate::{
    lang::{Words, bytes},
    make::{column, row, space},
    node::{Align, FILL, Length, Node},
    parts::text,
    tokens::{Ink, LINE_REST, RADIUS},
};

/// A part of a disk.
pub struct Segment {
    label: Words,
    size: u64,
    ink: Option<Ink>,
}

/// A part with a name and a size in bytes. Free space has no colour, only an edge.
pub fn segment(label: impl Into<Words>, size: u64, ink: Option<Ink>) -> Segment {
    Segment { label: label.into(), size, ink }
}

/// Shows how a disk is divided, with a name and a size under every part.
pub fn disk_bar<M: Clone + 'static>(parts: impl IntoIterator<Item = Segment>) -> Node<M> {
    let parts: Vec<Segment> = parts.into_iter().filter(|p| p.size > 0).collect();
    let total: u64 = parts.iter().map(|p| p.size).sum::<u64>().max(1);
    // Even a tiny part stays visible.
    let share = |p: &Segment| (p.size as f32 / total as f32).max(0.012);
    let bar = row(parts.iter().map(|p| {
        let piece = space().width(Length::Fill(share(p))).height(28.0);
        match p.ink {
            Some(ink) => piece.back(ink),
            None => piece.edge(Ink::Border, [1.0; 4]),
        }
    }))
    .gap(2.0)
    .width(FILL)
    .radius(RADIUS)
    .clip();
    let names = parts.iter().map(|p| {
        let mark = space().width(LINE_REST * 2.0).height(34.0);
        let mark = match p.ink {
            Some(ink) => mark.back(ink),
            None => mark.edge(Ink::Border, [1.0; 4]),
        };
        let words = column([
            text(&p.label).size(15.0).medium().lines(1).into(),
            text(bytes(p.size)).size(14.0).ink(Ink::Text2).into(),
        ]);
        row([mark, words]).gap(10.0).items(Align::Center)
    });
    column([bar, row(names).gap(32.0)]).gap(16.0).width(FILL)
}
