//! A signal's round worked out ahead of what is heard of it, for a
//! model that is slower than the sound.
//!
//! Such a model cannot be played as it is made. Where a signal goes
//! round through it, what it makes is kept, a round long, and what is
//! heard is read from there, behind where it is made. A model slower
//! than the sound loses ground to what is heard all the time, so what
//! is heard has to start far enough behind: by the round times what the
//! model is over the sound, and a little.
//!
//! A knob turned is heard when what is heard comes to where the model
//! is making. That can be a whole round away. So states of the model
//! are kept along the round as it is made, and when a knob turns the
//! model is put back to the state it had a little ahead of what is
//! heard, the knob is turned there, and it goes on from there. What is
//! heard gets to that place having played what the same run made before
//! it: from there on it is, sample for sample, what the model gives
//! when it runs on without a break and the knob is turned at that
//! place. Nothing is approximated and no step of the model is left out;
//! only where the knob is turned is chosen.
//!
//! There are two sides, each a round long. What is heard is on one; a
//! model put back makes on the other, which is first made a copy of the
//! one that is heard, and what is heard goes over at the place it began
//! once enough of it is made. Where what is heard does overtake what is
//! made, it is on what was there before, which is the knobs as they
//! were; the step between the two is taken out over [`FADE`] samples.
//!
//! [`Plan`] is whoever makes: it says what to make next and what to
//! tell the output. [`Heard`] is the output's: it reads. Neither plays
//! anything or keeps time, and both the native engine and the page use
//! them as they are.

use std::sync::Arc;

use crate::runtime::Runtime;

/// No side of a round.
pub const NONE: usize = 2;

/// Over how many samples a step in what is heard is taken out.
pub const FADE: usize = 256;

/// The most states of a model that are kept along one side of a round,
/// and the bytes they may take together.
pub const KEPT: usize = 512;
const ROOM: usize = 32 << 20;

/// What is made before it is heard, over what the model's pace says is
/// needed: the pace is a mean, and it is not the same from one second
/// to the next.
const SPARE: f64 = 1.25;

/// How many times a place that what is heard passed before enough was
/// made is chosen again, before the next time round is waited for.
const AGAIN: u32 = 2;

/// How far it is from one place in a round on to another.
fn on(length: usize, from: usize, to: usize) -> usize {
    (to + length - from) % length
}

/// A state the model had, where in the round it had it, and what the
/// one who makes wanted kept with it.
#[derive(Debug, Clone)]
struct Kept {
    at: usize,
    state: Arc<Runtime>,
    level: f64,
}

/// What the one who makes waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Waits {
    /// Nothing: what is heard is on the side that is made.
    Nothing,
    /// Enough of the side that is made, which is not heard yet.
    Enough,
    /// The output, which was told to go over to it.
    Over,
    /// The output's answer: it was told not to go over after all.
    Answer,
}

/// Where the output is to go over to another side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct To {
    pub side: usize,
    /// The place in the round at which it goes over.
    pub from: usize,
    /// What is there is not of the run that made what is heard before
    /// it: the step between them is taken out.
    pub soft: bool,
}

/// Something asked of the output: to go over, or not to. Each has a
/// number, and the output says the last it has taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ask {
    pub serial: u32,
    pub to: Option<To>,
}

/// What is to be done next, in this order.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Step {
    /// One side is made a copy of the other.
    pub copy: Option<(usize, usize)>,
    /// The output is asked.
    pub ask: Option<Ask>,
    /// The model was put back to a state it had, or is another: what
    /// it makes next is of this place in the round.
    pub moved: Option<usize>,
    /// What was kept with the state it was put back to.
    pub level: Option<f64>,
    /// The knobs as they are now go to the model.
    pub knobs: bool,
    /// A block is made, for this side at this place.
    pub make: Option<(usize, usize)>,
}

