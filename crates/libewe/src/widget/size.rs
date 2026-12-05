//! Sizes: one scale for controls, one for icon-sized things.
//!
//! Every component that comes in sizes takes `.size(..)` with one of two
//! enums, never its own:
//!
//! - [`ControlSize`] — the design system's control steps (`sm` … `2xl`). For
//!   Button, Icon button and the input box (Text field, Search, Select,
//!   Combobox) the step *is* the control height (24 … 48px). Other cards name
//!   their sizes with the same steps and map them to their own table, so a
//!   step means "this card's sm/md/lg", not a pixel height. A card allows only
//!   some steps; the others fall to the nearest allowed one:
//!
//!   | component | steps (default first) |
//!   |---|---|
//!   | Button, Icon button, Button group, Split button | md, sm, lg, xl, 2xl |
//!   | Text field, Search field, Select, Combobox | md, sm, lg, xl, 2xl (the Select card stops at xl) |
//!   | Segmented control | md, sm, lg (xl, 2xl → lg) |
//!   | Switch, Slider, Accent picker, Progress bar | md, lg (sm → md; xl, 2xl → lg) |
//!   | Tabs | md, sm (lg, xl, 2xl → md) |
//!   | Tag | sm, md (lg, xl, 2xl → md) |
//!   | Kbd | sm, lg (md → sm; xl, 2xl → lg) |
//!
//! - [`IconSize`] — the `icon-*` tokens (12 … 64px), for things drawn at an
//!   icon's size: Icon, Spinner (sm … 2xl), Progress ring (xl 24, 2xl 32,
//!   3xl 48 — the default — and 4xl, which the ring card draws at 96px), App
//!   icon (2xl 32 — the default —, 3xl 48, 4xl 64).
//!
//! Two scales stay their own, because their steps are neither: Avatar
//! ([`crate::widget::AvatarSize`], six steps from 24 to 96px) and Dialog
//! ([`crate::widget::DialogSize`], widths). Density (List rows, Table) is
//! not a size: [`crate::widget::Density`].

use crate::theme;

pub use crate::icon::IconSize;

/// Control steps: `control-sm` … `control-2xl`. See the [module](self) for
/// what each component does with them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ControlSize {
    /// 24px — dense toolbars.
    Sm,
    /// 28px — panels and dialogs. The default.
    #[default]
    Md,
    /// 32px.
    Lg,
    /// 40px — the installer, the launcher.
    Xl,
    /// 48px.
    Xxl,
}

impl ControlSize {
    /// The control height in pixels.
    pub fn height(self) -> f32 {
        let t = theme::tokens();
        let s = &t.size;
        match self {
            ControlSize::Sm => s.control_sm,
            ControlSize::Md => s.control_md,
            ControlSize::Lg => s.control_lg,
            ControlSize::Xl => s.control_xl,
            ControlSize::Xxl => s.control_2xl,
        }
    }

    /// The icon size a button of this size uses (and its loading spinner).
    pub fn icon_size(self) -> IconSize {
        match self {
            ControlSize::Sm => IconSize::Sm,
            ControlSize::Md | ControlSize::Lg => IconSize::Md,
            ControlSize::Xl | ControlSize::Xxl => IconSize::Lg,
        }
    }

    /// For cards with two steps, md and lg: sm → md, xl and 2xl → lg.
    pub(crate) fn md_or_lg(self) -> ControlSize {
        match self {
            ControlSize::Sm | ControlSize::Md => ControlSize::Md,
            ControlSize::Lg | ControlSize::Xl | ControlSize::Xxl => ControlSize::Lg,
        }
    }

    /// For cards with two steps, sm and md: lg and up → md.
    pub(crate) fn sm_or_md(self) -> ControlSize {
        match self {
            ControlSize::Sm => ControlSize::Sm,
            _ => ControlSize::Md,
        }
    }

    /// For cards with two steps, sm and lg: md → sm, xl and 2xl → lg.
    pub(crate) fn sm_or_lg(self) -> ControlSize {
        match self {
            ControlSize::Sm | ControlSize::Md => ControlSize::Sm,
            _ => ControlSize::Lg,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_a_card_lacks_fall_to_the_nearest() {
        assert_eq!(ControlSize::Sm.md_or_lg(), ControlSize::Md);
        assert_eq!(ControlSize::Xxl.md_or_lg(), ControlSize::Lg);
        assert_eq!(ControlSize::Lg.sm_or_md(), ControlSize::Md);
        assert_eq!(ControlSize::Sm.sm_or_md(), ControlSize::Sm);
        assert_eq!(ControlSize::Md.sm_or_lg(), ControlSize::Sm);
        assert_eq!(ControlSize::Xl.sm_or_lg(), ControlSize::Lg);
        assert_eq!(ControlSize::Lg.icon_size(), IconSize::Md);
    }
}
