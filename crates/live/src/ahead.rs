//! How far ahead of the sound output a model is worked out.
//!
//! A model that takes most of a block's time to make a block cannot be
//! played from the audio callback: one block that takes longer than it
//! lasts is a gap, and a sound output wants its samples before the
//! block is over, not at its end. So whoever plays a model makes its
//! sound on a thread of its own and hands it to the output through a
//! line of samples; what is heard is that much later, and no block that
//! came late is heard as long as the line did not run dry.
//!
//! How long the line is follows from what the blocks were measured to
//! take ([`Pace`]): the more a block's time varies and the nearer its
//! mean is to what it lasts, the longer. Nothing here plays anything or
//! keeps time; it is told how long each block took.

/// The longest the line is made, in seconds. A model that runs dry
/// behind this much does not keep up.
pub const DEEPEST: f64 = 2.0;

/// How many windows one after the other say the same before a model
/// that was keeping up is taken to be slower than the sound, or one that
/// was not to be keeping up: a second in which the computer did
/// something else as well is not the model.
pub const STEADY: u32 = 3;

/// The share of what a block lasts that its blocks take at the most,
/// for a model to be taken to keep up again.
pub const KEEPS: f64 = 0.95;

/// How many seconds a model that was measured not to keep up is left
/// before it is measured again, where nothing of it is being made: a
/// signal's round that is whole is played without the model, and what
/// its blocks take now is only known by making some that nobody hears.
///
/// The first second of blocks after such a wait is made and not
/// counted ([`Pace::window`] of them): the thread that makes them has
/// done nothing for eight seconds and the copy of the model is new,
/// and blocks then take longer than the ones after them, by what the
/// computer does and not by the model. Counted, that second alone
/// would send a model back to wait each time it was tried.
pub const AGAIN: f64 = 8.0;

/// How many of the last windows the longest block is remembered over.
const REMEMBERED: usize = 8;

/// How many seconds of what is made should wait between a model and the
/// sound output, for blocks that last `lasts` seconds and were measured
/// to take `mean` on average, with the variance `spread` and `longest`
/// the longest.
///
/// One block, since what is made comes a block at a time; what the
/// longest block took over what it lasts, since that much was once
/// missing; and what a walk of such blocks falls behind at the most
/// before it has caught up, three times its variance over what a block
/// leaves spare (the mean of the deepest a walk with that drift goes is
/// half that: six times is taken). A mean that leaves nothing spare has
/// no such length: [`DEEPEST`].
pub fn depth(lasts: f64, mean: f64, spread: f64, longest: f64) -> f64 {
    let spare = lasts - mean;
    if spare.is_nan() || spare <= 0.0 {
        return DEEPEST;
    }
    (lasts + (longest - lasts).max(0.0) + 3.0 * spread.max(0.0) / spare).min(DEEPEST)
}

/// What blocks take, a second or so at a time.
#[derive(Debug, Clone)]
pub struct Pace {
    /// How long a block lasts, in seconds.
    lasts: f64,
    /// How many blocks a window is.
    window: u32,
    sum: f64,
    squares: f64,
    worst: f64,
    count: u32,
    /// The last whole window's mean and variance, and the longest block
    /// of each of the last few.
    mean: f64,
    spread: f64,
    longest: [f64; REMEMBERED],
    means: [f64; REMEMBERED],
    windows: usize,
    /// The least the line is, in seconds: twice what it was each time it
    /// ran dry.
    least: f64,
    /// How many windows one after the other took longer than they
    /// lasted, and how many left [`KEEPS`] spare.
    over: u32,
    under: u32,
}

impl Pace {
    /// For blocks that last so long, with what one was measured to take
    /// before any was played, where that is known.
    pub fn new(lasts: f64, before: Option<f64>) -> Self {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let window = (1.0 / lasts.max(1e-6)).ceil().clamp(1.0, 1e6) as u32;
        Self {
            lasts,
            window,
            sum: 0.0,
            squares: 0.0,
            worst: 0.0,
            count: 0,
            mean: before.filter(|took| took.is_finite()).unwrap_or(0.0),
            spread: 0.0,
            longest: [0.0; REMEMBERED],
            means: [0.0; REMEMBERED],
            windows: 0,
            least: 0.0,
            over: 0,
            under: 0,
        }
    }