/// What is said of a round.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Says {
    /// Whether anything of it is heard.
    pub sounding: bool,
    /// How many samples it is until what is heard is the knobs as they
    /// are, where it is not.
    pub togo: Option<usize>,
    /// How many samples after a knob is turned it would be heard.
    pub delay: usize,
}

/// How much is to be made before what is heard may be on it, and how
/// many samples are heard meanwhile.
#[derive(Debug, Clone, Copy)]
struct Need {
    wrote: usize,
    played: usize,
}

/// What whoever makes a round does next.
#[derive(Debug, Clone)]
pub struct Plan {
    length: usize,
    /// How far apart states are kept.
    every: usize,
    kept: [Vec<Kept>; 2],
    /// The side that is made, where its next sample goes, where what
    /// is made on it began and how many samples that is, a round at the
    /// most.
    side: usize,
    head: usize,
    from: usize,
    wrote: usize,
    /// How many samples were made with the knobs as they are, two
    /// rounds at the most; and how many since a state was kept.
    since: usize,
    last: usize,
    /// How many samples were made at a time, last.
    block: usize,
    waits: Waits,
    serial: u32,
    /// A knob turned, or the model is another, and nothing is made of
    /// that yet.
    turned: bool,
    another: bool,
    /// Whether what is made is of another model than what is heard.
    soft: bool,
    tries: u32,
    /// What the output said last: the side it is on, where, the last
    /// it was asked that it has taken.
    on: usize,
    at: usize,
    seen: u32,
}

impl Plan {
    /// For a round of so many samples whose next is at `at`, and a
    /// model whose state takes about so many bytes.
    pub fn new(length: usize, at: usize, weighs: usize) -> Self {
        let length = length.max(1);
        let count = (ROOM / weighs.max(1)).clamp(8, KEPT);
        Self {
            length,
            every: length.div_ceil(count).max(1),
            kept: [Vec::new(), Vec::new()],
            side: 0,
            head: at % length,
            from: at % length,
            wrote: 0,
            since: 0,
            last: 0,
            block: 0,
            waits: Waits::Enough,
            serial: 0,
            turned: false,
            another: false,
            soft: false,
            tries: 0,
            on: NONE,
            at: 0,
            seen: 0,
        }
    }

    pub fn length(&self) -> usize {
        self.length
    }

    /// How many states are kept, on both sides.
    pub fn kept(&self) -> usize {
        self.kept[0].len() + self.kept[1].len()
    }

    /// What the output says: the side it is on, where in the round its
    /// next sample is, and the last it was asked that it has taken.
    pub fn heard(&mut self, side: usize, at: usize, seen: u32) {
        self.on = side;
        self.at = at % self.length;
        self.seen = seen;
    }

    /// A knob turned.
    pub fn turned(&mut self) {
        self.turned = true;
    }

    /// The model is another: no state that is kept is of it.
    pub fn another(&mut self) {
        self.another = true;
        self.kept[0].clear();
        self.kept[1].clear();
    }

