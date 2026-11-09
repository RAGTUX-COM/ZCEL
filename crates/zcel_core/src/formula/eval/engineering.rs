//! Engineering functions: number bases (DEC2BIN and friends), bit
//! operations, DELTA, GESTEP, the error function, CONVERT and complex
//! numbers (COMPLEX and IM*).

// The error function's coefficients are the reference's, to the digit.
#![allow(clippy::excessive_precision)]

use super::{Arg, Eval, Result, Value};
use crate::CellError;
use crate::value::format_general;

/// A number in base `radix` with `digits` digits, as text; negative
/// numbers in two's complement, as the DEC2 functions write them.
fn to_base(n: i64, radix: u32, digits: u32) -> String {
    let limit = (radix as i64).pow(digits);
    let n = if n < 0 { n + limit } else { n };
    let mut out = Vec::new();
    let mut v = n;
    loop {
        out.push(std::char::from_digit((v % i64::from(radix)) as u32, radix).unwrap_or('0'));
        v /= i64::from(radix);
        if v == 0 {
            break;
        }
    }
    out.iter().rev().collect::<String>().to_ascii_uppercase()
}

/// The value of `digits`-digit two's complement text in base `radix`.
fn from_base(text: &str, radix: u32, digits: u32) -> Option<i64> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > digits as usize {
        return None;
    }
    let mut v: i64 = 0;
    for c in text.chars() {
        v = v * i64::from(radix) + i64::from(c.to_digit(radix)?);
    }
    let limit = (radix as i64).pow(digits);
    Some(if v >= limit / 2 { v - limit } else { v })
}

/// The error function, after Sun's fdlibm `s_erf.c` (accurate to within
/// an ulp or so).
pub(super) fn erf(x: f64) -> f64 {
    if x.is_nan() {
        return f64::NAN;
    }
    if x.is_infinite() {
        return x.signum();
    }
    let ax = x.abs();
    if ax < 0.84375 {
        if ax < 3.725_290_298_461_914e-9 {
            return x + ERX_TINY * x;
        }
        let z = x * x;
        let r = PP[0] + z * (PP[1] + z * (PP[2] + z * (PP[3] + z * PP[4])));
        let s = 1. + z * (QQ[0] + z * (QQ[1] + z * (QQ[2] + z * (QQ[3] + z * QQ[4]))));
        return x + x * (r / s);
    }
    if ax < 1.25 {
        let s = ax - 1.;
        let p =
            PA[0] + s * (PA[1] + s * (PA[2] + s * (PA[3] + s * (PA[4] + s * (PA[5] + s * PA[6])))));
        let q =
            1. + s * (QA[0] + s * (QA[1] + s * (QA[2] + s * (QA[3] + s * (QA[4] + s * QA[5])))));
        let v = ERX + p / q;
        return if x >= 0. { v } else { -v };
    }
    if ax >= 6. {
        return if x >= 0. { 1. } else { -1. };
    }
    let v = 1. - erfc_tail(ax);
    if x >= 0. { v } else { -v }
}

/// The complementary error function.
pub(super) fn erfc(x: f64) -> f64 {
    if x.is_nan() {
        return f64::NAN;
    }
    let ax = x.abs();
    if ax < 1.25 {
        return 1. - erf(x);
    }
    if ax >= 28. {
        return if x > 0. { 0. } else { 2. };
    }
    let tail = erfc_tail(ax);
    if x > 0. { tail } else { 2. - tail }
}

/// erfc for `1.25 <= x < 28`.
fn erfc_tail(x: f64) -> f64 {
    let s = 1. / (x * x);
    let (r, ss) = if x < 1. / 0.35 {
        (
            RA[0]
                + s * (RA[1]
                    + s * (RA[2]
                        + s * (RA[3] + s * (RA[4] + s * (RA[5] + s * (RA[6] + s * RA[7])))))),
            1. + s
                * (SA[0]
                    + s * (SA[1]
                        + s * (SA[2]
                            + s * (SA[3] + s * (SA[4] + s * (SA[5] + s * (SA[6] + s * SA[7]))))))),
        )
    } else {
        (
            RB[0] + s * (RB[1] + s * (RB[2] + s * (RB[3] + s * (RB[4] + s * (RB[5] + s * RB[6]))))),
            1. + s
                * (SB[0]
                    + s * (SB[1]
                        + s * (SB[2] + s * (SB[3] + s * (SB[4] + s * (SB[5] + s * SB[6])))))),
        )
    };
    // x with its low 32 bits cleared, as the reference does.
    let z = f64::from_bits(x.to_bits() & 0xffff_ffff_0000_0000);
    (-z * z - 0.5625).exp() * ((z - x) * (z + x) + r / ss).exp() / x
}

