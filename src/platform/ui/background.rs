//! Fond animé : vague, bulles, logo, heure, batterie, Wi-Fi
//! (port de `ui/background.c`).

use core::f32::consts::TAU;

use ctru_sys as sys;

use crate::logic::theme::rgba_f32;
use crate::platform::gfx::{img, DrawMode, Gfx};
use crate::platform::input::Input;
use crate::platform::sys::keys;
use crate::platform::theme::ActiveTheme;

const BUBBLE_COUNT: usize = 64;
const WAVE_HEIGHT: f32 = 48.0;
const WAVE_NUMPOINTS: usize = 32;
const WAVE_NUMCURVES: usize = 5;

#[derive(Clone, Copy, Default)]
struct Bubble {
    x: i32,
    y: i32,
    z: f32,
    angle: f32,
    angle_sin: f32,
    angv: f32,
    fade: u8,
}

#[derive(Clone, Copy, Default)]
struct Curve {
    phase: f32,
    amplitude: f32,
    velocity: f32,
}

/// Générateurs pseudo-aléatoires de l'original : Wichmann-Hill pour la vague,
/// `rand()` de newlib pour les bulles.
struct Rng {
    s1: u16,
    s2: u16,
    s3: u16,
    lcg: u64,
}

impl Rng {
    fn new() -> Rng {
        Rng {
            s1: 100,
            s2: 100,
            s3: 100,
            lcg: 1,
        }
    }

    fn wh(&mut self) -> f32 {
        self.s1 = ((171 * self.s1 as u32) % 30269) as u16;
        self.s2 = ((172 * self.s2 as u32) % 30307) as u16;
        self.s3 = ((170 * self.s3 as u32) % 30323) as u16;
        let v = self.s1 as f32 / 30269.0 + self.s2 as f32 / 30307.0 + self.s3 as f32 / 30323.0;
        v - v.floor()
    }

    fn wh_range(&mut self, lo: f32, hi: f32) -> f32 {
        self.wh() * (hi - lo) + lo
    }

    fn rand(&mut self) -> i32 {
        self.lcg = self.lcg.wrapping_mul(6364136223846793005).wrapping_add(1);
        ((self.lcg >> 32) & 0x7FFF_FFFF) as i32
    }

    fn randf(&mut self) -> f32 {
        self.rand() as f32 / 0x7FFF_FFFF as f32
    }
}

pub struct Background {
    wifi: u8,
    battery: u8,
    charging: u8,
    time: String,
    version: String,
    bubbles: [Bubble; BUBBLE_COUNT],
    logo_x: f32,
    logo_y: f32,
    logo_img: usize,
    curves: [Curve; WAVE_NUMCURVES],
    wave_points: [f32; WAVE_NUMPOINTS],
    wave_dist: [f32; WAVE_NUMPOINTS],
    wave_dist_pos: usize,
    wave_dist_cur: f32,
    rng: Rng,
    logo_state: usize,
    logo_timeout: u32,
}

impl Background {
    pub fn new(version: String) -> Background {
        let mut rng = Rng::new();
        let mut bubbles = [Bubble::default(); BUBBLE_COUNT];
        for b in &mut bubbles {
            b.x = rng.rand() % 400;
            b.y = 172 + rng.rand() % 308;
            b.z = rng.randf();
            b.angle = rng.randf();
            b.angv = 0.02 * rng.randf();
            b.fade = 15;
        }
        let mut curves = [Curve::default(); WAVE_NUMCURVES];
        let mut height = WAVE_HEIGHT * 0.8;
        for c in &mut curves {
            c.amplitude = rng.wh_range(0.0, height);
            c.phase = rng.wh();
            c.velocity = rng.wh_range(1.0, 4.0);
            height -= c.amplitude;
        }
        curves[WAVE_NUMCURVES - 1].velocity = TAU;
        Background {
            wifi: 0,
            battery: 5,
            charging: 0,
            time: String::new(),
            version,
            bubbles,
            logo_x: 0.0,
            logo_y: 0.0,
            logo_img: img::LOGO,
            curves,
            wave_points: [0.0; WAVE_NUMPOINTS],
            wave_dist: [0.0; WAVE_NUMPOINTS],
            wave_dist_pos: 0,
            wave_dist_cur: 0.0,
            rng,
            logo_state: 0,
            logo_timeout: 0,
        }
    }

    fn disturb(&mut self, amount: f32) {
        self.wave_dist_cur = (self.wave_dist_cur + amount).min(WAVE_HEIGHT);
    }

