//! Who answers the player: the `claude` program that this game starts, or any other agent that
//! asks for messages with `playtest_wait`. The latter goes first, because someone started it.

use std::collections::VecDeque;

pub struct Message {
    /// The player's words, or what the game reports by itself.
    pub text: String,
    pub from_player: bool,
    /// What was going on, in lines.
    pub moment: String,
    pub picture: Option<u64>,
    pub png: Option<Vec<u8>>,
    /// Time of sending.
    pub t: f64,
}

impl Message {
    pub fn body(&self) -> String {
        let who = if self.from_player { "player" } else { "game" };
        format!("<{who}>\n{}\n</{who}>\n<moment>\n{}\n</moment>", self.text, self.moment)
    }
    /// A picture is still being made; do not wait long for it.
    pub fn ready(&self, t: f64) -> bool {
        self.picture.is_none() || self.png.is_some() || t - self.t > 1.5
    }
}

#[derive(Default)]
pub struct Link {
    pub queue: VecDeque<Message>,
    /// What the partner does right now, as in "Claude is ...".
    pub busy: Option<String>,
    /// Shown with a button to try again.
    pub trouble: Option<String>,
    /// What helps is to sign in, so there is a button for it.
    pub signed_out: bool,
    /// Automatic error reports since the player last wrote.
    pub reports: u32,
    /// Time of the last message.
    pub last: f64,
    /// When another agent last asked for messages, and last did anything.
    pub asked: Option<f64>,
    pub seen: Option<f64>,
    #[cfg(not(target_arch = "wasm32"))]
    pub claude: Claude,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
pub struct Claude {
    pub process: Option<super::claude::ClaudeProcess>,
    /// Conversation to resume after a crash.
    pub session: Option<String>,
    /// Sent and not answered yet.
    pub sent: Vec<Message>,
    /// Times of recent crashes.
    pub crashes: Vec<f64>,
    /// Messages of the player that it has got.
    pub talked: usize,
    /// The player signs in, in the browser.
    pub sign_in: Option<super::claude::SignIn>,
    /// The player pressed Stop.
    pub stopping: bool,
}

impl Link {
    /// Another agent waits for messages, or works on one.
    pub fn guest(&self, t: f64) -> bool {
        self.asked.is_some_and(|a| t - a < 1.0) || self.seen.is_some_and(|a| t - a < 600.0)
    }
}