    fn need(&self, share: f64, slack: usize) -> Need {
        #[allow(
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss
        )]
        {
            let over = (1.0 - 1.0 / share).max(0.0);
            let wrote = ((SPARE * over * self.length as f64).ceil() as usize + slack.max(1))
                .min(self.length);
            Need {
                wrote,
                played: (wrote as f64 * share).ceil() as usize,
            }
        }
    }

    /// How far what is heard is behind what is made, of what one run
    /// made without a break: nothing where it is not on that.
    fn lead(&self) -> usize {
        if self.wrote >= self.length {
            match on(self.length, self.at, self.head) {
                0 => self.length,
                to => to,
            }
        } else {
            self.wrote
                .saturating_sub(on(self.length, self.from, self.at))
        }
    }

    /// What is to be done next. `share` is what a block takes of what
    /// it lasts, `slack` how many samples a stretch of blocks may fall
    /// behind what that says, and `late` how many samples what the
    /// output said may be behind where it is, and what it is asked on
    /// its way. The model is put back here where it is to be.
    pub fn next(&mut self, share: f64, slack: usize, late: usize, runtime: &mut Runtime) -> Step {
        let mut step = Step::default();
        let share = if share.is_finite() && share > 0.0 {
            share
        } else {
            1.0
        };
        match self.waits {
            Waits::Answer if self.seen == self.serial => {
                self.waits = if self.on == self.side {
                    Waits::Nothing
                } else {
                    Waits::Enough
                };
            }
            Waits::Over if self.on == self.side => self.waits = Waits::Nothing,
            _ => {}
        }
        if self.turned || self.another {
            match self.waits {
                // Until the output has said which side it is on.
                Waits::Answer => return step,
                Waits::Over => {
                    self.serial = self.serial.wrapping_add(1);
                    step.ask = Some(Ask {
                        serial: self.serial,
                        to: None,
                    });
                    self.waits = Waits::Answer;
                    return step;
                }
                // Nothing is heard yet: what is made begins here anew.
                Waits::Enough if self.on == NONE => {
                    self.from = self.head;
                    self.wrote = 0;
                    self.since = 0;
                    step.knobs = true;
                }
                Waits::Enough => self.back(self.on, share, slack, late, runtime, &mut step),
                Waits::Nothing => {
                    let lead = self.lead();
                    let need = self.need(share, slack).played;
                    // Near enough behind what is made, and far enough
                    // for a round of it: the knob is turned where the
                    // model is.
                    if !self.another && lead >= need && lead <= need + slack + late + 2 * self.every
                    {
                        step.knobs = true;
                        self.since = 0;
                    } else {
                        self.back(self.side, share, slack, late, runtime, &mut step);
                    }
                }
            }
            self.turned = false;
            self.another = false;
            self.tries = 0;
        }
        // As much of a side as can be made without running over where
        // it began: as many samples as are made at a time may be left.
        let full = self.wrote + self.block > self.length;
        if self.waits == Waits::Enough && (full || self.wrote >= self.need(share, slack).wrote) {
            let waits = match on(self.length, self.at, self.from) {
                // Too near for the output to be told in time: the next
                // time round.
                to if to < late.max(1) => to + self.length,
                to => to,
            };
            let again =
                self.need(share, slack).played + ((slack + late) << (self.tries + 1)) + self.every;
            if self.on != NONE && !self.soft && !full && self.tries < AGAIN && waits > again {
                // What is heard passed the place before enough was
                // made: another place, further ahead of it.
                self.tries += 1;
                self.back(self.on, share, slack, late, runtime, &mut step);
            } else {
                self.serial = self.serial.wrapping_add(1);
                step.ask = Some(Ask {
                    serial: self.serial,
                    to: Some(To {
                        side: self.side,
                        from: self.from,
                        soft: self.soft,
                    }),
                });
                self.waits = Waits::Over;
            }
        }
        // The second round with the same knobs began where the first
        // ended, as a signal does that goes round without end: it is
        // the one that is kept, and nothing more is made.
        // A side that is full and not heard yet is left as it is until
        // it is heard: made further, the second round would be where
        // the first is to be heard, and what is heard from the place
        // the model was put back to would not be what it gave from
        // there.
        // And on the side that is heard, nothing is made that reaches
        // the place that was last said to be heard, from behind it: a
        // model that makes faster than it is heard would come round to
        // there, with the round after in front of what is heard of
        // this one. What is heard only goes on, so that what is made
        // behind where it was is behind where it is.
        let reaches = self.on == self.side && on(self.length, self.head, self.at) < self.block;
        if self.since < 2 * self.length && !(full && self.waits != Waits::Nothing) && !reaches {
            step.make = Some((self.side, self.head));
        }
        step
    }

    /// Puts the model back to a state it had ahead of what is heard on
    /// `heard`, to make the other side from there.
    fn back(
        &mut self,
        heard: usize,
        share: f64,
        slack: usize,
        late: usize,
        runtime: &mut Runtime,
        step: &mut Step,
    ) {
        let other = 1 - heard;
        let least = (self.need(share, slack).played + ((slack + late) << self.tries)) % self.length;
        let from = if self.another {
            (self.at + least) % self.length
        } else {
            // The nearest that is far enough, or the farthest there is.
            let ahead = |kept: &&Kept| on(self.length, self.at, kept.at);
            let found = self.kept[heard]
                .iter()
                .filter(|kept| ahead(kept) >= least)
                .min_by_key(ahead)
                .or_else(|| self.kept[heard].iter().max_by_key(ahead));
            let Some(found) = found else {
                // No state is kept: the knob is turned where the model
                // is.
                step.knobs = true;
                self.since = 0;
                return;
            };
            runtime.clone_from(&found.state);
            step.level = Some(found.level);
            found.at
        };
        if self.another {
            self.kept[other].clear();
        } else {
            self.kept[other] = self.kept[heard].clone();
        }
        step.copy = Some((heard, other));
        step.moved = Some(from);
        step.knobs = true;
        self.soft = self.another;
        self.side = other;
        self.head = from;
        self.from = from;
        self.wrote = 0;
        self.since = 0;
        self.last = 0;
        self.waits = Waits::Enough;
    }

    /// So many samples were made where [`Plan::next`] said, and the
    /// model is as they left it; `level` is kept with its state. Says
    /// where the side's next sample goes, for the output to know where
    /// what one run made ends, or [`usize::MAX`] where the round is
    /// whole and nothing more is made of it.
    pub fn made(&mut self, frames: usize, runtime: &Runtime, level: f64) -> usize {
        let (length, head) = (self.length, self.head);
        // The states that were kept where this was written are not of
        // what is there now.
        self.kept[self.side].retain(|kept| {
            let to = on(length, head, kept.at);
            frames < length && (to == 0 || to > frames)
        });
        self.head = (head + frames) % length;
        self.wrote = (self.wrote + frames).min(length);
        self.since = (self.since + frames).min(2 * length);
        self.last += frames;
        self.block = frames;
        if self.last >= self.every {
            self.last = 0;
            let at = self.head;
            self.kept[self.side].retain(|kept| kept.at != at);
            self.kept[self.side].push(Kept {
                at,
                state: Arc::new(runtime.clone()),
                level,
            });
        }
        if self.since >= 2 * length {
            usize::MAX
        } else {
            self.head
        }
    }

    /// Whether the round is whole with the knobs as they are: nothing
    /// more is made of it until a knob is turned or the model is
    /// another.
    pub fn whole(&self) -> bool {
        self.since >= 2 * self.length && !self.turned && !self.another
    }

    /// What is to be said of it, with the pace as [`Plan::next`] takes
    /// it.
    pub fn says(&self, share: f64, slack: usize, late: usize) -> Says {
        let share = if share.is_finite() && share > 0.0 {
            share
        } else {
            1.0
        };
        let need = self.need(share, slack);
        let back = need.played + slack + late + self.every / 2;
        let lead = self.lead();
        let live = self.waits == Waits::Nothing && !self.turned && !self.another;
        let delay =
            if live && lead >= need.played && lead <= need.played + slack + late + 2 * self.every {
                lead
            } else {
                back
            };
        let togo = if live {
            let behind = match on(self.length, self.at, self.head) {
                0 => self.length,
                to => to,
            };
            (behind > self.since).then(|| behind - self.since)
        } else if self.waits == Waits::Nothing {
            Some(back)
        } else {
            #[allow(
                clippy::cast_precision_loss,
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss
            )]
            let making = (need.wrote.saturating_sub(self.wrote) as f64 * share).ceil() as usize;
            let to = if self.on == NONE {
                0
            } else {
                on(self.length, self.at, self.from)
            };
            // What is heard comes by the place once a round.
            Some(if making > to {
                to + (making - to).div_ceil(self.length) * self.length
            } else {
                to
            })
        };
        Says {
            sounding: self.on != NONE,
            togo,
            delay,
        }
    }
}