const ERX: f64 = 8.450_629_115_104_675e-1;
const ERX_TINY: f64 = 1.283_791_670_955_125_7e-1;
const PP: [f64; 5] = [
    1.283_791_670_955_125_7e-1,
    -3.250_421_072_470_014_9e-1,
    -2.848_174_957_559_851e-2,
    -5.770_270_296_489_441_7e-3,
    -2.376_301_665_665_016_1e-5,
];
const QQ: [f64; 5] = [
    3.979_172_239_591_553e-1,
    6.502_224_998_876_729e-2,
    5.081_306_281_875_766e-3,
    1.324_947_380_043_216_1e-4,
    -3.960_228_278_775_368e-6,
];
const PA: [f64; 7] = [
    -2.362_118_560_752_659_7e-3,
    4.148_561_186_837_483e-1,
    -3.722_078_760_357_013e-1,
    3.183_466_199_011_617e-1,
    -1.108_946_942_823_966_8e-1,
    3.547_830_432_561_823_4e-2,
    -2.166_375_594_868_790_6e-3,
];
const QA: [f64; 6] = [
    1.064_208_804_008_442_3e-1,
    5.403_979_177_021_71e-1,
    7.182_865_441_419_627e-2,
    1.261_712_198_087_616_4e-1,
    1.363_708_391_202_905e-2,
    1.198_449_984_679_910_4e-2,
];
const RA: [f64; 8] = [
    -9.864_944_034_847_148e-3,
    -6.938_585_727_071_818e-1,
    -1.055_862_622_532_329_2e1,
    -6.237_533_245_032_600_5e1,
    -1.623_966_694_625_734_8e2,
    -1.846_050_929_067_110_4e2,
    -8.128_743_550_630_033e1,
    -9.814_329_344_169_145,
];
const SA: [f64; 8] = [
    1.965_127_166_743_925_6e1,
    1.376_577_541_435_190_4e2,
    4.345_658_774_752_292e2,
    6.453_872_717_332_679e2,
    4.290_081_400_275_228e2,
    1.086_350_055_417_794_4e2,
    6.570_249_770_319_282,
    -6.042_441_521_485_488e-2,
];
const RB: [f64; 7] = [
    -9.864_942_924_700_099e-3,
    -7.992_832_376_805_23e-1,
    -1.775_795_491_775_452_1e1,
    -1.606_363_848_558_219_2e2,
    -6.375_664_433_683_896e2,
    -1.025_095_131_611_077_3e3,
    -4.835_191_916_086_514e2,
];
const SB: [f64; 7] = [
    3.033_806_074_348_246e1,
    3.257_925_129_965_739e2,
    1.536_729_586_084_437e3,
    3.199_858_219_508_596e3,
    2.553_050_406_433_164e3,
    4.745_285_412_069_553e2,
    -2.244_095_244_658_582_3e1,
];

/// A unit CONVERT knows: its name, the group it belongs to, its size in
/// the group's base unit, and whether metric prefixes may go before it.
struct Unit {
    name: &'static str,
    group: u8,
    size: f64,
    prefixes: bool,
}

const fn unit(name: &'static str, group: u8, size: f64, prefixes: bool) -> Unit {
    Unit {
        name,
        group,
        size,
        prefixes,
    }
}

const WEIGHT: u8 = 1;
const DISTANCE: u8 = 2;
const TIME: u8 = 3;
const PRESSURE: u8 = 4;
const FORCE: u8 = 5;
const ENERGY: u8 = 6;
const POWER: u8 = 7;
const MAGNETISM: u8 = 8;
const TEMPERATURE: u8 = 9;
const VOLUME: u8 = 10;
const AREA: u8 = 11;
const INFORMATION: u8 = 12;
const SPEED: u8 = 13;

