//! Random Number Generation.

use super::*;

/// What Random Number Generation is asked.
#[derive(Debug, Clone, PartialEq)]
pub struct Random {
    /// How many columns of numbers.
    pub variables: u32,
    /// How many numbers in each.
    pub count: u32,
    pub kind: Distribution,
    /// The same seed gives the same numbers, and those Excel gives for it.
    /// Without one, or with 0, they start from `chance`.
    pub seed: Option<f64>,
    pub chance: u32,
}

/// The distributions the numbers are drawn from.
#[derive(Debug, Clone, PartialEq)]
pub enum Distribution {
    Uniform {
        from: f64,
        to: f64,
    },
    Normal {
        mean: f64,
        deviation: f64,
    },
    Bernoulli {
        p: f64,
    },
    Binomial {
        p: f64,
        trials: f64,
    },
    Poisson {
        lambda: f64,
    },
    Patterned {
        from: f64,
        to: f64,
        step: f64,
        /// How often each number is written, and then all of them.
        each: u32,
        sequence: u32,
    },
    /// Values in the first column of a range and their probabilities in the
    /// second.
    Discrete {
        input: Input,
    },
}

/// The generator Excel's tool draws from: the C runtime's `rand`.
pub(super) struct Rand(u32);

impl Rand {
    pub(super) fn seeded(seed: u32) -> Self {
        Self(seed)
    }

    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(214_013).wrapping_add(2_531_011);
        (self.0 >> 16) & 0x7fff
    }

    /// From 0 to 1, both of them possible.
    fn share(&mut self) -> f64 {
        f64::from(self.next()) / 32767.
    }

    /// A whole number below `n`, from two draws where one has too few
    /// values.
    pub(super) fn below(&mut self, n: usize) -> usize {
        let draw = u64::from(self.next()) << 15 | u64::from(self.next());
        (draw % n as u64) as usize
    }
}

/// Refuses parameters a distribution cannot have.
fn check(kind: &Distribution) -> Result<(), ToolError> {
    let share = |p: f64| (0. ..=1.).contains(&p);
    match *kind {
        Distribution::Bernoulli { p } if !share(p) => {
            refuse("Bernoulli probability is required and must be a number between 0 .. 1.")
        }
        Distribution::Binomial { p, .. } if !share(p) => {
            refuse("Binomial probability is required and must be a number between 0 .. 1.")
        }
        Distribution::Binomial { trials, .. }
            if !(1. ..=f64::from(crate::MAX_ROWS)).contains(&trials) || trials.fract() != 0. =>
        {
            refuse("Number of trials must be an integer greater than zero.")
        }
        Distribution::Poisson { lambda } if lambda.is_nan() || lambda <= 0. => {
            refuse("Poisson lambda is required and must be a number greater than zero.")
        }
        Distribution::Patterned {
            from,
            to,
            step,
            each,
            sequence,
        } if step.is_nan() || step <= 0. || to < from || each == 0 || sequence == 0 => refuse(
            "A pattern goes from a number up to another in steps greater than zero, each number \
             and the sequence at least once.",
        ),
        _ => Ok(()),
    }
}

pub(super) fn generate(page: &mut Page, asked: &Random) -> Result<(), ToolError> {
    check(&asked.kind)?;
    if asked.variables == 0 {
        return refuse("Number of variables must be an integer greater than zero.");
    }
    if let Distribution::Patterned {
        from,
        to,
        step,
        each,
        sequence,
    } = asked.kind
    {
        return patterned(page, asked.variables, (from, to, step), each, sequence);
    }
    if asked.count == 0 {
        return refuse("Number of random numbers must be an integer greater than zero.");
    }
    page.room(asked.count.into(), asked.variables.into())?;
    let discrete = match asked.kind {
        Distribution::Discrete { input } => discrete(page, input)?,
        _ => Vec::new(),
    };
    let seed = match asked.seed {
        None => asked.chance,
        Some(0.) => asked.chance,
        Some(seed) if (1. ..=32767.).contains(&seed) && seed.fract() == 0. => seed as u32,
        Some(_) => return refuse("Seed must be an integer between 1..32767."),
    };
    let mut rand = Rand::seeded(seed);
    let (cols, of) = (
        asked.variables as usize,
        asked.count as usize * asked.variables as usize,
    );
    for i in 0..of {
        page.step(i, of)?;
        // A number drawn of many others is waited for by itself.
        let go_on = || page.step(i, of);
        let value = draw(&asked.kind, &discrete, &mut rand, &go_on)?;
        page.put((i / cols) as u32, (i % cols) as u32, value);
    }
    Ok(())
}

