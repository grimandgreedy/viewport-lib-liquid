//! Scene time, advanced in fixed steps so a mode looks the same at the same
//! step on every run.

/// Length of one step, in seconds.
pub const STEP: f32 = 1.0 / 60.0;

pub struct Clock {
    /// Scene time in seconds: always a whole number of steps.
    pub time: f32,
    pub playing: bool,
    /// Wall-clock time not yet turned into steps.
    carry: f32,
    step_requested: bool,
}

impl Default for Clock {
    fn default() -> Self {
        Self {
            time: 0.0,
            playing: true,
            carry: 0.0,
            step_requested: false,
        }
    }
}

impl Clock {
    /// Turn `wall_dt` seconds of real time into whole steps, and return how
    /// many to run this frame. Paused, only a requested single step runs.
    pub fn advance(&mut self, wall_dt: f32) -> u32 {
        let mut steps = 0;
        if self.playing {
            // A long stall (a drag on the window, a breakpoint) is dropped
            // rather than replayed as a burst of steps.
            self.carry = (self.carry + wall_dt).min(4.0 * STEP);
            while self.carry >= STEP {
                self.carry -= STEP;
                steps += 1;
            }
        } else if self.step_requested {
            steps = 1;
        }
        self.step_requested = false;
        self.time += steps as f32 * STEP;
        steps
    }

    /// Advance exactly one step, for the frame dump.
    pub fn tick(&mut self) {
        self.time += STEP;
    }

    pub fn request_step(&mut self) {
        self.step_requested = true;
    }

    pub fn reset(&mut self) {
        self.time = 0.0;
        self.carry = 0.0;
    }
}
