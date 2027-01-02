//! Values as people write them on a schematic: `4.7k`, `4k7`, `22n`,
//! `10uF`, `1M`, `100R`, `500k log`.
//!
//! Prefixes are the SI ones and case matters: `m` is milli and `M` is
//! mega. (SPICE reads `M` as milli; the netlist writer converts.) `Meg` is
//! accepted for mega as well, written so, and `u` for `µ`.
//!
//! A space may stand before the prefix and before the unit, as in
//! `10 kΩ`, and nowhere else: `4 7k` is not 47k.

/// What a value measures, which decides the unit it may end in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Ohm,
    Farad,
    Henry,
    Volt,
    Ampere,
    Hertz,
    Second,
    Watt,
}

impl Unit {
    /// What a value of this unit is called in a message.
    pub fn quantity(self) -> &'static str {
        match self {
            Self::Ohm => "resistance",
            Self::Farad => "capacitance",
            Self::Henry => "inductance",
            Self::Volt => "voltage",
            Self::Ampere => "current",
            Self::Hertz => "frequency",
            Self::Second => "time",
            Self::Watt => "power",
        }
    }

    /// Values of this unit, as examples for a message.
    pub fn examples(self) -> &'static str {
        match self {
            Self::Ohm => "4.7k, 470 or 1M",
            Self::Farad => "22n, 4.7u or 100p",
            Self::Henry => "10m, 2.5 or 100u",
            Self::Volt => "9, -15 or 470",
            Self::Ampere => "1m, 0.5 or 10u",
            Self::Hertz => "1k, 440 or 20kHz",
            Self::Second => "20m, 1 or 500us",
            Self::Watt => "0.25, 500m or 5",
        }
    }

    fn suffixes(self) -> &'static [&'static str] {
        match self {
            Self::Ohm => &["Ω", "ohms", "ohm"],
            Self::Farad => &["F"],
            Self::Henry => &["H"],
            Self::Volt => &["V"],
            Self::Ampere => &["A"],
            Self::Hertz => &["Hz"],
            Self::Second => &["s"],
            Self::Watt => &["W"],
        }
    }
}

const PREFIXES: [(&str, f64); 10] = [
    ("Meg", 1e6),
    ("p", 1e-12),
    ("n", 1e-9),
    ("u", 1e-6),
    ("µ", 1e-6),
    ("μ", 1e-6),
    ("m", 1e-3),
    ("k", 1e3),
    ("M", 1e6),
    ("G", 1e9),
];

/// Reads a value in base units, or `None` if it is not one. A value is a
/// number that can be counted with: one too large to hold is none.
pub fn parse_quantity(text: &str, unit: Unit) -> Option<f64> {
    let mut body = text.trim();
    for suffix in unit.suffixes() {
        if let Some(rest) = body.strip_suffix(suffix) {
            body = rest.trim_end();
            break;
        }
    }
    let digits = body
        .char_indices()
        .find(|&(at, c)| !(c.is_ascii_digit() || c == '.' || (at == 0 && (c == '-' || c == '+'))))
        .map_or(body.len(), |(at, _)| at);
    let (number, rest) = body.split_at(digits);
    if !number.bytes().any(|b| b.is_ascii_digit()) {
        return None;
    }
    let whole: f64 = number.parse().ok()?;
    let apart = rest.starts_with(char::is_whitespace);
    let rest = rest.trim_start();
    if rest.is_empty() {
        return Some(whole).filter(|value| value.is_finite());
    }
    // `100R` and `4R7`: an R where the decimal point of ohms is.
    let ohms = (unit == Unit::Ohm).then_some(("R", 1.0));
    let (prefix, scale) = PREFIXES
        .iter()
        .copied()
        .chain(ohms)
        .find(|(prefix, _)| rest.starts_with(prefix))?;
    let tail = &rest[prefix.len()..];
    if tail.is_empty() {
        return Some(whole * scale).filter(|value| value.is_finite());
    }
    // `4k7`: the prefix stands where the decimal point is.
    if apart || number.contains('.') || !tail.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let fraction: f64 = format!("0.{tail}").parse().ok()?;
    let sign = if number.starts_with('-') { -1.0 } else { 1.0 };
    Some(sign * (whole.abs() + fraction) * scale).filter(|value| value.is_finite())
}