const UNITS: &[Unit] = &[
    unit("g", WEIGHT, 1., true),
    unit("sg", WEIGHT, 14_593.902_937_206_365, false),
    unit("lbm", WEIGHT, 453.592_37, false),
    unit("u", WEIGHT, 1.660_539_040e-24, true),
    unit("ozm", WEIGHT, 28.349_523_125, false),
    unit("grain", WEIGHT, 0.064_798_91, false),
    unit("cwt", WEIGHT, 45_359.237, false),
    unit("shweight", WEIGHT, 45_359.237, false),
    unit("uk_cwt", WEIGHT, 50_802.345_44, false),
    unit("lcwt", WEIGHT, 50_802.345_44, false),
    unit("hweight", WEIGHT, 50_802.345_44, false),
    unit("stone", WEIGHT, 6_350.293_18, false),
    unit("ton", WEIGHT, 907_184.74, false),
    unit("uk_ton", WEIGHT, 1_016_046.908_8, false),
    unit("LTON", WEIGHT, 1_016_046.908_8, false),
    unit("brton", WEIGHT, 1_016_046.908_8, false),
    unit("m", DISTANCE, 1., true),
    unit("mi", DISTANCE, 1_609.344, false),
    unit("Nmi", DISTANCE, 1_852., false),
    unit("in", DISTANCE, 0.0254, false),
    unit("ft", DISTANCE, 0.3048, false),
    unit("yd", DISTANCE, 0.9144, false),
    unit("ang", DISTANCE, 1e-10, true),
    unit("ell", DISTANCE, 1.143, false),
    unit("ly", DISTANCE, 9.460_730_472_580_8e15, true),
    unit("parsec", DISTANCE, 3.085_677_581_491_367e16, true),
    unit("pc", DISTANCE, 3.085_677_581_491_367e16, true),
    unit("Pica", DISTANCE, 0.000_352_777_777_777_777_8, false),
    unit("Picapt", DISTANCE, 0.000_352_777_777_777_777_8, false),
    unit("pica", DISTANCE, 0.004_233_333_333_333_333, false),
    unit("survey_mi", DISTANCE, 1_609.347_218_694_437_3, false),
    unit("yr", TIME, 31_557_600., false),
    unit("day", TIME, 86_400., false),
    unit("d", TIME, 86_400., false),
    unit("hr", TIME, 3_600., false),
    unit("mn", TIME, 60., false),
    unit("min", TIME, 60., false),
    unit("sec", TIME, 1., true),
    unit("s", TIME, 1., true),
    unit("Pa", PRESSURE, 1., true),
    unit("p", PRESSURE, 1., true),
    unit("atm", PRESSURE, 101_325., true),
    unit("at", PRESSURE, 101_325., true),
    unit("mmHg", PRESSURE, 133.322_368_421_052_6, true),
    unit("psi", PRESSURE, 6_894.757_293_168_361, false),
    unit("Torr", PRESSURE, 133.322_368_421_052_6, false),
    unit("N", FORCE, 1., true),
    unit("dyn", FORCE, 1e-5, true),
    unit("dy", FORCE, 1e-5, true),
    unit("lbf", FORCE, 4.448_221_615_260_5, false),
    unit("pond", FORCE, 0.009_806_65, true),
    unit("J", ENERGY, 1., true),
    unit("e", ENERGY, 1e-7, true),
    unit("c", ENERGY, 4.184, true),
    unit("cal", ENERGY, 4.1868, true),
    unit("eV", ENERGY, 1.602_176_634e-19, true),
    unit("ev", ENERGY, 1.602_176_634e-19, true),
    unit("HPh", ENERGY, 2_684_519.537_696_172_7, false),
    unit("hh", ENERGY, 2_684_519.537_696_172_7, false),
    unit("Wh", ENERGY, 3_600., true),
    unit("wh", ENERGY, 3_600., true),
    unit("flb", ENERGY, 1.355_817_948_331_400_4, false),
    unit("BTU", ENERGY, 1_055.055_852_62, false),
    unit("btu", ENERGY, 1_055.055_852_62, false),
    unit("HP", POWER, 745.699_871_582_270_2, false),
    unit("h", POWER, 745.699_871_582_270_2, false),
    unit("PS", POWER, 735.498_75, false),
    unit("W", POWER, 1., true),
    unit("w", POWER, 1., true),
    unit("T", MAGNETISM, 1., true),
    unit("ga", MAGNETISM, 1e-4, true),
    unit("C", TEMPERATURE, 1., false),
    unit("cel", TEMPERATURE, 1., false),
    unit("F", TEMPERATURE, 1., false),
    unit("fah", TEMPERATURE, 1., false),
    unit("K", TEMPERATURE, 1., true),
    unit("kel", TEMPERATURE, 1., true),
    unit("Rank", TEMPERATURE, 1., false),
    unit("Reau", TEMPERATURE, 1., false),
    unit("tsp", VOLUME, 4.928_921_593_75e-6, false),
    unit("tspm", VOLUME, 5e-6, false),
    unit("tbs", VOLUME, 1.478_676_478_125e-5, false),
    unit("oz", VOLUME, 2.957_352_956_25e-5, false),
    unit("cup", VOLUME, 2.365_882_365e-4, false),
    unit("pt", VOLUME, 4.731_764_73e-4, false),
    unit("us_pt", VOLUME, 4.731_764_73e-4, false),
    unit("uk_pt", VOLUME, 5.682_612_5e-4, false),
    unit("qt", VOLUME, 9.463_529_46e-4, false),
    unit("uk_qt", VOLUME, 1.136_522_5e-3, false),
    unit("gal", VOLUME, 3.785_411_784e-3, false),
    unit("uk_gal", VOLUME, 4.546_09e-3, false),
    unit("l", VOLUME, 1e-3, true),
    unit("L", VOLUME, 1e-3, true),
    unit("lt", VOLUME, 1e-3, true),
    unit("ang3", VOLUME, 1e-30, true),
    unit("barrel", VOLUME, 0.158_987_294_928, false),
    unit("bushel", VOLUME, 0.035_239_070_166_88, false),
    unit("ft3", VOLUME, 0.028_316_846_592, false),
    unit("in3", VOLUME, 1.638_706_4e-5, false),
    unit("ly3", VOLUME, 8.467_932_484_937_537e47, true),
    unit("m3", VOLUME, 1., true),
    unit("mi3", VOLUME, 4_168_181_825.440_579_6, false),
    unit("yd3", VOLUME, 0.764_554_857_984, false),
    unit("Nmi3", VOLUME, 6_352_182_208., false),
    unit("Pica3", VOLUME, 4.390_912_478_566_529e-11, false),
    unit("Picapt3", VOLUME, 4.390_912_478_566_529e-11, false),
    unit("GRT", VOLUME, 2.831_684_659_2, false),
    unit("regton", VOLUME, 2.831_684_659_2, false),
    unit("MTON", VOLUME, 1.132_673_863_68, false),
    unit("uk_acre", AREA, 4_046.856_422_4, false),
    unit("us_acre", AREA, 4_046.872_609_874_252, false),
    unit("ang2", AREA, 1e-20, true),
    unit("ar", AREA, 100., true),
    unit("ft2", AREA, 0.092_903_04, false),
    unit("ha", AREA, 10_000., false),
    unit("in2", AREA, 6.451_6e-4, false),
    unit("ly2", AREA, 8.950_542_146_206_315e31, true),
    unit("m2", AREA, 1., true),
    unit("Morgen", AREA, 2_500., false),
    unit("mi2", AREA, 2_589_988.110_336, false),
    unit("Nmi2", AREA, 3_429_904., false),
    unit("Pica2", AREA, 1.244_521_604_938_271_6e-7, false),
    unit("Picapt2", AREA, 1.244_521_604_938_271_6e-7, false),
    unit("yd2", AREA, 0.836_127_36, false),
    unit("bit", INFORMATION, 1., true),
    unit("byte", INFORMATION, 8., true),
    unit("admkn", SPEED, 0.514_773_333_333_333_3, false),
    unit("kn", SPEED, 0.514_444_444_444_444_4, false),
    unit("m/h", SPEED, 1. / 3600., true),
    unit("m/hr", SPEED, 1. / 3600., true),
    unit("m/s", SPEED, 1., true),
    unit("m/sec", SPEED, 1., true),
    unit("mph", SPEED, 0.447_04, false),
];