/// The next number of a distribution. `go_on` is asked with each number
/// drawn for it, and ends the draw with its error.
fn draw(
    kind: &Distribution,
    discrete: &[(f64, f64)],
    rand: &mut Rand,
    go_on: &dyn Fn() -> Result<(), ToolError>,
) -> Result<Stat, ToolError> {
    Ok(Ok(match *kind {
        // From the lesser to the greater, whichever way they are given.
        Distribution::Uniform { from, to } => from.min(to) + (to - from).abs() * rand.share(),
        Distribution::Normal { mean, deviation } => {
            // 0 and 1 have no place on the curve.
            let share = loop {
                let share = rand.share();
                if share > 0. && share < 1. {
                    break share;
                }
            };
            match with("NORM.S.INV", &[share]) {
                Ok(z) => mean + deviation * z,
                Err(e) => return Ok(Err(e)),
            }
        }
        Distribution::Bernoulli { p } => f64::from(u8::from(rand.share() <= p)),
        Distribution::Binomial { p, trials } => {
            let mut count = 0u32;
            for _ in 0..trials as u32 {
                go_on()?;
                count += u32::from(rand.share() <= p);
            }
            f64::from(count)
        }
        Distribution::Poisson { lambda } if lambda >= 12. => {
            rand.share();
            return poisson_by_rejection(lambda, rand, go_on);
        }
        Distribution::Poisson { lambda } => {
            // How many waits fit in the time, after a draw Excel makes and
            // does not use.
            rand.share();
            let (mut count, mut waited) = (0., 0.);
            loop {
                waited -= rand.share().ln();
                if waited > lambda {
                    break count;
                }
                count += 1.;
            }
        }
        Distribution::Discrete { .. } => {
            let share = rand.share();
            let mut so_far = 0.;
            let found = discrete.iter().find(|(_, p)| {
                so_far += p;
                share <= so_far
            });
            found.or(discrete.last()).map_or(0., |(value, _)| *value)
        }
        // Written without drawing.
        Distribution::Patterned { from, .. } => from,
    }))
}

/// A Poisson number where waits would take many draws: from under a
/// Lorentzian curve that lies over the distribution, drawn again until one
/// falls under the distribution itself.
fn poisson_by_rejection(
    lambda: f64,
    rand: &mut Rand,
    go_on: &dyn Fn() -> Result<(), ToolError>,
) -> Result<Stat, ToolError> {
    let log_share = |k: f64| Ok::<f64, CellError>(k * lambda.ln() - with("GAMMALN", &[k + 1.])?);
    let top = match log_share(lambda) {
        Ok(top) => top,
        Err(e) => return Ok(Err(e)),
    };
    loop {
        go_on()?;
        let slope = (std::f64::consts::PI * rand.share()).tan();
        let k = ((2. * lambda).sqrt() * slope + lambda).floor();
        if k < 0. {
            continue;
        }
        let own = match log_share(k) {
            Ok(own) => own,
            Err(e) => return Ok(Err(e)),
        };
        let share = 0.9 * (1. + slope * slope) * (own - top).exp();
        if rand.share() <= share {
            return Ok(Ok(k));
        }
    }
}

/// The values of a discrete distribution and their probabilities.
fn discrete(page: &Page, input: Input) -> Result<Vec<(f64, f64)>, ToolError> {
    let columns = page.variables(input, GroupedBy::Columns, false)?;
    let [values, shares] = &columns[..] else {
        return refuse("The value and probability input range must have two columns.");
    };
    let Some((values, shares)) = values.full().zip(shares.full()) else {
        return refuse(NOT_NUMBERS);
    };
    let pairs: Vec<(f64, f64)> = values.into_iter().zip(shares).collect();
    let total: f64 = pairs.iter().map(|p| p.1).sum();
    if (total - 1.).abs() > 1e-9 || pairs.iter().any(|p| p.1 < 0.) {
        return refuse("Numbers in discrete probability column must have a sum of 1.");
    }
    Ok(pairs)
}

fn patterned(
    page: &mut Page,
    variables: u32,
    (from, to, step): (f64, f64, f64),
    each: u32,
    sequence: u32,
) -> Result<(), ToolError> {
    // The steps that fit, and the end itself where they do not reach it.
    let steps = ((to - from) / step * (1. + 1e-12)).floor();
    let short = from + steps * step < to - step * 1e-9;
    let numbers = steps + 1. + f64::from(u8::from(short));
    let rows = numbers * f64::from(each) * f64::from(sequence);
    // Too many to count, or no number at all, are too many.
    page.room(
        if rows <= 1e9 {
            rows as u64
        } else {
            1_000_000_000
        },
        variables.into(),
    )?;
    let mut row = 0;
    for _ in 0..sequence {
        for i in 0..numbers as u32 {
            let value = (from + f64::from(i) * step).min(to);
            for _ in 0..each {
                for col in 0..variables {
                    page.step(row as usize, rows as usize)?;
                    page.put(row, col, value);
                }
                row += 1;
            }
        }
    }
    Ok(())
}
