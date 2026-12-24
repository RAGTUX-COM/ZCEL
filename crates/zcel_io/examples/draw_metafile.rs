//! Draws a Windows metafile into a PNG, so many pixels across and down:
//! `draw_metafile in.emf out.png 1260 945`.

use std::sync::Arc;

use zcel_core::Picture;
use zcel_core::shape::mark::{Affine, Mark, Paint, Segment};
use zcel_io::{FontBook, raster};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [from, to, width, height] = &args[..] else {
        eprintln!("draw_metafile <file> <out.png> <width> <height>");
        std::process::exit(2);
    };
    let (w, h): (f64, f64) = (width.parse().unwrap(), height.parse().unwrap());
    let extension = from.rsplit('.').next();
    let picture = Picture::from_bytes(std::fs::read(from).unwrap(), extension).unwrap();
    let mark = Mark::Fill {
        path: vec![
            Segment::Move((0., 0.)),
            Segment::Line((w, 0.)),
            Segment::Line((w, h)),
            Segment::Line((0., h)),
            Segment::Close,
        ],
        paint: Paint::Picture {
            picture: Arc::new(picture),
            to_image: Affine::scale(1. / w, 1. / h),
            tiled: false,
            alpha: 1.,
            tints: Arc::default(),
        },
    };
    let within = Some([0., 0., w, h]);
    let started = std::time::Instant::now();
    let raster = raster::draw(&[mark], 1., within, FontBook::system()).expect("draws");
    println!("{from}: {:?}", started.elapsed());
    std::fs::write(to, raster.png().unwrap()).unwrap();
}