    fn wave_update(&mut self) {
        self.wave_dist[self.wave_dist_pos] = self.wave_dist_cur;
        for i in 0..WAVE_NUMPOINTS {
            let x = i as f32 / (WAVE_NUMPOINTS - 1) as f32;
            let dist = self.wave_dist[(self.wave_dist_pos + i + 1) % WAVE_NUMPOINTS];
            let mut y = 120.0;
            for (j, c) in self.curves.iter().enumerate() {
                let ampl = if j == WAVE_NUMCURVES - 1 {
                    dist
                } else {
                    c.amplitude
                };
                y += 0.5 * ampl * (TAU * (c.velocity * x + c.phase)).sin();
            }
            self.wave_points[i] = y;
        }
        for j in 0..WAVE_NUMCURVES {
            let mut variance = self.rng.wh_range(0.95, 1.05);
            if j == WAVE_NUMCURVES - 1 {
                variance *= self.curves[j].velocity;
            }
            self.curves[j].phase += variance / 60.0;
        }
        self.wave_dist_pos = (self.wave_dist_pos + 1) % WAVE_NUMPOINTS;
        self.wave_dist_cur = (self.wave_dist_cur - self.rng.wh_range(0.95, 1.05)).max(0.0);
    }

    fn bubble_update(&mut self, i: usize) {
        let mut b = self.bubbles[i];
        b.y -= 2;
        if b.fade < 10 {
            b.x = self.rng.rand() % 400;
            b.y = 470 + self.rng.rand() % 10;
            b.z = self.rng.randf();
            b.angle = self.rng.randf();
            b.angv = 0.02 * self.rng.randf();
            b.fade = 15;
        } else if b.y < 172 {
            b.fade -= 10;
        } else if b.fade < 255 {
            b.fade = b.fade.saturating_add(10);
        }
        b.angle += b.angv;
        b.angle_sin = (TAU * b.angle).sin();
        self.bubbles[i] = b;
    }

    /// Code secret ↑↑↓↓←→←→LR : change le logo.
    fn check_logo_adv(&mut self, down: u32) -> bool {
        const SEQ: [u32; 10] = [
            keys::UP,
            keys::UP,
            keys::DOWN,
            keys::DOWN,
            keys::LEFT,
            keys::RIGHT,
            keys::LEFT,
            keys::RIGHT,
            keys::L,
            keys::R,
        ];
        if down & SEQ[self.logo_state] != 0 {
            self.logo_state += 1;
            self.logo_timeout = 30;
            if self.logo_state == SEQ.len() {
                self.logo_state = 0;
                return true;
            }
        }
        if self.logo_timeout > 0 {
            self.logo_timeout -= 1;
            if self.logo_timeout == 0 {
                self.logo_state = 0;
            }
        }
        false
    }

    pub fn update(&mut self, input: &Input, frames: u32) {
        unsafe {
            self.wifi = sys::osGetWifiStrength();
            let _ = sys::PTMU_GetBatteryLevel(&mut self.battery);
            let _ = sys::PTMU_GetBatteryChargeState(&mut self.charging);
        }
        let secs = unsafe { sys::osGetTime() } / 1000;
        let day = secs % 86400;
        self.time = format!("{:02}:{:02}:{:02}", day / 3600, (day % 3600) / 60, day % 60);

        let down = input.down;
        if down & (keys::LEFT | keys::RIGHT) != 0 {
            self.disturb(WAVE_HEIGHT);
        } else if down & (keys::UP | keys::DOWN) != 0 {
            self.disturb(WAVE_HEIGHT * 0.5);
        }

        for _ in 0..frames {
            self.wave_update();
            for i in 0..BUBBLE_COUNT {
                self.bubble_update(i);
            }
        }

        if self.logo_img == img::LOGO2 {
            self.logo_x += frames as f32 / 64.0;
        }
        self.logo_y -= frames as f32 / 192.0;
        if self.check_logo_adv(down) {
            self.logo_img = img::LOGO2;
        }
    }

    fn bubble_draw(g: &mut Gfx, b: &Bubble, top: f32, iod: f32) {
        if (b.y + 32) as f32 <= top {
            return;
        }
        let color = ((b.fade as u32) << 24) | (g.pal.bubble & 0xFF_FFFF);
        let mut x = b.x as f32 + iod * (10.0 + 10.0 * b.z) + 16.0 * b.angle_sin;
        let y = b.y as f32 - top;
        if top > 0.0 {
            x -= (400.0 - 320.0) / 2.0;
        }
        g.image_draw(img::BUBBLE, color, x, y);
    }

