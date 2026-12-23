//! Arah tatapan mata terhadap kursor. Dibulatkan agar gerakan kecil tidak memicu
//! penggambaran ulang.

use std::fmt;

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
    fn sudut_di_luar_mata_tembus_klik() {
        let eye = [(0.0, 5.0), (10.0, 0.0), (20.0, 5.0), (10.0, 10.0)];
        assert!(inside(&eye, 10.0, 5.0));
        assert!(!inside(&eye, 1.0, 1.0));
        assert!(!inside(&[], 1.0, 1.0));
    }
}
