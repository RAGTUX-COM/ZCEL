//! Draws SVGs made at random, to find any that `raster::draw_svg` lets take
//! too much, or that only the last net catches (a panic in usvg or resvg):
//! `cargo run --release -p zcel_io --example fuzz_svg -- 60 out seed.svg...`
//! runs for sixty seconds and keeps in `out` what panicked, took over three
//! seconds or over a gigabyte. One that needs over three ends the run; it is
//! `last.svg` there if `KEEP_LAST` is set. The files named are changed at
//! random too. A build without debug assertions is the one that counts.
use std::alloc::{GlobalAlloc, Layout, System};
use std::collections::BTreeMap;
use std::fmt::Write;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use zcel_io::raster;

struct Counting;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
/// Ends the run rather than take all the computer's memory.
const MOST: usize = 3 << 30;
fn grow(by: usize) {
    if LIVE.load(Ordering::Relaxed) + by > MOST {
        std::process::abort();
    }
    PEAK.fetch_max(
        LIVE.fetch_add(by, Ordering::Relaxed) + by,
        Ordering::Relaxed,
    );
}
#[allow(unsafe_code)]
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        grow(l.size());
        unsafe { System.alloc(l) }
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        grow(l.size());
        unsafe { System.alloc_zeroed(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        LIVE.fetch_sub(l.size(), Ordering::Relaxed);
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static A: Counting = Counting;

struct Random {
    state: u64,
    /// One number in so many is not one of an ordinary drawing.
    wild: u64,
}

impl Random {
    fn next(&mut self) -> u64 {
        self.state ^= self.state << 13;
        self.state ^= self.state >> 7;
        self.state ^= self.state << 17;
        self.state >> 8
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    fn one_in(&mut self, n: u64) -> bool {
        self.below(n) == 0
    }

    fn of<'a>(&mut self, list: &[&'a str]) -> &'a str {
        list[self.below(list.len() as u64) as usize]
    }

    fn number(&mut self) -> String {
        let part = self.below(2_000_001) as f64 / 1e6 - 1.;
        if self.one_in(self.wild) {
            return match self.below(4) {
                0 => format!("{:e}", part * 10f64.powi(self.below(76) as i32 - 38)),
                1 | 2 => format!("{:.0}", part * 10f64.powi(self.below(11) as i32)),
                _ => self.of(&["0", "-0", "1e-40", "3e38", "1", "-1"]).into(),
            };
        }
        match self.below(4) {
            0 => format!("{:.3}", part.abs() * 3.),
            _ => format!("{:.1}", part * 60. + 50.),
        }
    }

    fn numbers(&mut self, most: u64) -> String {
        let count = 1 + self.below(most);
        (0..count).map(|_| self.number() + " ").collect()
    }

    fn transform(&mut self) -> String {
        let one = |r: &mut Self| match r.below(5) {
            0 => format!("translate({} {})", r.number(), r.number()),
            1 => format!("scale({})", r.number()),
            2 => format!("rotate({})", r.number()),
            3 => format!("skewX({})", r.number()),
            _ => {
                let six: Vec<String> = (0..6).map(|_| r.number()).collect();
                format!("matrix({})", six.join(" "))
            }
        };
        (0..=self.below(2)).map(|_| one(self)).collect()
    }

    /// A definition made before the `at`th; `#d3` and the like.
    fn name(&mut self, at: u64) -> String {
        // Now and then one that comes to itself.
        let at = if self.one_in(200) { at + 3 } else { at };
        format!("#d{}", self.below(at.max(1)))
    }

    fn paint(&mut self, at: u64) -> String {
        match self.below(6) {
            0 | 1 => format!("url({})", self.name(at)),
            2 => self.of(&["none", "context-fill", "context-stroke"]).into(),
            _ => self
                .of(&["red", "#1a73", "rgba(0,80,200,.4)", "green"])
                .into(),
        }
    }

    fn look(&mut self, out: &mut String, at: u64) {
        for _ in 0..self.below(6) {
            let (name, value) = match self.below(20) {
                0 | 1 => ("transform", self.transform()),
                2 | 3 => ("fill", self.paint(at)),
                4..=6 => ("stroke", self.paint(at)),
                7 => ("stroke-width", self.number()),
                8 => ("stroke-dasharray", self.numbers(4)),
                9 => ("stroke-linecap", self.of(&["round", "square"]).into()),
                10 => ("stroke-linejoin", self.of(&["round", "bevel"]).into()),
                11 => ("stroke-miterlimit", self.number()),
                12 => ("opacity", ".5".into()),
                13 => ("clip-path", format!("url({})", self.name(at))),
                14 => ("mask", format!("url({})", self.name(at))),
                15 => ("filter", format!("url({})", self.name(at))),
                16 => ("filter", format!("blur({})", self.number())),
                17 => ("marker-mid", format!("url({})", self.name(at))),
                18 => ("shape-rendering", "crispEdges".into()),
                _ => (
                    "style",
                    self.of(&["mix-blend-mode:hue", "isolation:isolate"]).into(),
                ),
            };
            if !out[out.rfind('<').unwrap_or(0)..].contains(&format!(" {name}=")) {
                let _ = write!(out, " {name}=\"{value}\"");
            }
        }
    }

    fn sides(&mut self, out: &mut String, names: &[&str]) {
        for name in names {
            if !self.one_in(6) {
                let unit = if self.one_in(8) { "%" } else { "" };
                let _ = write!(out, " {name}=\"{}{unit}\"", self.number());
            }
        }
    }

    fn path(&mut self) -> String {
        let mut d = format!("M{} {}", self.number(), self.number());
        let count = if self.one_in(60) { 3000 } else { 7 };
        for _ in 0..1 + self.below(count) {
            let kind = self.of(&["L", "l", "C", "Q", "q", "A", "S", "T", "h", "z", "M"]);
            d += kind;
            let count = match kind {
                "C" => 6,
                "Q" | "q" | "S" => 4,
                "h" => 1,
                "z" => 0,
                "A" => {
                    let _ = write!(d, "{} {} {} 0 1 ", self.number(), self.number(), 30);
                    2
                }
                _ => 2,
            };
            for _ in 0..count {
                d += &self.number();
                d.push(' ');
            }
        }
        d
    }

    fn shape(&mut self, out: &mut String, at: u64, deep: u64) {
        let kind = self.below(if deep > 4 { 8 } else { 13 });
        let tag = [
            "path", "path", "rect", "circle", "polyline", "line", "use", "text", "image", "g", "g",
            "svg", "g",
        ][kind as usize];
        let _ = write!(out, "<{tag}");
        match tag {
            "path" => {
                let _ = write!(out, " d=\"{}\"", self.path());
            }
            "polyline" => {
                let _ = write!(out, " points=\"{}\"", self.numbers(12));
            }
            "rect" => self.sides(out, &["x", "y", "width", "height", "rx"]),
            "circle" => self.sides(out, &["cx", "cy", "r"]),
            "line" => self.sides(out, &["x1", "y1", "x2", "y2"]),
            "use" => {
                self.sides(out, &["x", "y", "width"]);
                let _ = write!(out, " href=\"{}\"", self.name(at));
            }
            "text" => self.sides(out, &["x", "y", "font-size", "letter-spacing", "dx"]),
            "svg" => {
                self.sides(out, &["x", "y", "width", "height"]);
                let _ = write!(out, " viewBox=\"0 0 {} {}\"", self.number(), self.number());
            }
            "image" => {
                self.sides(out, &["x", "y", "width", "height"]);
                let mut nested = String::new();
                if deep < 3 {
                    self.svg(&mut nested, 3);
                }
                let nested = nested.replace('%', "%25").replace('#', "%23");
                let nested = nested.replace('"', "%22").replace('<', "%3C");
                let _ = write!(out, " href=\"data:image/svg+xml,{nested}\"");
            }
            _ => {}
        }
        self.look(out, at);
        out.push('>');
        match tag {
            "text" => {
                *out += self.of(&[
                    "A",
                    "zcel",
                    "\u{65e5}\u{672c}",
                    "\u{1f600} x",
                    "fi <tspan dy=\"9\">b</tspan>",
                ]);
            }
            "g" | "svg" => {
                for _ in 0..self.below(4) {
                    self.shape(out, at, deep + 1);
                }
            }
            _ => {}
        }
        let _ = write!(out, "</{tag}>");
    }

    fn step(&mut self, out: &mut String, at: u64) {
        let tag = self.of(&[
            "feGaussianBlur",
            "feOffset",
            "feFlood",
            "feBlend",
            "feComposite",
            "feMerge",
            "feTile",
            "feImage",
            "feColorMatrix",
            "feConvolveMatrix",
            "feMorphology",
            "feDisplacementMap",
            "feTurbulence",
            "feDiffuseLighting",
            "feSpecularLighting",
            "feDropShadow",
            "feComponentTransfer",
        ]);
        let _ = write!(out, "<{tag}");
        if self.one_in(3) {
            self.sides(out, &["x", "y", "width", "height"]);
        }
        let from = self.of(&["SourceGraphic", "SourceAlpha", "r1", "r2"]);
        let _ = write!(
            out,
            " in=\"{from}\" in2=\"r1\" result=\"r{}\"",
            self.below(3)
        );
        let mut inside = "";
        match tag {
            "feGaussianBlur" => {
                let _ = write!(out, " stdDeviation=\"{}\"", self.numbers(2));
            }
            "feOffset" => self.sides(out, &["dx", "dy"]),
            "feDropShadow" => self.sides(out, &["dx", "dy", "stdDeviation"]),
            "feComposite" => {
                let kind = self.of(&["in", "out", "xor", "arithmetic"]);
                let _ = write!(out, " operator=\"{kind}\"");
                self.sides(out, &["k1", "k2", "k3", "k4"]);
            }
            "feMerge" => inside = "<feMergeNode in=\"SourceGraphic\"/><feMergeNode in=\"r1\"/>",
            "feImage" => {
                let _ = write!(out, " href=\"{}\"", self.name(at));
            }
            "feColorMatrix" => *out += " type=\"hueRotate\" values=\"40\"",
            "feConvolveMatrix" => {
                let side = 1 + self.below(6);
                let mode = self.of(&["wrap", "none", "duplicate"]);
                let all: String = (0..side * side).map(|_| self.number() + " ").collect();
                let _ = write!(
                    out,
                    " order=\"{side}\" edgeMode=\"{mode}\" kernelMatrix=\"{all}\""
                );
            }
            "feMorphology" => {
                let _ = write!(out, " operator=\"dilate\" radius=\"{}\"", self.numbers(2));
            }
            "feDisplacementMap" => self.sides(out, &["scale"]),
            "feTurbulence" => {
                self.sides(out, &["baseFrequency", "numOctaves", "seed"]);
                *out += self.of(&["", " stitchTiles=\"stitch\"", " type=\"fractalNoise\""]);
            }
            "feDiffuseLighting" | "feSpecularLighting" => {
                self.sides(out, &["surfaceScale", "specularExponent"]);
                inside = self.of(&[
                    "<feDistantLight azimuth=\"40\" elevation=\"9\"/>",
                    "<fePointLight x=\"9\" y=\"1e9\" z=\"4\"/>",
                    "<feSpotLight x=\"9\" y=\"9\" z=\"40\" pointsAtX=\"60\" limitingConeAngle=\"9\"/>",
                ]);
            }
            "feComponentTransfer" => {
                inside = "<feFuncR type=\"table\" tableValues=\"1 0 .4\"/><feFuncA type=\"gamma\" exponent=\"-3\"/>";
            }
            _ => {}
        }
        let _ = write!(out, ">{inside}</{tag}>");
    }

    fn definition(&mut self, out: &mut String, at: u64, deep: u64) {
        let tag = self.of(&[
            "pattern",
            "pattern",
            "clipPath",
            "clipPath",
            "mask",
            "filter",
            "filter",
            "marker",
            "marker",
            "linearGradient",
            "radialGradient",
            "g",
            "symbol",
            "path",
        ]);
        let _ = write!(out, "<{tag} id=\"d{at}\"");
        let units = self.of(&["userSpaceOnUse", "objectBoundingBox"]);
        match tag {
            "pattern" => {
                self.sides(out, &["x", "y", "width", "height"]);
                let _ = write!(out, " patternUnits=\"{units}\"");
                if self.one_in(3) {
                    let _ = write!(out, " patternTransform=\"{}\"", self.transform());
                    let _ = write!(out, " viewBox=\"0 0 {} {}\"", self.number(), self.number());
                }
            }
            "mask" | "filter" => {
                let (kind, inner) = match tag {
                    "mask" => ("maskUnits", "maskContentUnits"),
                    _ => ("filterUnits", "primitiveUnits"),
                };
                if self.one_in(2) {
                    self.sides(out, &["x", "y", "width", "height"]);
                    let _ = write!(out, " {kind}=\"{units}\"");
                } else if self.one_in(5) {
                    let _ = write!(out, " {inner}=\"objectBoundingBox\"");
                }
            }
            "clipPath" => {
                let _ = write!(out, " clipPathUnits=\"{units}\"");
            }
            "marker" => {
                self.sides(out, &["refX", "refY", "markerWidth", "markerHeight"]);
                *out += self.of(&["", " orient=\"auto\"", " overflow=\"visible\""]);
                if self.one_in(2) {
                    let _ = write!(out, " viewBox=\"0 0 {} {}\"", self.number(), self.number());
                }
            }
            "linearGradient" => self.sides(out, &["x1", "y1", "x2", "y2"]),
            "radialGradient" => self.sides(out, &["cx", "cy", "r", "fx", "fy"]),
            "path" => {
                let _ = write!(out, " d=\"{}\"", self.path());
            }
            _ => {}
        }
        out.push('>');
        for _ in 0..1 + self.below(3) {
            match tag {
                "path" => {}
                "filter" => self.step(out, at),
                "linearGradient" | "radialGradient" => {
                    *out += "<stop offset=\".2\" stop-color=\"red\"/><stop offset=\".9\"/>";
                }
                _ => self.shape(out, at, deep + 3),
            }
        }
        let _ = write!(out, "</{tag}>");
    }

    fn svg(&mut self, out: &mut String, deep: u64) {
        *out += "<svg xmlns=\"http://www.w3.org/2000/svg\"";
        self.sides(out, &["width", "height"]);
        if self.one_in(3) {
            let four: Vec<String> = (0..4).map(|_| self.number()).collect();
            let _ = write!(out, " viewBox=\"{}\"", four.join(" "));
        }
        *out += "><defs>";
        let names = self.below(9);
        for at in 0..names {
            self.definition(out, at, deep);
        }
        *out += "</defs>";
        for _ in 0..1 + self.below(5) {
            self.shape(out, names, deep);
        }
        *out += "</svg>";
    }

    /// A file with some of its bytes, numbers and pieces changed.
    fn changed(&mut self, seed: &[u8]) -> Vec<u8> {
        let mut out = seed.to_vec();
        for _ in 0..1 + self.below(8) {
            let at = self.below(out.len().max(1) as u64) as usize;
            let digit = out[at..].iter().position(u8::is_ascii_digit);
            match (self.below(4), digit) {
                (0..=2, Some(digit)) => {
                    let from = at + digit;
                    let long = out[from..]
                        .iter()
                        .take_while(|b| b.is_ascii_digit())
                        .count();
                    out.splice(from..from + long, self.number().into_bytes());
                }
                _ => {
                    let to = (at + self.below(400) as usize).min(out.len());
                    let piece = out[at..to].to_vec();
                    let place = self.below(out.len() as u64 + 1) as usize;
                    out.splice(place..place, piece);
                }
            }
        }
        out
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let seconds = args.next().and_then(|s| s.parse().ok()).unwrap_or(60);
    let keep = args.next().unwrap_or_else(|| "fuzz".into());
    std::fs::create_dir_all(&keep).unwrap();
    let seeds: Vec<Vec<u8>> = args.map(|p| std::fs::read(p).unwrap()).collect();
    let started = Instant::now();
    let seed = std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos() as u64 | 1;
    let mut random = Random {
        state: seed,
        wild: 40,
    };
    // The place and the words of each panic that was caught.
    static CAUGHT: Mutex<Vec<String>> = Mutex::new(Vec::new());
    std::panic::set_hook(Box::new(|info| {
        let place = info.location().map_or(String::new(), |l| {
            let file = l.file().replace('\\', "/");
            // From the crate's own folder on.
            let at = file.rfind("/src/").and_then(|at| file[..at].rfind('/'));
            format!("{}:{}", &file[at.map_or(0, |at| at + 1)..], l.line())
        });
        if !raster::is_guarded() {
            println!("NOT CAUGHT {place}");
            std::process::abort();
        }
        CAUGHT.lock().unwrap().push(place);
    }));
    let (mut count, mut drawn, mut smaller) = (0u64, 0u64, 0u64);
    let (mut slowest, mut most) = (Duration::ZERO, 0);
    let mut places: BTreeMap<String, u64> = BTreeMap::new();
    // The fonts are read once, which is not counted.
    zcel_io::FontBook::system();
    while started.elapsed().as_secs() < seconds {
        random.wild = [8, 40, 200, 2000][random.below(4) as usize];
        let svg = if seeds.is_empty() || random.one_in(2) {
            let mut svg = String::new();
            random.svg(&mut svg, 0);
            svg.into_bytes()
        } else {
            let seed = &seeds[random.below(seeds.len() as u64) as usize];
            random.changed(seed)
        };
        let shown = [100., 100., 700., 5000.][random.below(4) as usize];
        let before = LIVE.load(Ordering::Relaxed);
        PEAK.store(before, Ordering::Relaxed);
        // What draws last is there to be looked at if it never ends.
        if std::env::var_os("KEEP_LAST").is_some() {
            std::fs::write(format!("{keep}/last.svg"), &svg).unwrap();
        }
        let one = Instant::now();
        let done = raster::draw_svg(&svg, (shown, shown));
        let took = one.elapsed();
        let took_bytes = PEAK.load(Ordering::Relaxed) - before;
        count += 1;
        drawn += u64::from(done.is_some());
        smaller += u64::from(done.is_some_and(|d| d.fineness.is_finest));
        slowest = slowest.max(took);
        most = most.max(took_bytes);
        let mut why = String::new();
        for place in CAUGHT.lock().unwrap().drain(..) {
            let seen = places.entry(place.clone()).or_default();
            *seen += 1;
            if *seen <= 3 {
                why = place.replace(['/', ':'], "_");
            }
        }
        if took.as_secs() >= 3 {
            why = format!("slow{}", took.as_millis());
        }
        if took_bytes >= 1 << 30 {
            why = format!("large{}", took_bytes >> 20);
        }
        if !why.is_empty() {
            std::fs::write(format!("{keep}/{why}_{count}.svg"), &svg).unwrap();
        }
    }
    println!(
        "seed {seed}: {count} files, {drawn} drawn ({smaller} no larger than so), {} refused",
        count - drawn
    );
    println!("slowest {slowest:?}, most memory {} MB", most >> 20);
    println!("panics caught: {places:#?}");
}