/// What the output plays of a round: it reads the side it is on, a
/// sample after another, and goes over to the other where it was asked
/// to.
#[derive(Debug, Clone)]
pub struct Heard {
    length: usize,
    side: usize,
    at: usize,
    next: Option<To>,
    seen: u32,
    /// Where what one run made of each side ends, where that is known.
    ends: [usize; 2],
    /// What was made landed where it was reading: the next sample is
    /// not of what the last was. And it landed up to where it is
    /// reading: the next is of what the last was, as it was heard.
    landed: bool,
    passed: bool,
    /// The last two samples it gave, and the step that is being taken
    /// out.
    last: f32,
    before: f32,
    step: f32,
    fade: usize,
    steps: u64,
}

impl Heard {
    pub fn new(length: usize) -> Self {
        Self {
            length: length.max(1),
            side: NONE,
            at: 0,
            next: None,
            seen: 0,
            ends: [usize::MAX; 2],
            landed: false,
            passed: false,
            last: 0.0,
            before: 0.0,
            step: 0.0,
            fade: 0,
            steps: 0,
        }
    }

    /// The side it is on, or [`NONE`].
    pub fn side(&self) -> usize {
        self.side
    }

    /// Where in the round its next sample is.
    pub fn at(&self) -> usize {
        self.at
    }

