//! About page and dialog. No card of its own: the app icon at `icon-4xl` is
//! the Icon card's "About page" size; the rest is the Empty state's centred
//! column, Links ("links read as destinations") and a secondary sm Button;
//! the dialog form is a Dialog (md).
//!
//! ```ignore
//! use ewe::widget::about;
//! about("ewe Files", env!("CARGO_PKG_VERSION"))
//!     .icon("ewe-files")                                   // desktop id or icon name
//!     .description("Files and folders, on this computer and in your account.")
//!     .link("Website", Msg::Open(WEBSITE))
//!     .link("Report an issue", Msg::Open(ISSUES))
//!     .credit("Design", ["The ewe design team"])
//!     .license("GPL-3.0-or-later", Msg::Open(GPL_URL))
//!     .on_copy(Msg::CopyDebug)                             // gets the debug text: put it on the clipboard
//! // as a dialog over the app:
//! modal(view, self.about.then(|| about(..).dialog(Msg::CloseAbout)))
//! ```
//!
//! "Copy debug info" hands [`About::on_copy`] the text of [`debug_info`]:
//! the app and its version, libewe, iced, the scheme, the language, the
//! desktop and the OS — what a bug report needs, nothing personal. The
//! licence defaults to `GPL-3.0-or-later`, libewe's own.

use std::sync::OnceLock;

use iced::widget::{Column, Row, column, container, text};
use iced::{Alignment, Length, Padding};

use crate::Element;
use crate::icon::IconSize;
use crate::theme::{self, Text as TextClass};
use crate::typography::{Type, apply};
use crate::widget::app_icon::app_icon;
use crate::widget::button::{ControlSize, button};
use crate::widget::dialog::{Dialog, dialog};
use crate::widget::link::link;

/// The iced release libewe is built on (the workspace pins `iced = "0.14"`).
pub const ICED_VERSION: &str = "0.14";

/// The licence an ewe app ships under unless it says otherwise.
pub const DEFAULT_LICENSE: &str = "GPL-3.0-or-later";

/// An About page. Build with [`about`].
pub struct About<'a, Message> {
    name: String,
    version: String,
    icon: Option<String>,
    description: Option<String>,
    links: Vec<(String, Message)>,
    credits: Vec<(String, Vec<String>)>,
    license: (String, Option<Message>),
    extra: Vec<String>,
    on_copy: Option<Box<dyn Fn(String) -> Message + 'a>>,
}

/// About `name` at `version`.
pub fn about<'a, Message>(name: impl Into<String>, version: impl Into<String>) -> About<'a, Message> {
    About {
        name: name.into(),
        version: version.into(),
        icon: None,
        description: None,
        links: Vec::new(),
        credits: Vec::new(),
        license: (DEFAULT_LICENSE.to_string(), None),
        extra: Vec::new(),
        on_copy: None,
    }
}

impl<'a, Message: Clone + 'a> About<'a, Message> {
    /// The app's icon: its desktop file id or icon name (`icon-4xl`).
    pub fn icon(mut self, name: impl Into<String>) -> Self {
        self.icon = Some(name.into());
        self
    }
    /// One sentence: what the app is for.
    pub fn description(mut self, d: impl Into<String>) -> Self {
        self.description = Some(d.into());
        self
    }
    /// A link under the description ("Website", "Report an issue"); opening
    /// it is the app's (`ewe::desktop::open`).
    pub fn link(mut self, label: impl Into<String>, message: Message) -> Self {
        self.links.push((label.into(), message));
        self
    }
    /// A credits line: a role and the people in it.
    pub fn credit<S: Into<String>>(mut self, role: impl Into<String>, names: impl IntoIterator<Item = S>) -> Self {
        self.credits.push((role.into(), names.into_iter().map(Into::into).collect()));
        self
    }
    /// The licence (an SPDX id) and what pressing it does (open its text).
    pub fn license(mut self, spdx: impl Into<String>, message: Message) -> Self {
        self.license = (spdx.into(), Some(message));
        self
    }
    /// One more line for the debug info ("Sync: signed in").
    pub fn debug_line(mut self, line: impl Into<String>) -> Self {
        self.extra.push(line.into());
        self
    }
    /// "Copy debug info" was pressed: the text to put on the clipboard.
    /// Without it the button is not shown.
    pub fn on_copy(mut self, f: impl Fn(String) -> Message + 'a) -> Self {
        self.on_copy = Some(Box::new(f));
        self
    }

    /// The same content in a dialog ("About ewe Files") with a close button.
    pub fn dialog(self, on_close: Message) -> Dialog<'a, Message> {
        let title = crate::tr!("libewe-about", app = self.name.clone());
        dialog(title).push(self).on_close(on_close).close_button(true)
    }
}