/// The metric and binary prefixes CONVERT accepts, with their factors.
const PREFIXES: &[(&str, f64)] = &[
    ("Y", 1e24),
    ("Z", 1e21),
    ("E", 1e18),
    ("P", 1e15),
    ("T", 1e12),
    ("G", 1e9),
    ("M", 1e6),
    ("k", 1e3),
    ("h", 1e2),
    ("da", 1e1),
    ("e", 1e1),
    ("d", 1e-1),
    ("c", 1e-2),
    ("m", 1e-3),
    ("u", 1e-6),
    ("n", 1e-9),
    ("p", 1e-12),
    ("f", 1e-15),
    ("a", 1e-18),
    ("z", 1e-21),
    ("y", 1e-24),
    ("Yi", 1_208_925_819_614_629_174_706_176.),
    ("Zi", 1_180_591_620_717_411_303_424.),
    ("Ei", 1_152_921_504_606_846_976.),
    ("Pi", 1_125_899_906_842_624.),
    ("Ti", 1_099_511_627_776.),
    ("Gi", 1_073_741_824.),
    ("Mi", 1_048_576.),
    ("ki", 1_024.),
];

/// A unit name as given: the unit and the prefix factor on it.
fn parse_unit(text: &str) -> Option<(&'static Unit, f64)> {
    if let Some(u) = UNITS.iter().find(|u| u.name == text) {
        return Some((u, 1.));
    }
    for (prefix, factor) in PREFIXES {
        if let Some(rest) = text.strip_prefix(prefix)
            && let Some(u) = UNITS.iter().find(|u| u.name == rest && u.prefixes)
        {
            // Binary prefixes only go on bits and bytes.
            if prefix.len() == 2 && prefix.ends_with('i') && u.group != INFORMATION {
                continue;
            }
            // Squared and cubed units take the prefix to that power.
            let power = match rest.chars().last() {
                Some('2') => 2,
                Some('3') => 3,
                _ => 1,
            };
            return Some((u, factor.powi(power)));
        }
    }
    None
}

