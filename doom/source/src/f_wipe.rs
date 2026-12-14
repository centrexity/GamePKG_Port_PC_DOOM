// f_wipe.c — the melt wipe transition.
//
// Vanilla runs the wipe synchronously inside D_Display:
// the old screen is captured (wipe_StartScreen), the new
// state is drawn and captured (wipe_EndScreen, restoring
// the old screen), then wipe_ScreenWipe advances the melt
// one step per real tic until every column has dripped
// down — all before D_Display returns, so one gametic
// still produces one finished frame. The guest does the
// same inside display(): wipe_end_and_step runs the melt
// to completion in the same call.
//
// The melt (wipe_initMelt / wipe_doMelt): 160 columns
// (two screen pixels each). y[0] = -(M_Random()%16);
// y[i] = y[i-1] + (M_Random()%3)-1, clamped to <= 0,
// with -16 pinned to -15. C's init fills y[] over the
// full 320 width (320 M_Random calls) though only 160
// columns are used — wipe_begin matches that count so
// the M_Random stream stays in sync with vanilla. Each step, a column with y<0
// waits (y++); a column with y<200 reveals dy rows of
// the new screen (dy = y+1 while y<16, else 8) and the
// rest stays the old screen. M_Random only — the wipe
// never touches P_Random, so it cannot desync demos.

use crate::doom::Doom;

pub const WIPE_COLS: usize = 160;
pub const WIPE_HEIGHT: i32 = 200;

pub struct Wipe {
    pub active: bool,
    pub y: [i32; WIPE_COLS],
    pub start: Vec<u8>,
    pub end: Vec<u8>,
}

impl Wipe {
    pub fn new() -> Wipe {
        Wipe {
            active: false,
            y: [0; WIPE_COLS],
            start: Vec::new(),
            end: Vec::new(),
        }
    }
}

impl Doom {
    // wipe_initMelt (f_wipe.c): capture the current frame
    // as the start screen and initialise the column
    // positions from M_Random. C fills y[] over the full
    // screen width (320) even though wipe_doMelt only
    // uses the first 160 columns (width/2) — so it
    // consumes 320 M_Random calls per wipe. The guest
    // must consume the same count or the M_Random stream
    // (status-bar face picks, which read it every tic)
    // drifts from vanilla. Keep a running previous value
    // past the stored columns; the melt visuals are
    // unchanged (columns 0..159 get the same y values).
    pub fn wipe_begin(&mut self) {
        self.wipe.start.clear();
        self.wipe.start.extend_from_slice(&self.video.frame);
        self.wipe.y[0] = -((self.random.next() % 16) as i32);
        let mut prev = self.wipe.y[0];
        let mut i: usize = 1;
        while i < 320 {
            let r = (self.random.next() % 3) as i32 - 1;
            let mut y = prev + r;
            if y > 0 {
                y = 0;
            } else if y == -16 {
                y = -15;
            }
            if i < WIPE_COLS {
                self.wipe.y[i] = y;
            }
            prev = y;
            i = i + 1;
        }
        self.wipe.active = true;
    }

    // wipe_doMelt (f_wipe.c), one step (ticks = 1):
    // composite start/end into the framebuffer per column.
    // Returns true when every column has finished.
    pub fn wipe_step(&mut self) -> bool {
        let mut done = true;
        let mut i: usize = 0;
        while i < WIPE_COLS {
            if self.wipe.y[i] < 0 {
                self.wipe.y[i] = self.wipe.y[i] + 1;
                done = false;
            } else if self.wipe.y[i] < WIPE_HEIGHT {
                let y = self.wipe.y[i];
                let mut dy = if y < 16 { y + 1 } else { 8 };
                if y + dy >= WIPE_HEIGHT {
                    dy = WIPE_HEIGHT - y;
                }
                // Rows [y, y+dy) come from the end screen.
                let mut r: i32 = 0;
                while r < dy {
                    let row = (y + r) as usize;
                    let mut c: usize = 0;
                    while c < 2 {
                        let idx = row * 320 + i * 2 + c;
                        self.video.frame[idx] = self.wipe.end[idx];
                        c = c + 1;
                    }
                    r = r + 1;
                }
                let y2 = y + dy;
                self.wipe.y[i] = y2;
                // Rows [y+dy, height) stay the start screen.
                let mut r2 = y2;
                while r2 < WIPE_HEIGHT {
                    let row = r2 as usize;
                    let mut c: usize = 0;
                    while c < 2 {
                        let idx = row * 320 + i * 2 + c;
                        self.video.frame[idx] = self.wipe.start[idx];
                        c = c + 1;
                    }
                    r2 = r2 + 1;
                }
                done = false;
            }
            i = i + 1;
        }
        done
    }

    // wipe_EndScreen + the melt (f_wipe.c / d_main.c):
    // capture the drawn new state as the end screen,
    // restore the start screen, and run the melt to
    // completion inside this display call — exactly as
    // vanilla's D_Display loops wipe_ScreenWipe until done
    // before returning, so one tick still produces one
    // finished frame (the framehash harness hashes one
    // frame per tick, and the C reference does the same).
    pub fn wipe_end_and_step(&mut self) {
        self.wipe.end.clear();
        self.wipe.end.extend_from_slice(&self.video.frame);
        self.video.frame.copy_from_slice(&self.wipe.start);
        while !self.wipe_step() {}
        self.wipe.active = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video::read_test_wad;
    use crate::video::test_wad_from_bytes;

    fn real_doom() -> Option<Doom> {
        let bytes = read_test_wad()?;
        let wad = test_wad_from_bytes(bytes);
        let mut doom = Doom::from_wad(wad).ok()?;
        doom.start_title();
        Some(doom)
    }

    #[test]
    fn wipe_melt_finishes_and_shows_end_screen() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        // Start screen all 1s, end screen all 2s.
        doom.video.clear(1);
        doom.wipe_begin();
        doom.video.clear(2);
        // wipe_end_and_step runs the melt to completion in
        // the same call (the synchronous display design):
        // afterwards the wipe is inactive and the frame is
        // the end screen.
        doom.wipe_end_and_step();
        assert!(!doom.wipe.active);
        assert!(doom.video.frame.iter().all(|&p| p == 2));
        // The melt itself takes many steps: drive it by
        // hand (begin, set the end screen, step) and count.
        doom.video.clear(1);
        doom.wipe_begin();
        doom.wipe.end = vec![2u8; 320 * 200];
        let mut steps = 0;
        while steps < 500 {
            if doom.wipe_step() {
                break;
            }
            steps = steps + 1;
        }
        assert!(steps > 1 && steps < 500);
        assert!(doom.video.frame.iter().all(|&p| p == 2));
    }

    #[test]
    fn wipe_columns_start_non_positive() {
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        doom.wipe_begin();
        assert!(doom.wipe.y.iter().all(|&y| y <= 0 && y >= -15));
    }

    #[test]
    fn wipe_begin_consumes_320_m_random_calls() {
        // C's wipe_initMelt fills y[] over the full 320
        // width (1 + 319 M_Random calls) though only the
        // first 160 columns are used by wipe_doMelt. The
        // guest must consume the same count or the
        // M_Random stream drifts from vanilla (the
        // status-bar face picks a random direction from
        // it every 17 tics — the E1M5 idle t24 face was
        // wrong with 160 calls and matches with 320).
        let mut doom = match real_doom() {
            Some(d) => d,
            None => return,
        };
        let before = doom.random.index;
        doom.wipe_begin();
        let consumed = (doom.random.index + 256 - before) % 256;
        assert_eq!(consumed, 320 % 256);
    }
}