fn os_name() -> &'static str {
    static NAME: OnceLock<String> = OnceLock::new();
    NAME.get_or_init(|| {
        let text = std::fs::read_to_string("/etc/os-release")
            .or_else(|_| std::fs::read_to_string("/usr/lib/os-release"))
            .unwrap_or_default();
        text.lines()
            .find_map(|l| l.strip_prefix("PRETTY_NAME="))
            .map(|v| v.trim_matches('"').to_string())
            .unwrap_or_else(|| "Linux".to_string())
    })
}

/// The debug text "Copy debug info" copies: one fact per line.
pub fn debug_info(name: &str, version: &str, extra: &[String]) -> String {
    let t = theme::tokens();
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_else(|_| "unknown".into());
    let mode = if t.mode.is_dark() { "dark" } else { "light" };
    let mut lines = vec![
        format!("{name} {version}"),
        format!("libewe {}", crate::app::TOOLKIT_VERSION),
        format!("iced {ICED_VERSION}"),
        format!("Scheme: {} ({mode})", t.scheme.name),
        format!("Language: {}", crate::i18n::language()),
        format!("Desktop: {desktop}"),
        format!("OS: {}", os_name()),
    ];
    lines.extend(extra.iter().cloned());
    lines.join("\n")
}

impl<'a, Message: Clone + 'a> From<About<'a, Message>> for Element<'a, Message> {
    fn from(a: About<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let centred = |e: Element<'a, Message>| container(e).center_x(Length::Fill);
        let mut col = Column::new().spacing(s.space_s).align_x(Alignment::Center).width(Length::Fill);
        if let Some(i) = &a.icon {
            col = col.push(
                container(app_icon(i.clone()).size(IconSize::Huge))
                    .padding(Padding { bottom: s.space_xs, ..Padding::ZERO }),
            );
        }
        col = col.push(apply(text(a.name.clone()), Type::H2).class(TextClass::Primary).align_x(Alignment::Center));
        col = col.push(apply(text(a.version.clone()), Type::Mono).class(TextClass::Muted));
        if let Some(d) = a.description {
            col = col.push(
                container(
                    apply(text(d), Type::Body)
                        .class(TextClass::Secondary)
                        .align_x(Alignment::Center)
                        .width(Length::Fill),
                )
                .max_width(9.0 * s.control_md),
            );
        }
        if !a.links.is_empty() {
            let links =
                Row::with_children(a.links.into_iter().map(|(label, m)| link(label).external().on_press(m).into()))
                    .spacing(s.space_md)
                    .align_y(Alignment::Center);
            col = col.push(container(links).padding(Padding { top: s.space_xs, ..Padding::ZERO }));
        }
        let mut facts = Column::new().spacing(s.space_s).align_x(Alignment::Center).width(Length::Fill);
        for (role, names) in a.credits {
            facts = facts.push(
                column![
                    apply(text(role), Type::Caption).class(TextClass::Muted),
                    apply(text(names.join(", ")), Type::Body).class(TextClass::Primary).align_x(Alignment::Center),
                ]
                .spacing(s.space_xxs)
                .align_x(Alignment::Center),
            );
        }
        let (spdx, on_license) = a.license;
        let license: Element<'a, Message> = match on_license {
            Some(m) => link(spdx).quiet().on_press(m).into(),
            None => apply(text(spdx), Type::Body).class(TextClass::Primary).into(),
        };
        facts = facts.push(
            column![apply(text(crate::tr!("libewe-about-license")), Type::Caption).class(TextClass::Muted), license]
                .spacing(s.space_xxs)
                .align_x(Alignment::Center),
        );
        col = col.push(container(facts).padding(Padding { top: s.space_md, ..Padding::ZERO }));
        if let Some(f) = a.on_copy {
            let info = debug_info(&a.name, &a.version, &a.extra);
            col = col.push(
                container(
                    button(crate::tr!("libewe-copy-debug-info")).icon("copy").size(ControlSize::Sm).on_press(f(info)),
                )
                .padding(Padding { top: s.space_s, ..Padding::ZERO }),
            );
        }
        centred(container(col).padding(Padding::from([s.space_lg, s.space_md])).into()).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_iced_version_matches_the_workspace() {
        let manifest = include_str!("../../../../Cargo.toml");
        assert!(
            manifest.lines().any(|l| l.starts_with("iced =") && l.contains(&format!("\"{ICED_VERSION}\""))),
            "update ICED_VERSION with the workspace's iced"
        );
    }

    #[test]
    fn debug_info_names_the_stack() {
        let info = debug_info("ewe Files", "0.4.1", &["Sync: off".to_string()]);
        let lines: Vec<&str> = info.lines().collect();
        assert_eq!(lines[0], "ewe Files 0.4.1");
        assert!(lines[1].starts_with("libewe "));
        assert_eq!(lines[2], format!("iced {ICED_VERSION}"));
        assert!(lines.iter().any(|l| l.starts_with("Scheme: ")));
        assert_eq!(*lines.last().unwrap(), "Sync: off");
    }
}
