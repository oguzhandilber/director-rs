use crate::schema::{EaseCurve, MotionCurve, SpringPreset};

/// Deterministic, seek-safe evaluation of `MotionCurve` at `elapsed_sec` (>= 0).
/// Returns normalized animation progress (starts at `0.0`, settles toward `1.0`,
/// with overshoot allowed for `Bouncy` / `BackOut`).
pub fn eval_curve(curve: &MotionCurve, elapsed_sec: f32) -> f32 {
    if elapsed_sec <= 0.0 {
        return 0.0;
    }
    match curve {
        MotionCurve::Spring { preset } => {
            let (stiffness, damping, mass) = match preset {
                SpringPreset::Snappy => (280.0, 26.0, 1.0),
                SpringPreset::Bouncy => (220.0, 14.0, 1.0),
                SpringPreset::Gentle => (120.0, 20.0, 1.0),
                SpringPreset::Heavy => (160.0, 28.0, 2.0),
            };
            eval_damped_spring(stiffness, damping, mass, elapsed_sec)
        }
        MotionCurve::CustomSpring {
            stiffness,
            damping,
            mass,
        } => eval_damped_spring(*stiffness, *damping, *mass, elapsed_sec),
        MotionCurve::Ease { curve, duration_ms } => {
            let dur = (*duration_ms as f32) / 1000.0;
            if dur <= 0.0 {
                return 1.0;
            }
            let u = (elapsed_sec / dur).clamp(0.0, 1.0);
            eval_ease(*curve, u)
        }
    }
}

/// Returns approximate settling duration in seconds (for resolving `EnterEnd` anchors).
pub fn curve_duration_sec(curve: &MotionCurve) -> f32 {
    match curve {
        MotionCurve::Ease { duration_ms, .. } => (*duration_ms as f32) / 1000.0,
        MotionCurve::Spring { preset } => match preset {
            SpringPreset::Snappy => 0.45,
            SpringPreset::Bouncy => 0.75,
            SpringPreset::Gentle => 0.65,
            SpringPreset::Heavy => 0.70,
        },
        MotionCurve::CustomSpring { .. } => 0.65,
    }
}

pub fn eval_timeline_progress(start_ms: u64, end_ms: u64, time_ms: u64) -> f32 {
    if end_ms <= start_ms {
        return 1.0;
    }
    if time_ms <= start_ms {
        return 0.0;
    }
    if time_ms >= end_ms {
        return 1.0;
    }
    (time_ms - start_ms) as f32 / (end_ms - start_ms) as f32
}

fn eval_ease(kind: EaseCurve, t: f32) -> f32 {
    match kind {
        EaseCurve::Linear => t,
        EaseCurve::CubicOut => 1.0 - (1.0 - t).powi(3),
        EaseCurve::CubicInOut => {
            if t < 0.5 {
                4.0 * t * t * t
            } else {
                1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
            }
        }
        EaseCurve::ExpoOut => {
            if t >= 1.0 {
                1.0
            } else {
                1.0 - 2.0_f32.powf(-10.0 * t)
            }
        }
        EaseCurve::BackOut => {
            let c1 = 1.70158_f32;
            let c3 = c1 + 1.0;
            1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
        }
    }
}

/// Analytical closed-form solution for a spring moving from `x(0) = 0`, `v(0) = 0` to target `1.0`.
fn eval_damped_spring(k: f32, c: f32, m: f32, t: f32) -> f32 {
    let m = m.max(0.01);
    let k = k.max(1.0);
    let omega0 = (k / m).sqrt();
    let zeta = c / (2.0 * (k * m).sqrt());

    if zeta < 1.0 - 1e-4 {
        // Underdamped
        let omega_d = omega0 * (1.0 - zeta * zeta).sqrt();
        let decay = (-zeta * omega0 * t).exp();
        let coeff = zeta / (1.0 - zeta * zeta).sqrt();
        1.0 - decay * ((omega_d * t).cos() + coeff * (omega_d * t).sin())
    } else if (zeta - 1.0).abs() <= 1e-4 {
        // Critically damped
        let decay = (-omega0 * t).exp();
        1.0 - decay * (1.0 + omega0 * t)
    } else {
        // Overdamped
        let root = (zeta * zeta - 1.0).sqrt();
        let r1 = -omega0 * (zeta - root);
        let r2 = -omega0 * (zeta + root);
        let c2 = r1 / (r1 - r2);
        let c1 = 1.0 - c2;
        1.0 - (c1 * (r1 * t).exp() + c2 * (r2 * t).exp())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_are_seek_deterministic_and_bounded() {
        let spring = MotionCurve::Spring {
            preset: SpringPreset::Bouncy,
        };
        assert_eq!(eval_curve(&spring, -0.5), 0.0);
        assert_eq!(eval_curve(&spring, 0.0), 0.0);
        let mid_a = eval_curve(&spring, 0.18);
        let mid_b = eval_curve(&spring, 0.18);
        assert_eq!(mid_a, mid_b);
        assert!(mid_a > 0.5);
        assert!((eval_curve(&spring, 3.0) - 1.0).abs() < 1e-3);

        let ease = MotionCurve::Ease {
            curve: EaseCurve::CubicOut,
            duration_ms: 500,
        };
        assert_eq!(eval_curve(&ease, 0.0), 0.0);
        assert!((eval_curve(&ease, 0.5) - 1.0).abs() < 1e-6);
        assert_eq!(eval_curve(&ease, 2.0), 1.0);
    }
}