    /// The last it was asked that it has taken.
    pub fn seen(&self) -> u32 {
        self.seen
    }

    /// How many steps in what was heard it has taken out.
    pub fn steps(&self) -> u64 {
        self.steps
    }

    /// It is asked to go over, or not to.
    pub fn ask(&mut self, ask: Ask) {
        self.next = ask.to;
        self.seen = ask.serial;
    }

    /// Where what one run made of a side ends now, or [`usize::MAX`]:
    /// it was made up to there since this was last said.
    pub fn ends(&mut self, side: usize, at: usize) {
        let Some(end) = self.ends.get_mut(side) else {
            return;
        };
        let was = std::mem::replace(end, at);
        if side != self.side || was == usize::MAX || at == usize::MAX || was == at {
            return;
        }
        // What was made since, against where it is reading: what it
        // read of that stretch was what was there before.
        let made = on(self.length, was, at);
        let read = on(self.length, was, self.at);
        if read > 0 && read < made {
            self.landed = true;
        } else if read == made {
            self.passed = true;
        }
    }

    /// The next samples: `sample` gives the one at a place of a side.
    ///
    /// Where the next is not of what the last was, the step between
    /// them is taken out: what is given is as far above what is there
    /// as the two before it say it would have been, less with each
    /// sample, over [`FADE`] of them.
    pub fn pull<T: From<f32>>(&mut self, out: &mut [T], sample: impl Fn(usize, usize) -> f32) {
        for out in out {
            let mut step = std::mem::take(&mut self.landed);
            if let Some(next) = self.next
                && (self.side == NONE || self.at == next.from)
            {
                if self.side == NONE {
                    self.at = next.from % self.length;
                    step = false;
                } else {
                    step = next.soft;
                }
                self.side = next.side;
                self.next = None;
                self.passed = false;
            }
            if self.side == NONE {
                *out = T::from(0.0);
                continue;
            }
            let now = sample(self.side, self.at);
            if self.at == self.ends[self.side] && !std::mem::take(&mut self.passed) {
                step = true;
            }
            if step {
                self.step = 2.0 * self.last - self.before - now;
                self.fade = FADE;
                self.steps += 1;
            }
            let value = if self.fade > 0 {
                self.fade -= 1;
                #[allow(clippy::cast_precision_loss)]
                let left = self.fade as f32 / FADE as f32;
                now + self.step * left
            } else {
                now
            };
            self.before = self.last;
            self.last = value;
            self.at = if self.at + 1 >= self.length {
                0
            } else {
                self.at + 1
            };
            *out = T::from(value);
        }
    }
}