    /// A block took so many seconds. Says whether that ended a window:
    /// what is known of the pace is then new.
    pub fn took(&mut self, seconds: f64) -> bool {
        self.sum += seconds;
        self.squares += seconds * seconds;
        self.worst = self.worst.max(seconds);
        self.count += 1;
        // A window is a second's blocks, or as many as were made in two
        // seconds where they take longer than they last.
        if self.count < self.window && self.sum < 2.0 {
            return false;
        }
        let count = f64::from(self.count);
        self.mean = self.sum / count;
        self.spread = (self.squares / count - self.mean * self.mean).max(0.0);
        self.longest[self.windows % REMEMBERED] = self.worst;
        self.means[self.windows % REMEMBERED] = self.mean;
        self.windows += 1;
        if self.mean >= self.lasts {
            self.over += 1;
            self.under = 0;
        } else {
            self.over = 0;
            self.under = if self.mean < KEEPS * self.lasts {
                self.under + 1
            } else {
                0
            };
        }
        self.sum = 0.0;
        self.squares = 0.0;
        self.worst = 0.0;
        self.count = 0;
        true
    }

    /// How many blocks a window is: a second of them.
    pub fn window(&self) -> u32 {
        self.window
    }

    /// Whether a whole window of blocks was measured: until then the
    /// pace is what one took before any was played, if that is known.
    pub fn measured(&self) -> bool {
        self.windows > 0
    }

    /// The share of what a block lasts that one takes, on average: over
    /// 1, the model is slower than the sound.
    pub fn share(&self) -> f64 {
        self.mean / self.lasts
    }

    /// Whether the model is slower than the sound: by what a block
    /// took before any was played, by the first window of blocks, and
    /// after that only by [`STEADY`] windows one after the other. What
    /// the line holds is what the windows between are played from.
    ///
    /// The first of these are of a model that is still settling and of
    /// a computer that has only begun on it, and may be wrong: a model
    /// taken to be slower by them is played round at once, which is
    /// late and is the model's own sound, and is measured again while
    /// its round plays ([`Pace::spare`], [`AGAIN`]). Waiting three
    /// windows to know would be sound that starts, stops and starts
    /// again for a model that is slower.
    pub fn slow(&self) -> bool {
        if self.windows <= 1 {
            self.mean >= self.lasts
        } else {
            self.over >= STEADY
        }
    }

    /// The least and the most a window of blocks took of what it
    /// lasts, over the last few windows: what a block takes follows
    /// the signal, since the devices' equations take more solving
    /// where it is loud, and a model may keep up in one second of it
    /// and not in the next. Nothing until a window was measured.
    pub fn swing(&self) -> Option<(f64, f64)> {
        let known = &self.means[..self.windows.min(REMEMBERED)];
        let least = known.iter().copied().fold(f64::INFINITY, f64::min);
        let most = known.iter().copied().fold(0.0, f64::max);
        (!known.is_empty()).then(|| (least / self.lasts, most / self.lasts))
    }

    /// Whether the last window of blocks left [`KEEPS`] spare.
    pub fn spare(&self) -> bool {
        self.under > 0
    }

    /// Whether a model that was slower than the sound keeps up now: its
    /// blocks left [`KEEPS`] spare for [`STEADY`] windows one after the
    /// other.
    pub fn keeps(&self) -> bool {
        self.under >= STEADY
    }

    /// The mean of what a block took, in seconds.
    pub fn mean(&self) -> f64 {
        self.mean
    }

    /// How many seconds a stretch of blocks may fall behind what their
    /// mean says: two blocks, twice what the longest took over the
    /// mean, and three times what a window of them strays.
    pub fn behind(&self) -> f64 {
        let longest = self.longest.iter().copied().fold(0.0, f64::max);
        2.0 * self.lasts
            + 2.0 * (longest - self.mean).max(0.0)
            + 3.0 * (self.spread * f64::from(self.window)).sqrt()
    }

    /// The line ran dry: it is made twice as long as it was, and no
    /// shorter after.
    pub fn dry(&mut self) {
        self.least = (2.0 * self.depth()).min(DEEPEST);
    }

    /// Whether the line is as long as it is made and no longer can be.
    pub fn deepest(&self) -> bool {
        self.depth() >= DEEPEST
    }