fn to_kelvin(v: f64, unit: &str) -> f64 {
    match unit {
        "C" | "cel" => v + 273.15,
        "F" | "fah" => (v - 32.) * 5. / 9. + 273.15,
        "Rank" => v * 5. / 9.,
        "Reau" => v * 1.25 + 273.15,
        _ => v,
    }
}

fn from_kelvin(k: f64, unit: &str) -> f64 {
    match unit {
        "C" | "cel" => k - 273.15,
        "F" | "fah" => (k - 273.15) * 9. / 5. + 32.,
        "Rank" => k * 9. / 5.,
        "Reau" => (k - 273.15) * 0.8,
        _ => k,
    }
}

/// A complex number as the IM functions read and write it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Complex {
    re: f64,
    im: f64,
}

impl Complex {
    const fn new(re: f64, im: f64) -> Self {
        Self { re, im }
    }

    /// Reads `a+bi`, `bi`, `a`, `i`, `-i` and the `j` forms; `None` for
    /// text that is not a complex number. Returns the suffix used.
    fn parse(text: &str) -> Option<(Self, char)> {
        let text = text.trim();
        if text.is_empty() {
            return Some((Self::new(0., 0.), 'i'));
        }
        let suffix = text.chars().last().filter(|c| matches!(c, 'i' | 'j'));
        let Some(suffix) = suffix else {
            let re = crate::value::parse_number(text)?;
            return Some((Self::new(re, 0.), 'i'));
        };
        let body = &text[..text.len() - 1];
        // The imaginary part starts at the last sign that is not part of
        // an exponent and not at the very start.
        let split = body
            .char_indices()
            .rev()
            .find(|(i, c)| {
                matches!(c, '+' | '-')
                    && *i > 0
                    && !matches!(body[..*i].chars().last(), Some('e' | 'E'))
            })
            .map(|(i, _)| i);
        let (re_text, im_text) = match split {
            Some(i) => (&body[..i], &body[i..]),
            None => ("", body),
        };
        let im = match im_text {
            "" | "+" => 1.,
            "-" => -1.,
            t => crate::value::parse_number(t)?,
        };
        let re = if re_text.is_empty() {
            0.
        } else {
            crate::value::parse_number(re_text)?
        };
        Some((Self::new(re, im), suffix))
    }

    fn format(self, suffix: char) -> String {
        let (re, im) = (self.re, self.im);
        if im == 0. {
            return format_general(re);
        }
        let im_text = match im {
            1. => String::new(),
            -1. => "-".to_owned(),
            _ => format_general(im),
        };
        if re == 0. {
            return format!("{im_text}{suffix}");
        }
        let sign = if im > 0. { "+" } else { "" };
        format!("{}{sign}{im_text}{suffix}", format_general(re))
    }

    fn abs(self) -> f64 {
        self.re.hypot(self.im)
    }

    fn arg(self) -> f64 {
        self.im.atan2(self.re)
    }

    fn mul(self, o: Self) -> Self {
        Self::new(
            self.re * o.re - self.im * o.im,
            self.re * o.im + self.im * o.re,
        )
    }

    fn div(self, o: Self) -> Option<Self> {
        let d = o.re * o.re + o.im * o.im;
        if d == 0. {
            return None;
        }
        Some(Self::new(
            (self.re * o.re + self.im * o.im) / d,
            (self.im * o.re - self.re * o.im) / d,
        ))
    }

    fn exp(self) -> Self {
        let r = self.re.exp();
        Self::new(r * self.im.cos(), r * self.im.sin())
    }

