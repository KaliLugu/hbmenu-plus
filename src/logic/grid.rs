//! Scrolling grid for the bottom screen: selection, touch and layout.

pub const COLS: usize = 3;
pub const CELL_W: f32 = 100.0;
pub const CELL_H: f32 = 118.0;
const LEFT: f32 = 4.0;
const TOP: f32 = 2.0;
const SCREEN_H: f32 = 240.0;
/// Beyond this distance, a touch is a drag and not a tap.
const TAP_SLOP: i32 = 8;

#[derive(Clone, Copy, Default)]
pub struct GridInput {
    /// Directions pressed (-1, 0 or 1).
    pub dx: i32,
    pub dy: i32,
    /// The stylus has just landed.
    pub touch_down: bool,
    pub touch: Option<(i32, i32)>,
    /// Scrolling by the C-stick, in pixels per frame (positive: down).
    pub stick: f32,
    pub frames: u32,
}

struct Touch {
    start: (i32, i32),
    last: (i32, i32),
    dragging: bool,
}

#[derive(Default)]
pub struct Grid {
    pub sel: usize,
    pub scroll: f32,
    velocity: f32,
    /// Scroll to keep the selection visible.
    follow: bool,
    touch: Option<Touch>,
}

impl Grid {
    /// Starts on `sel`, already visible.
    pub fn at(sel: usize, n: usize) -> Grid {
        let mut g = Grid {
            sel,
            ..Default::default()
        };
        g.scroll = g.target(n);
        g
    }

    /// Forgets a touch in progress, when the screen opens again.
    pub fn release(&mut self) {
        self.touch = None;
        self.velocity = 0.0;
    }

    pub fn max_scroll(n: usize) -> f32 {
        (2.0 * TOP + n.div_ceil(COLS) as f32 * CELL_H - SCREEN_H).max(0.0)
    }

    /// Closest scroll position that shows the whole selected cell.
    fn target(&self, n: usize) -> f32 {
        let y = (self.sel / COLS) as f32 * CELL_H;
        let low = y + CELL_H + 2.0 * TOP - SCREEN_H;
        self.scroll.max(low).min(y).clamp(0.0, Self::max_scroll(n))
    }

    /// Top-left corner of a cell on screen.
    pub fn pos(&self, i: usize) -> (f32, f32) {
        (
            LEFT + (i % COLS) as f32 * CELL_W,
            TOP + (i / COLS) as f32 * CELL_H - self.scroll.round(),
        )
    }

    /// Cells at least partly on screen.
    pub fn visible(&self, n: usize) -> std::ops::Range<usize> {
        let first = ((self.scroll - TOP) / CELL_H).max(0.0) as usize * COLS;
        let last = ((self.scroll + SCREEN_H - TOP) / CELL_H).max(0.0) as usize * COLS + COLS;
        first.min(n)..last.min(n)
    }

    fn cell_at(&self, (x, y): (i32, i32), n: usize) -> Option<usize> {
        let col = (x as f32 - LEFT) / CELL_W;
        let row = (y as f32 - TOP + self.scroll) / CELL_H;
        if col < 0.0 || col >= COLS as f32 || row < 0.0 {
            return None;
        }
        Some(row as usize * COLS + col as usize).filter(|i| *i < n)
    }

