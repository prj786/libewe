//! Form controls (work in progress).

use ewe::app::Core;
use ewe::prelude::*;
use ewe::widget::page;

use crate::{Gallery, Message};

pub fn demo(_g: &mut Gallery) {}

pub fn after_text(_g: &mut Gallery, _key: &'static str) {}

pub fn view<'a>(_g: &'a Gallery, _core: &'a Core) -> Element<'a, Message> {
    page().title("Form controls").into()
}