/// How a potentiometer's resistance follows its rotation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Taper {
    Linear,
    Logarithmic,
    ReverseLogarithmic,
}

/// Reads a potentiometer's value: a resistance and, optionally, a taper
/// (`lin`, `log` or `revlog`). Without one it is linear. What the value
/// says of how the part is made (`mid=`, `end=`) is [`parse_pot_made`]'s.
pub fn parse_pot(text: &str) -> Option<(f64, Taper)> {
    parse_pot_made(text).map(|pot| (pot.ohms, pot.taper))
}

/// A potentiometer as its value writes it: its track's resistance, its
/// taper, and what of the part itself is known. What is not written is
/// `None`, and whoever makes a netlist of it says what it took instead.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pot {
    pub ohms: f64,
    pub taper: Taper,
    /// `mid=15%`: the share of the track between pin 1 and the wiper at
    /// half its rotation, from 0 to 1.
    pub mid: Option<f64>,
    /// `end=20`: what is left between the wiper and an end of the
    /// track when it is turned all the way there, in ohms.
    pub end: Option<f64>,
}

/// Reads a potentiometer's value with what it says of the part:
/// `100k log mid=15% end=20`. `mid` is from 1 % to 99 %, `end` up to
/// 10 kΩ; each is said at most once, in either order, after the taper.
pub fn parse_pot_made(text: &str) -> Option<Pot> {
    let mut words = text.split_whitespace().peekable();
    let ohms = parse_quantity(words.next()?, Unit::Ohm)?;
    let taper = match words.peek().copied() {
        Some("lin") => Some(Taper::Linear),
        Some("log") => Some(Taper::Logarithmic),
        Some("revlog") => Some(Taper::ReverseLogarithmic),
        _ => None,
    };
    if taper.is_some() {
        words.next();
    }
    let mut pot = Pot {
        ohms,
        taper: taper.unwrap_or(Taper::Linear),
        mid: None,
        end: None,
    };
    for word in words {
        match word.split_once('=')? {
            ("mid", share) if pot.mid.is_none() => {
                let percent: f64 = share.strip_suffix('%').unwrap_or(share).parse().ok()?;
                if !(1.0..=99.0).contains(&percent) {
                    return None;
                }
                pot.mid = Some(percent / 100.0);
            }
            ("end", ohms) if pot.end.is_none() => {
                let ohms = parse_quantity(ohms, Unit::Ohm)?;
                if !(0.0..=1e4).contains(&ohms) {
                    return None;
                }
                pot.end = Some(ohms);
            }
            _ => return None,
        }
    }
    Some(pot)
}

/// Reads a transformer's value: primary and secondary impedance, as in
/// `3.4k:8`.
pub fn parse_ratio(text: &str) -> Option<(f64, f64)> {
    parse_transformer(text).map(|read| (read.primary, read.secondary))
}

/// A transformer as its value writes it: the impedances it is made for,
/// and what of the part itself is known. What is not written is `None`,
/// and whoever makes a netlist of it says what it took in its place.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transformer {
    /// The impedance the primary is made for, and the secondary: their
    /// ratio is the square of the turns'.
    pub primary: f64,
    pub secondary: f64,
    /// The whole primary's inductance.
    pub henries: Option<f64>,
    /// The resistance of the whole primary's winding, `rp=`, and of the
    /// secondary's, `rs=`.
    pub primary_ohms: Option<f64>,
    pub secondary_ohms: Option<f64>,
    /// How much of the flux the two sides share, `k=`, and the halves of
    /// one side about its centre tap, `kh=`: over 0, and 1 at most.
    pub coupling: Option<f64>,
    pub halves_coupling: Option<f64>,
    /// Where its core saturates, `sat=`: the flux the whole primary
    /// links, in volt-seconds, at which the core takes twice the
    /// current the primary's inductance says.
    pub knee: Option<f64>,
}

