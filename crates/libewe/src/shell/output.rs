//! Outputs (monitors), as the compositor reports them.

use iced::{Point, Size};

/// An output's identity: its `wl_registry` global name. Stable while the
/// output stays connected; a monitor plugged in again gets a new one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct OutputId(pub u32);

/// A connected output.
#[derive(Debug, Clone, PartialEq)]
pub struct Output {
    /// Its identity.
    pub id: OutputId,
    /// The connector name (`DP-1`, `HDMI-A-1`, `eDP-1`); empty when the
    /// compositor gives none.
    pub name: String,
    /// The make and model, as the compositor describes it.
    pub description: String,
    /// Its size in logical pixels (what a full-width surface gets).
    pub size: Size,
    /// Where it sits in the compositor's layout, in logical pixels.
    pub position: Point,
    /// Its scale: physical pixels per logical pixel, fractional (1.5 on a
    /// 2880 × 1800 panel shown as 1920 × 1200). Surfaces render at it.
    pub scale: f32,
}

impl Output {
    pub(crate) fn from_info(info: &iced_wayland_subscriber::shell::ExWlOutputInfo) -> Output {
        let i = &info.info;
        let mode = i.modes.iter().find(|m| m.current).map(|m| m.dimensions);
        let logical = i.logical_size.map(|(w, h)| Size::new(w as f32, h as f32));
        let size = match (logical, mode) {
            (Some(l), _) => l,
            (None, Some((w, h))) => {
                Size::new(w as f32 / i.scale_factor.max(1) as f32, h as f32 / i.scale_factor.max(1) as f32)
            }
            (None, None) => Size::ZERO,
        };
        Output {
            id: OutputId(i.id),
            name: i.name.clone().unwrap_or_default(),
            description: i.description.clone().unwrap_or_else(|| format!("{} {}", i.make, i.model).trim().to_string()),
            size,
            position: i.logical_position.map(|(x, y)| Point::new(x as f32, y as f32)).unwrap_or(Point::ORIGIN),
            scale: scale_of(mode, logical, i.scale_factor),
        }
    }
}

/// Physical over logical, rotation-proof (a portrait output swaps the
/// logical axes, not the mode's); the integer `wl_output` scale when the
/// compositor gives no logical size.
pub(crate) fn scale_of(mode: Option<(i32, i32)>, logical: Option<Size>, integer: i32) -> f32 {
    match (mode, logical) {
        (Some((w, h)), Some(l)) if l.width > 0.0 && l.height > 0.0 => {
            let physical = w.max(h) as f32;
            let logical = l.width.max(l.height);
            physical / logical
        }
        _ => integer.max(1) as f32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fractional_scale_comes_from_mode_over_logical_size() {
        assert_eq!(scale_of(Some((2880, 1800)), Some(Size::new(1920.0, 1200.0)), 2), 1.5);
        // portrait: the logical axes are swapped, the mode's are not
        assert_eq!(scale_of(Some((2880, 1800)), Some(Size::new(1200.0, 1920.0)), 2), 1.5);
        assert_eq!(scale_of(Some((1920, 1200)), Some(Size::new(1920.0, 1200.0)), 1), 1.0);
        assert_eq!(scale_of(Some((1920, 1200)), None, 2), 2.0);
        assert_eq!(scale_of(None, None, 0), 1.0);
    }
}
