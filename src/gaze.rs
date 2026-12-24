//! Arah tatapan mata terhadap kursor. Dibulatkan agar gerakan kecil tidak memicu
//! penggambaran ulang.

use std::fmt;
use std::time::{Duration, Instant};

/// Pusat iris dari tepi atas layar, piksel CSS.
const EYE_Y: f64 = 10.0;
/// Jarak dari pusat saat mata mulai memperhatikan.
const NEAR: f64 = 190.0;
const REACH_X: f64 = 14.0;
const REACH_Y: f64 = 4.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Gaze {
    pub x: f64,
    pub y: f64,
    pub near: bool,
    pub over: bool,
}

impl fmt::Display for Gaze {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{},{},{},{}", self.x, self.y, self.near as u8, self.over as u8)
    }
}

/// `dx` dihitung dari tengah mata, `y` dari tepi atas layar.
/// `step`: langkah terkecil gerakan mata; makin besar makin hemat.
pub fn look(dx: f64, y: f64, step: f64, over: bool) -> Gaze {
    let dy = y - EYE_Y;
    // tanh: peka di dekat mata, jenuh di kejauhan.
    let snap = |v: f64| (v / step).round() * step + 0.0;
    Gaze {
        x: snap(REACH_X * (dx / 320.0).tanh()),
        y: snap(REACH_Y * (dy / 260.0).tanh()),
        near: dx.hypot(dy) < NEAR,
        over,
    }
}

/// Titik di dalam poligon (aturan ganjil-genap).
pub fn inside(poly: &[(f64, f64)], x: f64, y: f64) -> bool {
    let mut hit = false;
    let mut j = poly.len().wrapping_sub(1);
    for i in 0..poly.len() {
        let ((xi, yi), (xj, yj)) = (poly[i], poly[j]);
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            hit = !hit;
        }
        j = i;
    }
    hit
}

/// Kursor harus diam di tepi atas selama ini sebelum poni yang menyingkir muncul lagi, supaya
/// orang yang hanya mengeklik tab browser tidak memanggilnya.
const DWELL: Duration = Duration::from_millis(450);

/// Poni menyingkir selama ada jendela di belakangnya.
#[derive(Default)]
pub struct Tuck {
    /// Ada jendela yang akan tertutup poni.
    pub covered: bool,
    called: bool,
    since: Option<Instant>,
}

impl Tuck {
    /// Apakah poni harus menyingkir. `dx` dari tengah layar dan `y` dari tepi atas (piksel CSS),
    /// None bila kursor di monitor lain; `over`: kursor di atas poni atau panelnya.
    pub fn update(&mut self, at: Option<(f64, f64)>, over: bool, now: Instant) -> bool {
        let within = |w: f64, h: f64| at.is_some_and(|(dx, y)| dx.abs() < w && y < h);
        if !self.covered {
            (self.called, self.since) = (false, None);
        } else if self.called {
            self.called = over || within(100.0, 44.0);
        } else if within(75.0, 3.0) {
            self.called = now.duration_since(*self.since.get_or_insert(now)) >= DWELL;
        } else {
            self.since = None;
        }
        if self.called {
            self.since = None;
        }
        self.covered && !self.called
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iris_mengikuti_arah_kursor() {
        assert!(look(-400.0, 300.0, 1.0, false).x < 0.0);
        assert!(look(400.0, 300.0, 1.0, false).x > 0.0);
        assert_eq!(look(0.0, 10.0, 1.0, false).x, 0.0);
        assert!(look(1e6, 1e6, 1.0, false).x <= REACH_X);
    }

    #[test]
    fn gerakan_kecil_di_kejauhan_tidak_mengubah_tatapan() {
        assert_eq!(look(900.0, 700.0, 1.0, false), look(915.0, 690.0, 1.0, false));
    }

    #[test]
    fn memperhatikan_hanya_saat_dekat() {
        assert!(look(80.0, 100.0, 1.0, false).near);
        assert!(!look(500.0, 100.0, 1.0, false).near);
    }

    #[test]
    fn poni_menyingkir_dan_dipanggil_dari_tepi_atas() {
        let t0 = Instant::now();
        let at = |ms| t0 + Duration::from_millis(ms);
        let mut t = Tuck::default();
        assert!(!t.update(Some((0.0, 0.0)), false, at(0)), "tidak ada jendela di belakang");
        t.covered = true;
        assert!(t.update(Some((0.0, 200.0)), false, at(0)));
        // Lewat sebentar di tepi atas tidak memanggil.
        assert!(t.update(Some((10.0, 0.0)), false, at(100)));
        assert!(t.update(Some((10.0, 20.0)), false, at(300)));
        assert!(t.update(Some((10.0, 0.0)), false, at(600)));
        assert!(t.update(Some((300.0, 0.0)), false, at(2000)), "bukan di tengah");
        assert!(t.update(Some((10.0, 0.0)), false, at(3000)));
        assert!(!t.update(Some((10.0, 0.0)), false, at(3500)), "ditahan: muncul");
        // Tetap ada selama kursor di panel, lalu menyingkir lagi.
        assert!(!t.update(Some((200.0, 250.0)), true, at(4000)));
        assert!(t.update(Some((400.0, 500.0)), false, at(4100)));
        assert!(t.update(None, false, at(9000)));
    }

    #[test]
    fn sudut_di_luar_mata_tembus_klik() {
        let eye = [(0.0, 5.0), (10.0, 0.0), (20.0, 5.0), (10.0, 10.0)];
        assert!(inside(&eye, 10.0, 5.0));
        assert!(!inside(&eye, 1.0, 1.0));
        assert!(!inside(&[], 1.0, 1.0));
    }
}