/// Reads a transformer's value: primary and secondary impedance and then,
/// where they are known and in any order, the primary's inductance, the
/// windings' resistances and the couplings: `3.4k:8`, `3.4k:8 40H`,
/// `3.4k:8 32H rp=90 rs=0.4 k=0.9995 kh=0.9997`, and where its core
/// saturates, `sat=0.8` (volt-seconds). Nothing is written twice.
pub fn parse_transformer(text: &str) -> Option<Transformer> {
    let mut words = text.split_whitespace();
    let (primary, secondary) = words.next()?.split_once(':')?;
    let mut read = Transformer {
        primary: parse_quantity(primary, Unit::Ohm)?,
        secondary: parse_quantity(secondary, Unit::Ohm)?,
        henries: None,
        primary_ohms: None,
        secondary_ohms: None,
        coupling: None,
        halves_coupling: None,
        knee: None,
    };
    let once = |slot: &mut Option<f64>, value: f64| slot.replace(value).is_none().then_some(());
    for word in words {
        match word.split_once('=') {
            None => {
                let henries = parse_quantity(word, Unit::Henry).filter(|henries| *henries > 0.0)?;
                once(&mut read.henries, henries)?;
            }
            Some((key @ ("rp" | "rs"), ohms)) => {
                let ohms = parse_quantity(ohms, Unit::Ohm).filter(|ohms| *ohms >= 0.0)?;
                let slot = if key == "rp" {
                    &mut read.primary_ohms
                } else {
                    &mut read.secondary_ohms
                };
                once(slot, ohms)?;
            }
            Some((key @ ("k" | "kh"), share)) => {
                let share: f64 = share.parse().ok()?;
                (share > 0.0 && share <= 1.0).then_some(())?;
                let slot = if key == "k" {
                    &mut read.coupling
                } else {
                    &mut read.halves_coupling
                };
                once(slot, share)?;
            }
            Some(("sat", flux)) => {
                // Volt-seconds: `0.8`, `800m`, `0.8Vs`.
                let flux = parse_quantity(flux.trim_end_matches("Vs"), Unit::Volt)
                    .filter(|flux| *flux > 0.0)?;
                once(&mut read.knee, flux)?;
            }
            Some(_) => return None,
        }
    }
    Some(read)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Option<f64>, b: f64) -> bool {
        a.is_some_and(|a| (a - b).abs() <= b.abs() * 1e-12)
    }

    #[test]
    fn a_potentiometers_value_may_say_how_the_part_is_made() {
        assert_eq!(parse_pot("100k log"), Some((100e3, Taper::Logarithmic)));
        assert_eq!(
            parse_pot_made("100k log"),
            Some(Pot {
                ohms: 100e3,
                taper: Taper::Logarithmic,
                mid: None,
                end: None
            })
        );
        let made = parse_pot_made("100k log mid=15% end=20").unwrap();
        assert!(close(made.mid, 0.15) && close(made.end, 20.0));
        // In either order, without a taper, and the resistance and the
        // taper are read the same by whoever wants only those.
        let made = parse_pot_made("10k end=1k5 mid=50").unwrap();
        assert_eq!(made.taper, Taper::Linear);
        assert!(close(made.mid, 0.5) && close(made.end, 1500.0));
        assert_eq!(
            parse_pot("1M revlog mid=85%"),
            Some((1e6, Taper::ReverseLogarithmic))
        );
        for wrong in [
            "100k log mid=0%",
            "100k log mid=100%",
            "100k log mid=15% mid=20%",
            "100k mid=15% log",
            "100k log end=20k",
            "100k log end=-1",
            "100k log middle=15%",
            "100k log 15%",
            "100k log mid=",
        ] {
            assert_eq!(parse_pot_made(wrong), None, "{wrong}");
            assert_eq!(parse_pot(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn values_read_as_they_are_written_on_a_schematic() {
        let ohm = |text| parse_quantity(text, Unit::Ohm);
        assert!(close(ohm("4.7k"), 4700.0));
        assert!(close(ohm("4k7"), 4700.0));
        assert!(close(ohm("470"), 470.0));
        assert!(close(ohm("100R"), 100.0));
        assert!(close(ohm("4R7"), 4.7));
        assert!(close(ohm("1M"), 1e6));
        assert!(close(ohm("1Meg"), 1e6));
        assert!(close(ohm("2M2"), 2.2e6));
        assert!(close(ohm("0.22"), 0.22));
        assert!(close(ohm("10 kΩ"), 1e4));
        assert!(close(ohm("5m"), 5e-3));
        let farad = |text| parse_quantity(text, Unit::Farad);
        assert!(close(farad("22n"), 22e-9));
        assert!(close(farad("22nF"), 22e-9));
        assert!(close(farad("4µ7"), 4.7e-6));
        assert!(close(farad("10uF"), 1e-5));
        assert!(close(farad("51p"), 51e-12));
        assert!(close(parse_quantity("2.5H", Unit::Henry), 2.5));
        assert!(close(parse_quantity("-46V", Unit::Volt), -46.0));
        assert!(close(parse_quantity("-4k7", Unit::Volt), -4700.0));
        assert!(close(parse_quantity("1mA", Unit::Ampere), 1e-3));
    }

    #[test]
    fn what_is_not_a_value_is_not_read_as_one() {
        for text in [
            "", "k", "47x", "4.7.k", "4.5k7", "4k7k", "ten", "22nH", "1e3", "--1", ".",
        ] {
            assert_eq!(parse_quantity(text, Unit::Farad), None, "{text}");
        }
        // An R is ohms only.
        assert_eq!(parse_quantity("4R7", Unit::Farad), None);
        // A space stands before the prefix or the unit, not in the number.
        let ohm = |text| parse_quantity(text, Unit::Ohm);
        assert!(close(ohm(" 10 k Ω "), 1e4));
        assert!(close(ohm("10 ohm"), 10.0));
        for text in ["4 7k", "4k 7", "4 k7", "- 4k", "1 0", "4. 7k"] {
            assert_eq!(ohm(text), None, "{text}");
        }
        // Case matters: mega is `M` or `Meg`.
        for text in ["1meg", "1MEG", "1K", "1Mega"] {
            assert_eq!(ohm(text), None, "{text}");
        }
        // More than a number holds is not a value.
        assert_eq!(parse_quantity(&"9".repeat(400), Unit::Ohm), None);
        let large = format!("{}G", "9".repeat(305));
        assert_eq!(parse_quantity(&large, Unit::Ohm), None);
    }

    #[test]
    fn potentiometers_and_transformers() {
        assert_eq!(parse_pot("500k log"), Some((5e5, Taper::Logarithmic)));
        assert_eq!(parse_pot("10k"), Some((1e4, Taper::Linear)));
        assert_eq!(
            parse_pot("1M revlog"),
            Some((1e6, Taper::ReverseLogarithmic))
        );
        assert_eq!(parse_pot("1M audio"), None);
        assert_eq!(parse_pot("1M log log"), None);
        assert_eq!(parse_ratio("3.4k:8"), Some((3400.0, 8.0)));
        assert_eq!(parse_ratio("3.4k"), None);
        let read = |text: &str| {
            parse_transformer(text).map(|read| (read.primary, read.secondary, read.henries))
        };
        assert_eq!(read("3.4k:8"), Some((3400.0, 8.0, None)));
        // What is known of the part itself, in any order, each once.
        let whole = parse_transformer("10k:600 rs=45 12H k=0.998 rp=820 kh=1").unwrap();
        assert_eq!(
            (whole.henries, whole.primary_ohms, whole.secondary_ohms),
            (Some(12.0), Some(820.0), Some(45.0))
        );
        assert_eq!(
            (whole.coupling, whole.halves_coupling),
            (Some(0.998), Some(1.0))
        );
        assert_eq!(
            parse_transformer("3.4k:8 rp=0").unwrap().primary_ohms,
            Some(0.0)
        );
        for refused in [
            "3.4k:8 40H 32H",
            "3.4k:8 rp=90 rp=80",
            "3.4k:8 k=0",
            "3.4k:8 k=1.2",
            "3.4k:8 kh=nearly",
            "3.4k:8 rs=-1",
            "3.4k:8 q=3",
        ] {
            assert_eq!(parse_transformer(refused), None, "{refused}");
        }
        assert_eq!(read("3.4k:8 40H"), Some((3400.0, 8.0, Some(40.0))));
        assert_eq!(read("10k:10k 2.5"), Some((1e4, 1e4, Some(2.5))));
        assert_eq!(parse_transformer("3.4k:8 40H more"), None);
        assert_eq!(parse_transformer("3.4k:8 0H"), None);
    }
}