    /// How many seconds should wait between the model and the output.
    pub fn depth(&self) -> f64 {
        let longest = self.longest.iter().copied().fold(0.0, f64::max);
        depth(self.lasts, self.mean, self.spread, longest).max(self.least)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LASTS: f64 = 128.0 / 48_000.0;

    #[test]
    fn one_slow_second_is_not_a_slow_model_and_one_fast_second_not_a_fast_one() {
        let window = |pace: &mut Pace, share: f64| while !pace.took(share * LASTS) {};
        // Just under what a block lasts before sound and after: not
        // slow. A second of something else on the computer, and two:
        // still not. Three, and it is.
        let mut pace = Pace::new(LASTS, Some(0.97 * LASTS));
        assert!(!pace.slow());
        window(&mut pace, 0.97);
        window(&mut pace, 0.97);
        assert!(!pace.slow() && !pace.keeps());
        window(&mut pace, 1.2);
        window(&mut pace, 1.2);
        assert!(!pace.slow());
        window(&mut pace, 0.97);
        window(&mut pace, 1.2);
        window(&mut pace, 1.2);
        assert!(!pace.slow());
        window(&mut pace, 1.2);
        assert!(pace.slow());
        // And it keeps up again only after three that leave a twentieth
        // spare, not one, and not three that leave less.
        window(&mut pace, 0.5);
        window(&mut pace, 0.5);
        assert!(!pace.keeps());
        window(&mut pace, 0.97);
        window(&mut pace, 0.97);
        window(&mut pace, 0.97);
        assert!(!pace.keeps() && !pace.slow());
        window(&mut pace, 0.9);
        window(&mut pace, 0.9);
        window(&mut pace, 0.9);
        assert!(pace.keeps());

        // What the last windows took, the least and the most.
        let (least, most) = pace.swing().unwrap();
        assert!((least - 0.5).abs() < 1e-9 && (most - 0.97).abs() < 1e-9);
        assert_eq!(Pace::new(LASTS, Some(LASTS)).swing(), None);

        // A model that is slower from the start is so at once: before
        // any sound, and by its first second.
        assert!(Pace::new(LASTS, Some(1.004 * LASTS)).slow());
        let mut unknown = Pace::new(LASTS, None);
        assert!(!unknown.slow());
        window(&mut unknown, 1.5);
        assert!(unknown.slow());
        // One that is slow while it settles is taken to be slower at
        // first, and to keep up again by three windows that leave time
        // spare.
        let mut settles = Pace::new(LASTS, Some(1.5 * LASTS));
        assert!(settles.slow());
        window(&mut settles, 1.5);
        assert!(settles.slow() && !settles.spare());
        window(&mut settles, 0.9);
        assert!(settles.spare() && !settles.keeps());
        window(&mut settles, 0.9);
        window(&mut settles, 0.9);
        assert!(!settles.slow() && settles.keeps());
    }

    #[test]
    fn a_steady_model_waits_a_block_and_an_uneven_one_longer() {
        // Every block a tenth of what it lasts: one block waits.
        let mut pace = Pace::new(LASTS, None);
        while !pace.took(0.1 * LASTS) {}
        assert!((pace.depth() - LASTS).abs() < 1e-9, "{}", pace.depth());
        assert!((pace.share() - 0.1).abs() < 1e-9);

        // Nine in ten of what it lasts, and every tenth block twice
        // that: what the long ones took over, and what they add up to
        // before the short ones have made it good.
        let mut uneven = Pace::new(LASTS, None);
        let mut n = 0;
        loop {
            n += 1;
            let took = if n % 10 == 0 { 1.6 } else { 0.8 } * LASTS;
            if uneven.took(took) {
                break;
            }
        }
        let mean = 0.88 * LASTS;
        let spread = (0.9 * 0.64 + 0.1 * 2.56) * LASTS * LASTS - mean * mean;
        let wanted = LASTS + 0.6 * LASTS + 3.0 * spread / (LASTS - mean);
        // A window is not a whole number of tens.
        assert!(
            (uneven.depth() - wanted).abs() < 0.02 * wanted,
            "{} and {wanted}",
            uneven.depth()
        );
        assert!(uneven.depth() > 2.0 * pace.depth());
    }

    #[test]
    fn a_line_that_ran_dry_is_twice_as_long_and_a_slow_model_has_none() {
        let mut pace = Pace::new(LASTS, None);
        while !pace.took(0.5 * LASTS) {}
        let before = pace.depth();
        pace.dry();
        assert!((pace.depth() - 2.0 * before).abs() < 1e-12);
        pace.dry();
        assert!((pace.depth() - 4.0 * before).abs() < 1e-12);
        for _ in 0..20 {
            pace.dry();
        }
        assert!(pace.deepest());

        // A block that takes longer than it lasts: no line is long
        // enough, and the share says so, from the measure before sound
        // and then from the blocks.
        let mut slow = Pace::new(LASTS, Some(1.4 * LASTS));
        assert!(slow.share() > 1.0 && slow.deepest());
        while !slow.took(1.3 * LASTS) {}
        assert!((slow.share() - 1.3).abs() < 1e-9 && slow.deepest());
    }
}