    pub fn draw_top(&self, g: &mut Gfx, iod: f32, th: &ActiveTheme) {
        let fx = th.effects;
        let pal = g.pal;

        // Fond : image du thème ou couleur unie
        g.set_mode(DrawMode::Drawing);
        g.set_z(1.0);
        g.enable_depth(false);
        match &th.bg_top {
            Some(s) => g.sprite_draw(s, 0xFFFF_FFFF, 0.0, 0.0, 400.0, 240.0),
            None => {
                g.with_color(pal.top_background);
                g.quad(0.0, 0.0, 400.0, 240.0);
            }
        }

        if fx.wave {
            let (hr, hg, hb, _) = rgba_f32(pal.wave_highlight);
            let (wr, wg, wb, wa) = rgba_f32(pal.wave_color);
            g.set_mode(DrawMode::Wave);
            g.with_vertex_color();
            g.set_gradient(0, hr, hg, hb, 0.0);
            g.set_gradient(1, hr, hg, hb, 1.0);
            g.wave(&self.wave_points, 0.0, 400.0, -4.0, 0.0);
            g.set_gradient(0, hr, hg, hb, 1.0);
            g.set_gradient(1, wr, wg, wb, wa);
            g.wave(&self.wave_points, 0.0, 400.0, 0.0, 8.0);
            g.set_gradient(0, wr, wg, wb, wa);
            g.wave(&self.wave_points, 0.0, 400.0, 8.0, 240.0);
        }
        g.set_mode(DrawMode::Drawing);
        g.enable_depth(true);

        if fx.bubbles {
            g.set_z(0.6);
            for b in &self.bubbles {
                Self::bubble_draw(g, b, 0.0, iod);
            }
        }

        // Logo : image du thème, titre texte, logo d'origine, ou rien
        g.set_z(0.5);
        let atlas_logo = g.image(img::LOGO);
        let center_y = 63.0 + atlas_logo.height / 2.0;
        let (pos_x, pos_y) = if fx.logo_motion {
            (
                20.0 * (self.logo_x * TAU).sin(),
                6.0 * (self.logo_y * TAU).sin(),
            )
        } else {
            (0.0, 0.0)
        };
        let mut logo_w = 240.0;
        if !th.theme.hide_logo {
            if let Some(l) = &th.logo {
                logo_w = l.width;
                let x = (0.5 * (400.0 - l.width)).floor() + pos_x - iod * 6.0;
                g.sprite_draw(
                    l,
                    0xFFFF_FFFF,
                    x,
                    center_y - l.height / 2.0 + pos_y,
                    l.width,
                    l.height,
                );
            } else if let Some(title) = &th.theme.title {
                logo_w = (g.text_width(title) * 1.1).min(380.0);
                g.text_color(pal.hud_text);
                let left = 10.0 + pos_x - iod * 6.0;
                g.text_in_box(
                    title,
                    0,
                    1.1,
                    1.1,
                    center_y + 10.0 + pos_y,
                    left,
                    left + 380.0,
                );
            } else {
                logo_w = g.image(self.logo_img).width;
                let x = (0.5 * (400.0 - logo_w)).floor() + pos_x - iod * 6.0;
                g.image_draw(self.logo_img, 0xFFFF_FFFF, x, 63.0 + pos_y);
            }
        }
        let logo_right = (400.0 - (0.5 * (400.0 - logo_w)).floor()).max(240.0);

        g.text_color(pal.hud_text);
        if fx.clock {
            g.text_in_box(&self.time, 0, 0.5, 0.5, 15.0, 0.0, 400.0);
        }
        if fx.version {
            g.text_in_box(&self.version, 1, 0.5, 0.5, 200.0, 80.0, logo_right);
        }

        const WIFI: [usize; 4] = [img::WIFINULL, img::WIFI1, img::WIFI2, img::WIFI3];
        const BATTERY: [usize; 6] = [
            img::BATTERY0,
            img::BATTERY0,
            img::BATTERY1,
            img::BATTERY2,
            img::BATTERY3,
            img::BATTERY4,
        ];
        g.image_draw(WIFI[(self.wifi as usize).min(3)], 0xFFFF_FFFF, 0.0, 0.0);
        let bat = if self.charging != 0 {
            img::BATTERYCHARGE
        } else {
            BATTERY[(self.battery as usize).min(5)]
        };
        g.image_draw(bat, 0xFFFF_FFFF, 400.0 - 27.0, 0.0);
    }

    pub fn draw_bottom(&self, g: &mut Gfx, th: &ActiveTheme) {
        g.set_mode(DrawMode::Drawing);
        g.set_z(0.8);
        g.enable_depth(false);
        match &th.bg_bottom {
            Some(s) => g.sprite_draw(s, 0xFFFF_FFFF, 0.0, 0.0, 320.0, 240.0),
            None => {
                g.with_color(g.pal.bottom_background);
                g.quad(0.0, 0.0, 320.0, 240.0);
            }
        }
        g.enable_depth(true);

        if th.effects.bubbles {
            g.set_z(0.6);
            for b in &self.bubbles {
                Self::bubble_draw(g, b, 240.0, 0.0);
            }
        }
    }
}