    /// One update. `true` if the selected cell was tapped.
    pub fn update(&mut self, n: usize, inp: GridInput) -> bool {
        if n == 0 {
            *self = Grid::default();
            return false;
        }
        self.sel = self.sel.min(n - 1);
        let mut tapped = false;

        let step = inp.dx + inp.dy * COLS as i32;
        if step != 0 {
            let to = self.sel as i32 + step;
            // Up from the first row stays put; down to a short last row ends on it.
            let last_row = (n - 1) / COLS;
            if to >= 0 && (to < n as i32 || self.sel / COLS < last_row) {
                self.sel = (to as usize).min(n - 1);
            }
            self.follow = true;
        }

        if inp.touch_down {
            self.velocity = 0.0;
            self.touch = inp.touch.map(|p| Touch {
                start: p,
                last: p,
                dragging: false,
            });
        } else if let Some(mut t) = self.touch.take() {
            match inp.touch {
                Some(p) => {
                    let d = (p.0 - t.start.0).abs().max((p.1 - t.start.1).abs());
                    t.dragging |= d > TAP_SLOP;
                    if t.dragging {
                        self.follow = false;
                        self.velocity = (t.last.1 - p.1) as f32 / inp.frames.max(1) as f32;
                    }
                    t.last = p;
                    self.touch = Some(t);
                }
                None if !t.dragging => {
                    if let Some(i) = self.cell_at(t.last, n) {
                        tapped = i == self.sel;
                        self.sel = i;
                        self.follow = true;
                    }
                }
                None => {}
            }
        }

        let max = Self::max_scroll(n);
        for _ in 0..inp.frames {
            if inp.stick != 0.0 {
                self.follow = false;
                self.velocity = inp.stick;
            }
            if self.follow {
                self.velocity = 0.0;
                let d = self.target(n) - self.scroll;
                self.scroll += if d.abs() < 1.0 { d } else { d * 0.25 };
            } else {
                self.scroll = (self.scroll + self.velocity).clamp(0.0, max);
                // Under the stylus, the next move sets the speed again.
                self.velocity *= 0.93;
            }
        }
        self.scroll = self.scroll.clamp(0.0, max);
        tapped
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(dx: i32, dy: i32) -> GridInput {
        GridInput {
            dx,
            dy,
            frames: 1,
            ..Default::default()
        }
    }

    fn touch(p: Option<(i32, i32)>, down: bool) -> GridInput {
        GridInput {
            touch: p,
            touch_down: down,
            frames: 1,
            ..Default::default()
        }
    }

    #[test]
    fn keys() {
        let mut g = Grid::default();
        g.update(8, key(0, -1));
        assert_eq!(g.sel, 0);
        g.update(8, key(1, 0));
        g.update(8, key(1, 0));
        g.update(8, key(0, 1));
        assert_eq!(g.sel, 5);
        g.update(8, key(0, 1)); // short last row
        assert_eq!(g.sel, 7);
        g.update(8, key(0, 1));
        g.update(8, key(1, 0));
        assert_eq!(g.sel, 7);
        for _ in 0..60 {
            g.update(8, key(0, 0));
        }
        assert_eq!(g.scroll, Grid::max_scroll(8));
        assert!(g.visible(8).contains(&7));
        assert_eq!(Grid::at(7, 8).scroll, Grid::max_scroll(8));
        // The list got shorter
        g.update(1, key(0, 0));
        assert_eq!((g.sel, g.scroll), (0, 0.0));
        assert!(!g.update(0, key(1, 1)));
    }

    #[test]
    fn taps_and_drags() {
        let mut g = Grid::default();
        // Finger already down when the screen opens: ignored
        g.update(30, touch(Some((150, 50)), false));
        assert!(!g.update(30, touch(None, false)));
        assert_eq!(g.sel, 0);
        // First tap selects, second one activates
        for expected in [false, true] {
            g.update(30, touch(Some((150, 50)), true));
            assert_eq!(g.update(30, touch(None, false)), expected);
            assert_eq!(g.sel, 1);
        }
        // Drag: follows the stylus, does not select
        g.update(30, touch(Some((150, 200)), true));
        g.update(30, touch(Some((150, 150)), false));
        assert_eq!(g.scroll, 50.0);
        g.update(30, touch(Some((150, 100)), false));
        assert_eq!(g.scroll, 100.0);
        assert!(!g.update(30, touch(None, false)));
        assert!(g.scroll > 100.0, "keeps some speed");
        assert_eq!(g.sel, 1);
    }
}
