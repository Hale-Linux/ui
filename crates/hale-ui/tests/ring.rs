//! The ring looks like the one of the brand's drafts. Their drawing code made the SVG files whose
//! pictures (by librsvg) are in `tests/ring`; its sizes and weights are used here.

use hale_ui::{headless::Stage, prelude::*, tokens::Color};

struct Page {
    state: RingState,
    stroke: f32,
}

impl App for Page {
    type Msg = ();

    fn view(&self, env: &Env) -> Node<()> {
        let ring = ring(self.state).size(env.width).stroke(self.stroke).ink(Ink::Raw(Color::rgba(0, 0, 0, 255)));
        stack([ring.into()]).fill().back(Ink::Raw(Color::rgba(255, 255, 255, 255)))
    }

    fn update(&mut self, (): (), _: &mut Cx<()>) {}
}

fn kept(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/ring/{name}.png", env!("CARGO_MANIFEST_DIR"));
    let mut decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).unwrap()));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().unwrap();
    let mut data = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut data).unwrap();
    data[..info.buffer_size()].chunks_exact(info.color_type.samples()).map(|p| p[0]).collect()
}

#[test]
fn it_has_the_geometry_of_the_drafts() {
    let states = [
        ("idle", RingState::Idle),
        ("working", RingState::Working),
        ("waiting", RingState::Waiting),
        ("failed", RingState::Failed),
    ];
    for (name, state) in states {
        for (size, stroke) in [(160u32, 5.0), (24, 2.0)] {
            let options = Options { still: true, ..Options::default() };
            let stage = Stage::new(Page { state, stroke }, size, size, 1.0, options);
            let ours = stage.rgba();
            let theirs = kept(&format!("{name}-{size}"));
            assert_eq!(ours.len(), theirs.len() * 4);
            let apart: Vec<u8> = ours.as_chunks::<4>().0.iter().zip(&theirs).map(|(a, b)| a[0].abs_diff(*b)).collect();
            let most = apart.iter().max().unwrap();
            let line = theirs.iter().filter(|v| **v < 250).count() as f32;
            let mean = apart.iter().map(|d| f32::from(*d)).sum::<f32>() / line;
            // Where the heavy part lies on the thin circle the drafts painted the soft edge twice.
            assert!(*most <= 70 && mean < 15.0, "{name} at {size}: {most} at most, {mean:.1} on average");
        }
    }
}
