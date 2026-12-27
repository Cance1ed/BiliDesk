use crate::library::{Enhancement, Settings};
use serde_json::Value;

#[derive(Clone, Copy, Default, Debug)]
pub struct Source {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub duration: f64,
}

fn rate(v: &Value) -> f64 {
    let parsed = v.as_f64().or_else(|| {
        let raw = v.as_str()?.trim();
        match raw.split_once('/') {
            Some((n, d)) => Some(n.parse::<f64>().ok()? / d.parse::<f64>().ok()?),
            None => raw.parse::<f64>().ok(),
        }
    });
    parsed
        .filter(|n| n.is_finite() && *n > 0.0 && *n <= 1000.0)
        .unwrap_or_default()
}

impl Source {
    pub fn read(data: &Value) -> Self {
        let dim = |v: &Value| {
            v.as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .unwrap_or_default()
        };
        Self {
            width: dim(&data["width"]),
            height: dim(&data["height"]),
            fps: rate(&data["fps"]),
            duration: data["duration"]
                .as_f64()
                .filter(|d| *d > 0.)
                .unwrap_or_default(),
        }
    }

    pub fn mode(self, settings: &Settings, screen: (u32, u32)) -> Enhancement {
        use Enhancement::*;
        let short = self.width.min(self.height);
        let mut vsr = matches!(settings.enhancement, RtxVsr | Both)
            && short > 0
            && short < settings.vsr_below;
        if vsr {
            let aspect = screen.0 as f64 / screen.1 as f64;
            let cols = if self.width >= self.height || settings.portrait_columns == -1 {
                1.0
            } else if settings.portrait_columns >= 2 {
                settings.portrait_columns as f64
            } else {
                (aspect * self.height as f64 / self.width as f64)
                    .round()
                    .clamp(1., 12.)
            };
            let x = screen.0 as f64 / cols / self.width as f64;
            let y = screen.1 as f64 / self.height as f64;
            let scale = if cols > 1. || settings.fit == "cover" {
                x.max(y)
            } else {
                x.min(y)
            };
            vsr = scale > 1. && self.width.max(self.height) < 3840 && short < 2160;
        }
        // Compare both axes before any scaling or tiling. A cropped UHD stream
        // (e.g. 3840x2154) still costs nearly as much as the full 3840x2160.
        let limit = settings.flow_resolution_below;
        let flow = matches!(settings.enhancement, OpticalFlow | Both)
            && short > 0
            && short < limit
            && self.width.max(self.height) < limit * 16 / 9
            && self.fps > 0.
            && self.fps < settings.flow_below as f64;
        match (vsr, flow) {
            (true, true) => Both,
            (true, false) => RtxVsr,
            (false, true) => OpticalFlow,
            _ => Off,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn independent_strict_limits_and_portrait() {
        use Enhancement::*;
        let settings = Settings {
            enhancement: Both,
            ..Default::default()
        };
        let mode = |width, height, fps| {
            Source {
                width,
                height,
                fps,
                duration: 90.,
            }
            .mode(&settings, (3840, 2160))
        };
        assert_eq!(mode(1280, 720, 30.), Both);
        assert_eq!(mode(720, 1280, 24.), Both);
        assert_eq!(mode(1920, 1080, 40.), RtxVsr);
        assert_eq!(mode(2560, 1440, 30.), OpticalFlow);
        assert_eq!(mode(2560, 1440, 40.), Off);
        assert_eq!(mode(0, 0, 0.), Off);
        assert_eq!(mode(1280, 720, 0.), RtxVsr);
        assert_eq!(mode(0, 0, 24.), Off);
    }
    #[test]
    fn flow_requires_both_axes_and_rate_strictly_below_limits() {
        use Enhancement::*;
        let source = |width, height, fps| Source {
            width,
            height,
            fps,
            ..Default::default()
        };
        for enhancement in [OpticalFlow, Both] {
            let mut settings = Settings {
                enhancement,
                ..Default::default()
            };
            for (w, h) in [
                (3840, 2160),
                (3840, 2154),
                (4096, 1716),
                (2160, 2160),
                (0, 1080),
            ] {
                for (width, height) in [(w, h), (h, w)] {
                    assert_eq!(
                        source(width, height, 24.).mode(&settings, (2560, 1440)),
                        Off
                    );
                }
            }
            settings.flow_resolution_below = 4320;
            assert_eq!(
                source(3840, 2160, 30.).mode(&settings, (2560, 1440)),
                OpticalFlow
            );
            settings.flow_resolution_below = 1440;
            assert_eq!(source(2560, 1440, 30.).mode(&settings, (2560, 1440)), Off);
            assert_eq!(
                source(1920, 1080, 39.99).mode(&settings, (1920, 1080)),
                OpticalFlow
            );
            assert_eq!(source(1920, 1080, 40.).mode(&settings, (1920, 1080)), Off);
            settings.flow_resolution_below = 1080;
            let expected = if enhancement == Both { RtxVsr } else { Off };
            assert_eq!(
                source(1920, 1080, 24.).mode(&settings, (2560, 1440)),
                expected
            );
            assert_eq!(
                source(1080, 1920, 24.).mode(&settings, (3840, 2160)),
                expected
            );
        }
    }
    #[test]
    fn fractional_rates_and_no_unnecessary_upscaling() {
        let settings = Settings {
            enhancement: Enhancement::Both,
            flow_below: 30,
            ..Default::default()
        };
        let source = Source::read(&json!({"width":1920,"height":1080,"fps":"30000/1001"}));
        assert_eq!(
            source.mode(&settings, (1920, 1080)),
            Enhancement::OpticalFlow
        );
        assert_eq!(rate(&json!("0/0")), 0.);
        assert_eq!(rate(&json!("1/0")), 0.);
        assert_eq!(rate(&json!("60")), 60.);
        assert_eq!(rate(&json!(30.0)), 30.);
    }
}
