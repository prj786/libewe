//! ewe Hello: the smallest ewe app — a window, a line of text, a button.
//! `cargo run -p example-hello`; `ewe-hello --version` prints JSON.
//! (A real app keeps its words in a catalogue: see `examples/notes`.)

use ewe::app::{App, Core};
use ewe::prelude::*;
use ewe::widget::{button, column, header_bar, window};

struct Hello {
    waves: u32,
}

#[derive(Debug, Clone)]
enum Message {
    Wave,
}

impl App for Hello {
    type Message = Message;
    const ID: &'static str = "ewe-hello";
    const NAME: &'static str = "ewe Hello";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    fn init(_core: &Core) -> (Self, Task<Message>) {
        (Hello { waves: 0 }, Task::none())
    }

    fn update(&mut self, _core: &Core, Message::Wave: Message) -> Task<Message> {
        self.waves += 1;
        Task::none()
    }

    fn view<'a>(&'a self, _core: &'a Core) -> Element<'a, Message> {
        let s = ewe::theme::tokens().size; // every size from the tokens
        let greeting = heading(format!("Hello, {} waves", self.waves));
        let wave = button("Wave").primary().on_press(Message::Wave);
        window(header_bar(Self::NAME), column![greeting, wave].spacing(s.space_md).padding(s.space_lg))
    }
}

fn main() -> ewe::iced::Result {
    ewe::app::run::<Hello>()
}