    fn ln(self) -> Self {
        Self::new(self.abs().ln(), self.arg())
    }

    fn pow(self, n: f64) -> Self {
        let r = self.abs().powf(n);
        let t = self.arg() * n;
        Self::new(r * t.cos(), r * t.sin())
    }

    fn sin(self) -> Self {
        Self::new(
            self.re.sin() * self.im.cosh(),
            self.re.cos() * self.im.sinh(),
        )
    }

    fn cos(self) -> Self {
        Self::new(
            self.re.cos() * self.im.cosh(),
            -self.re.sin() * self.im.sinh(),
        )
    }

    fn sinh(self) -> Self {
        Self::new(
            self.re.sinh() * self.im.cos(),
            self.re.cosh() * self.im.sin(),
        )
    }

    fn cosh(self) -> Self {
        Self::new(
            self.re.cosh() * self.im.cos(),
            self.re.sinh() * self.im.sin(),
        )
    }
}

impl Eval<'_> {
    fn complex_arg(&self, arg: &Arg) -> Result<(Complex, char)> {
        match self.arg_scalar(arg) {
            Value::Error(e) => Err(e),
            Value::Number(n) => Ok((Complex::new(n, 0.), 'i')),
            Value::Blank => Ok((Complex::new(0., 0.), 'i')),
            Value::Text(t) => Complex::parse(&t).ok_or(CellError::Num),
            _ => Err(CellError::Value),
        }
    }

    pub(super) fn engineering(&self, name: &str, args: &[Arg]) -> Result<Value> {
        let num = |i: usize| self.arg_scalar(&args[i]).to_number();
        let text = |i: usize| self.arg_scalar(&args[i]).to_text();
        // Converting between bases, ten digits wide in two's complement.
        if let Some((from, to)) = name.split_once('2')
            && let (Some(from_radix), Some(to_radix)) = (base_radix(from), base_radix(to))
        {
            let value = if from_radix == 10 {
                let n = num(0)?.trunc();
                if n.abs() >= 2f64.powi(if to_radix == 2 { 9 } else { 39 }) {
                    return Err(CellError::Num);
                }
                n as i64
            } else {
                let t = text(0)?;
                from_base(&t, from_radix, 10).ok_or(CellError::Num)?
            };
            if to_radix == 10 {
                return Ok(Value::Number(value as f64));
            }
            // Values that need more than ten digits do not fit.
            let limit: i64 = if to_radix == 2 {
                512
            } else {
                (to_radix as i64).pow(9)
            };
            if value >= limit || value < -limit {
                return Err(CellError::Num);
            }
            let digits = to_base(value, to_radix, 10);
            let places = match args.get(1) {
                Some(Arg::Value(Value::Blank)) | None => None,
                Some(a) => Some(self.arg_scalar(a).to_number()?.trunc()),
            };
            return Ok(Value::Text(match places {
                None => digits,
                Some(p) if value < 0 => {
                    if p <= 0. || p > 10. {
                        return Err(CellError::Num);
                    }
                    digits
                }
                Some(p) => {
                    if p <= 0. || p > 10. || (p as usize) < digits.len() {
                        return Err(CellError::Num);
                    }
                    format!("{}{digits}", "0".repeat(p as usize - digits.len()))
                }
            }));
        }
        Ok(match name {
            "BITAND" | "BITOR" | "BITXOR" => {
                let (a, b) = (num(0)?, num(1)?);
                let ok = |v: f64| v >= 0. && v.fract() == 0. && v < 2f64.powi(48);
                if !ok(a) || !ok(b) {
                    return Err(CellError::Num);
                }
                let (a, b) = (a as u64, b as u64);
                Value::Number(match name {
                    "BITAND" => a & b,
                    "BITOR" => a | b,
                    _ => a ^ b,
                } as f64)
            }
            "BITLSHIFT" | "BITRSHIFT" => {
                let (n, shift) = (num(0)?, num(1)?.trunc());
                if n < 0. || n.fract() != 0. || n >= 2f64.powi(48) || shift.abs() > 53. {
                    return Err(CellError::Num);
                }
                let left = (name == "BITLSHIFT") == (shift >= 0.);
                let by = shift.abs() as u32;
                let n = n as u64;
                let result = if left {
                    n.checked_shl(by)
                        .filter(|r| *r < (1u64 << 48))
                        .ok_or(CellError::Num)?
                } else {
                    n.checked_shr(by).unwrap_or(0)
                };
                Value::Number(result as f64)
            }
            "DELTA" => {
                let (a, b) = (num(0)?, self.opt_number(args, 1, 0.)?);
                Value::Number(f64::from(u8::from(a == b)))
            }
            "GESTEP" => {
                let (a, step) = (num(0)?, self.opt_number(args, 1, 0.)?);
                Value::Number(f64::from(u8::from(a >= step)))
            }
            "ERF" => {
                let lower = num(0)?;
                match args.get(1) {
                    Some(Arg::Value(Value::Blank)) | None => Value::number(erf(lower)),
                    Some(a) => {
                        let upper = self.arg_scalar(a).to_number()?;
                        Value::number(erf(upper) - erf(lower))
                    }
                }
            }
            "ERF.PRECISE" => Value::number(erf(num(0)?)),
            "ERFC" | "ERFC.PRECISE" => Value::number(erfc(num(0)?)),
            "CONVERT" => {
                let n = num(0)?;
                let (from, to) = (text(1)?, text(2)?);
                let ((from_unit, from_factor), (to_unit, to_factor)) = (
                    parse_unit(&from).ok_or(CellError::NA)?,
                    parse_unit(&to).ok_or(CellError::NA)?,
                );
                if from_unit.group != to_unit.group {
                    return Err(CellError::NA);
                }
                if from_unit.group == TEMPERATURE {
                    let k = to_kelvin(n * from_factor, from_unit.name);
                    return Ok(Value::number(from_kelvin(k, to_unit.name) / to_factor));
                }
                Value::number(n * from_factor * from_unit.size / (to_unit.size * to_factor))
            }
            "COMPLEX" => {
                let (re, im) = (num(0)?, num(1)?);
                let suffix = match args.get(2) {
                    Some(Arg::Value(Value::Blank)) | None => 'i',
                    Some(a) => match self.arg_scalar(a).to_text()?.as_str() {
                        "i" => 'i',
                        "j" => 'j',
                        _ => return Err(CellError::Value),
                    },
                };
                Value::Text(Complex::new(re, im).format(suffix))
            }
            "IMSUM" | "IMPRODUCT" => {
                let mut suffix = None;
                let mut total = if name == "IMSUM" {
                    Complex::new(0., 0.)
                } else {
                    Complex::new(1., 0.)
                };
                for arg in args {
                    let values: Vec<Value> = match arg {
                        Arg::Value(Value::Array(a)) => a.values().to_vec(),
                        Arg::Range(..) | Arg::Union(_) => {
                            let mut v = Vec::new();
                            for (sheet, r) in self.areas(arg.clone())? {
                                self.cells.for_each_in(sheet, r, &mut |c| {
                                    v.push(Value::from(Some(c)));
                                });
                            }
                            v
                        }
                        Arg::Value(v) => vec![v.clone()],
                    };
                    for v in values {
                        let (c, s) = self.complex_arg(&Arg::Value(v))?;
                        if c.im != 0. {
                            match suffix {
                                None => suffix = Some(s),
                                Some(have) if have != s => return Err(CellError::Value),
                                _ => {}
                            }
                        }
                        total = if name == "IMSUM" {
                            Complex::new(total.re + c.re, total.im + c.im)
                        } else {
                            total.mul(c)
                        };
                    }
                }
                Value::Text(total.format(suffix.unwrap_or('i')))
            }
            "IMSUB" | "IMDIV" => {
                let ((a, sa), (b, sb)) = (self.complex_arg(&args[0])?, self.complex_arg(&args[1])?);
                if a.im != 0. && b.im != 0. && sa != sb {
                    return Err(CellError::Value);
                }
                let suffix = if a.im != 0. { sa } else { sb };
                let result = if name == "IMSUB" {
                    Complex::new(a.re - b.re, a.im - b.im)
                } else {
                    a.div(b).ok_or(CellError::Num)?
                };
                Value::Text(result.format(suffix))
            }
            "IMPOWER" => {
                let (c, suffix) = self.complex_arg(&args[0])?;
                let n = num(1)?;
                if c.re == 0. && c.im == 0. && n <= 0. {
                    return Err(CellError::Num);
                }
                Value::Text(c.pow(n).format(suffix))
            }
            _ => {
                let (c, suffix) = self.complex_arg(&args[0])?;
                let zero = c.re == 0. && c.im == 0.;
                let result = match name {
                    "IMABS" => return Ok(Value::number(c.abs())),
                    "IMAGINARY" => return Ok(Value::Number(c.im)),
                    "IMREAL" => return Ok(Value::Number(c.re)),
                    "IMARGUMENT" => {
                        if zero {
                            return Err(CellError::Div0);
                        }
                        return Ok(Value::number(c.arg()));
                    }
                    "IMCONJUGATE" => Complex::new(c.re, -c.im),
                    "IMSQRT" => c.pow(0.5),
                    "IMEXP" => c.exp(),
                    "IMLN" | "IMLOG10" | "IMLOG2" => {
                        if zero {
                            return Err(CellError::Num);
                        }
                        let l = c.ln();
                        let scale = match name {
                            "IMLOG10" => std::f64::consts::LN_10,
                            "IMLOG2" => std::f64::consts::LN_2,
                            _ => 1.,
                        };
                        Complex::new(l.re / scale, l.im / scale)
                    }
                    "IMSIN" => c.sin(),
                    "IMCOS" => c.cos(),
                    "IMSINH" => c.sinh(),
                    "IMCOSH" => c.cosh(),
                    // The double-angle forms, which keep the last digits
                    // Excel shows better than dividing sines by cosines.
                    "IMTAN" | "IMCOT" | "IMSEC" | "IMCSC" | "IMSECH" | "IMCSCH" => {
                        let (a, b) = (c.re, c.im);
                        let (two_a, two_b) = (2. * a, 2. * b);
                        let (re, im, d) = match name {
                            "IMTAN" => (two_a.sin(), two_b.sinh(), two_a.cos() + two_b.cosh()),
                            "IMCOT" => (two_a.sin(), -two_b.sinh(), two_b.cosh() - two_a.cos()),
                            "IMSEC" => (
                                2. * a.cos() * b.cosh(),
                                2. * a.sin() * b.sinh(),
                                two_a.cos() + two_b.cosh(),
                            ),
                            "IMCSC" => (
                                2. * a.sin() * b.cosh(),
                                -2. * a.cos() * b.sinh(),
                                two_b.cosh() - two_a.cos(),
                            ),
                            "IMSECH" => (
                                2. * a.cosh() * b.cos(),
                                -2. * a.sinh() * b.sin(),
                                two_a.cosh() + two_b.cos(),
                            ),
                            _ => (
                                2. * a.sinh() * b.cos(),
                                -2. * a.cosh() * b.sin(),
                                two_a.cosh() - two_b.cos(),
                            ),
                        };
                        if d == 0. {
                            return Err(CellError::Num);
                        }
                        Complex::new(re / d, im / d)
                    }
                    _ => return Err(CellError::Name),
                };
                if !result.re.is_finite() || !result.im.is_finite() {
                    return Err(CellError::Num);
                }
                Value::Text(result.format(suffix))
            }
        })
    }
}

