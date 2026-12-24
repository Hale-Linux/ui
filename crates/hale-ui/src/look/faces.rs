//! Finds the files of a font family, through `fc-list` of fontconfig: it knows every place where fonts can
//! be, those of the person included, and answers from its cache.

use crate::text::{Faces, FontFile};
use std::process::{Command, Stdio};

/// Family and weight of every [`Face`](crate::text::Face), in their order.
const WANTED: [(usize, f32); 7] = [(1, 400.0), (1, 500.0), (1, 600.0), (0, 600.0), (0, 500.0), (2, 400.0), (2, 700.0)];

/// Weights of fontconfig and what they are called everywhere else.
const WEIGHTS: [(f32, f32); 11] = [
    (0.0, 100.0),
    (40.0, 200.0),
    (50.0, 300.0),
    (55.0, 350.0),
    (75.0, 380.0),
    (80.0, 400.0),
    (100.0, 500.0),
    (180.0, 600.0),
    (200.0, 700.0),
    (205.0, 800.0),
    (210.0, 900.0),
];

#[derive(Clone, Debug, PartialEq)]
struct Found {
    path: String,
    index: u32,
    /// `None` for a file that holds every weight.
    weight: Option<f32>,
}

/// The files for the families of a design, as far as they are installed. Waits for another program: not for
/// the thread that draws.
pub(crate) fn find(families: &[Option<String>; 3]) -> Faces {
    let lists = families.each_ref().map(|f| f.as_deref().map(ask).unwrap_or_default());
    WANTED.map(|(family, weight)| pick(&lists[family], weight))
}

fn ask(family: &str) -> Vec<Found> {
    let out = Command::new("fc-list")
        .args(["-f", "%{file}\t%{index}\t%{weight}\t%{variable}\n", &pattern(family)])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    out.map(|o| understand(&String::from_utf8_lossy(&o.stdout))).unwrap_or_default()
}

/// Upright fonts of this family. A few signs mean something in a pattern; here they are only letters.
fn pattern(family: &str) -> String {
    let mut out = String::from(":slant=0:family=");
    for c in family.chars() {
        if matches!(c, '\\' | '-' | ':' | ',' | '=') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn understand(list: &str) -> Vec<Found> {
    let line = |line: &str| {
        let mut fields = line.split('\t');
        let (path, index) = (fields.next()?.to_owned(), fields.next()?.parse::<u32>().ok()?);
        let (weight, variable) = (fields.next()?, fields.next()? == "True");
        // The upper half of the index names a ready made cut of a file with all weights: the file does.
        if !path.starts_with('/') || index > 0xFFFF {
            return None;
        }
        let weight = if variable { None } else { Some(usual(weight.parse().ok()?)) };
        Some(Found { path, index, weight })
    };
    list.lines().take(500).filter_map(line).collect()
}

fn usual(weight: f32) -> f32 {
    let next = WEIGHTS.iter().position(|w| w.0 >= weight).unwrap_or(WEIGHTS.len() - 1);
    let (b, a) = (WEIGHTS[next], WEIGHTS[next.saturating_sub(1)]);
    if b.0 <= a.0 { b.1 } else { a.1 + (b.1 - a.1) * ((weight - a.0) / (b.0 - a.0)).clamp(0.0, 1.0) }
}

/// A file with all weights is best, then the one whose weight is nearest.
fn pick(all: &[Found], weight: f32) -> Option<FontFile> {
    let far = |f: &Found| f.weight.map_or(-1.0, |w| (w - weight).abs());
    let best = all.iter().min_by(|a, b| far(a).total_cmp(&far(b)).then_with(|| a.path.cmp(&b.path)))?;
    Some(FontFile {
        path: best.path.clone().into(),
        index: best.index,
        weight: best.weight.is_none().then_some(weight),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_stays_a_name() {
        assert_eq!(pattern("Lora"), ":slant=0:family=Lora");
        assert_eq!(pattern("A-B:file=/etc/x,C\\"), ":slant=0:family=A\\-B\\:file\\=/etc/x\\,C\\\\");
    }

    #[test]
    fn the_best_file_is_picked() {
        let some = "/f/Regular.ttf\t0\t80\tFalse\n/f/Bold.ttf\t0\t200\tFalse\n/f/Thin.ttf\t0\t0\tFalse\nnonsense\n\
                    relative.ttf\t0\t80\tFalse\n/f/x.ttf\tx\t80\tFalse\n";
        let all = understand(some);
        assert_eq!(all.len(), 3);
        let name = |w| pick(&all, w).unwrap().path.display().to_string();
        assert_eq!(
            [400.0, 500.0, 600.0, 700.0].map(name),
            ["/f/Regular.ttf", "/f/Regular.ttf", "/f/Bold.ttf", "/f/Bold.ttf"]
        );

        let whole = "/f/V.ttf\t65536\t80\tFalse\n/f/V.ttf\t0\t[0 210]\tTrue\n/f/Regular.ttf\t0\t80\tFalse\n";
        let best = pick(&understand(whole), 500.0).unwrap();
        assert_eq!((best.path.to_str(), best.index, best.weight), (Some("/f/V.ttf"), 0, Some(500.0)));
        assert!(pick(&[], 400.0).is_none());
    }

    #[test]
    fn a_family_that_is_not_there_changes_nothing() {
        assert!(find(&[None, Some("No Such Family 0x7f".into()), None]).iter().all(Option::is_none));
    }
}