/// The radix of a base name in DEC2BIN-style function names.
fn base_radix(name: &str) -> Option<u32> {
    Some(match name {
        "DEC" => 10,
        "BIN" => 2,
        "OCT" => 8,
        "HEX" => 16,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn complex_text_round_trips() {
        for (text, re, im) in [
            ("3+4i", 3., 4.),
            ("-2.5i", 0., -2.5),
            ("i", 0., 1.),
            ("-i", 0., -1.),
            ("7", 7., 0.),
            ("1e2+3i", 100., 3.),
            ("8-i", 8., -1.),
        ] {
            let (c, _) = Complex::parse(text).unwrap();
            assert_eq!((c.re, c.im), (re, im), "{text}");
        }
        assert_eq!(Complex::new(8., 1.).format('i'), "8+i");
        assert_eq!(Complex::new(0., -2.5).format('j'), "-2.5j");
        assert_eq!(Complex::new(1., 0.).format('i'), "1");
        assert_eq!(Complex::new(-46., 9.).format('i'), "-46+9i");
        assert_eq!(Complex::new(3., -4.).format('i'), "3-4i");
        assert!(Complex::parse("abc").is_none());
    }

    #[test]
    fn error_function_matches_reference_values() {
        assert!((erf(1.) - 0.842_700_792_949_714_9).abs() < 1e-15);
        assert!((erf(0.745) - 0.707_928_920_095_737_7).abs() < 1e-15);
        assert!((erfc(1.) - 0.157_299_207_050_285_13).abs() < 1e-15);
        assert!((erf(2.5) - 0.999_593_047_982_555_1).abs() < 1e-15);
        assert!((erfc(5.) - 1.537_459_794_428_034_7e-12).abs() < 1e-24);
    }
}
