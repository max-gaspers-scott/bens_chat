//! bens chat shared
//! Use it but build yoru own frontend for bens chat or make a bot that uses it
//!
//! enjoy!
use std::env;

use reqwest::{self};
use serde::{Deserialize, Serialize};
use serde_json::json;
//for bot
use futures_util::FutureExt;
use rust_socketio::Payload;
use rust_socketio::asynchronous::ClientBuilder;

use std::sync::mpsc;
use std::time::Duration;

// ---------------------------------------------------------------------------
// User
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "db", derive(sqlx::FromRow))]
pub struct User {
    pub name: String,
    pub phone_number: Option<String>,
    pub email: Option<String>,
    pub password_hash: String,
}

// ---------------------------------------------------------------------------
// Message
// ---------------------------------------------------------------------------

/// A message row. `C` is the content type:
///   - backend uses `serde_json::Value` (raw JSONB from the DB)
///   - CLI uses `SendableContent` (typed, deserialized variant)
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "db", derive(sqlx::FromRow))]
pub struct Message<C = serde_json::Value> {
    #[serde(default)]
    pub message_id: uuid::Uuid,
    pub sender_name: String,
    pub parent_id: Option<uuid::Uuid>,
    pub content: C,
    #[serde(default)]
    pub sent_at: chrono::DateTime<chrono::Utc>,
}
const DEFAULT_BASE_URL: &str = "https://bens-chat.team-stingray.com";
pub fn base_url() -> String {
    std::env::var("BENS_CHAT_URL").unwrap_or_else(|_| DEFAULT_BASE_URL.to_string())
}

/// The response body from `POST /messages`:
/// `{"res": "success", "data": <Message>}` on success,
/// `{"res": "error: ..."}` on failure.
#[derive(Debug, Deserialize)]
struct PostMessageResponse {
    res: String,
    data: Option<Message>,
}

/// The body sent from the CLI when posting a new message.
#[derive(Debug, Serialize, Deserialize)]
pub struct SendMessage {
    pub sender_name: String,
    pub parent_id: Option<uuid::Uuid>,
    pub content: serde_json::Value,
    pub token: String,
}

impl SendMessage {
    pub async fn send(&self) -> Result<uuid::Uuid, Box<dyn std::error::Error + Send + Sync>> {
        let client = reqwest::Client::new();

        let url = format!("{}/messages", base_url());
        let responce = client
            .post(url)
            .json(self)
            .bearer_auth(&self.token)
            .send()
            .await?
            .error_for_status()?;
        let parsed_res = responce.json::<PostMessageResponse>().await?;
        match parsed_res.data {
            Some(message) if parsed_res.res == "success" => Ok(message.message_id),
            _ => Err(format!("failed to send message: {}", parsed_res.res).into()),
        }
    }
    // love curry
    pub fn make_send_message_creater(
        parent_id: uuid::Uuid,
        login: &LoginPayload,
    ) -> impl Fn(serde_json::Value) -> SendMessage {
        move |content: serde_json::Value| SendMessage {
            sender_name: login.username.to_string(),
            parent_id: Some(parent_id),
            content,
            token: login.token.to_string(),
        }
    }
}

// ---------------------------------------------------------------------------
// Note
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "db", derive(sqlx::FromRow))]
pub struct Note {
    pub note_id: uuid::Uuid,
    pub text: String,
    pub refers_to_user_name: Option<String>,
    pub created_by_user_name: String,
    pub contact_name: String,
}

// ---------------------------------------------------------------------------
// SendableContent — the typed variants that can live inside Message.content
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SendableContent {
    Img(ImgMessage),
    Text(TextMessage),
    Title(TitleMessage),
    Con4(Connect4),
    Unsuportad(UnsuportedMsg),
}

impl SendableContent {
    pub fn get_content(&self) -> String {
        match self {
            Self::Text(t) => t.text.clone(),
            Self::Img(i) => i.url.clone(),
            Self::Title(t) => t.title.clone(),
            Self::Con4(b) => b.name.clone(),
            Self::Unsuportad(_u) => "unsuported message".to_string(),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct TextMessage {
    pub text: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct TitleMessage {
    pub title: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ImgMessage {
    pub url: String,
}

// ---------------------------------------------------------------------------
// U
// ---------------------------------------------------------------------------
#[derive(Debug, Serialize, Deserialize)]
pub struct UnsuportedMsg {}

// ---------------------------------------------------------------------------
// Connect4
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Connect4 {
    pub turn: Chip,
    #[serde(default)]
    pub player1: String,
    #[serde(default)]
    pub player2: String,
    pub name: String,
    pub grid: Vec<Col>,
    pub winner: Winner,
}

impl Connect4 {
    pub fn new(name: String, player1: String, player2: String) -> Connect4 {
        let board = vec![Col::new(); 7];
        Connect4 {
            name,
            player1: player1.clone(),
            player2,
            grid: board,
            turn: Chip::Red,
            winner: Winner::GameStillGoing,
        }
    }
    fn switch_turn(self) -> Connect4 {
        let _new_board = self.clone();
        let new_turn = match self.turn {
            Chip::Red => Chip::Yellow,
            Chip::Yellow => Chip::Red,
        };
        Connect4 {
            turn: new_turn,
            ..self
        }
    }

    // Helper to check for 4 consecutive chips in a given direction
    fn check_direction(&self, r: usize, c: usize, dr: isize, dc: isize) -> bool {
        let current_chip = match self.grid.get(c).and_then(|col| col.row.get(r)) {
            Some(chip) => chip,
            None => return false,
        };

        let mut count = 0;
        // Check in one direction (e.g., right, up, diagonal)
        for i in 0..4 {
            let new_r = r as isize + i * dr;
            let new_c = c as isize + i * dc;

            if new_r < 0 || new_c < 0 || new_c >= self.grid.len() as isize {
                break; // Out of bounds
            }
            let new_r = new_r as usize;
            let new_c = new_c as usize;

            if let Some(col) = self.grid.get(new_c) {
                if let Some(chip) = col.row.get(new_r) {
                    if chip == current_chip {
                        count += 1;
                    } else {
                        break; // Chips don't match
                    }
                } else {
                    break; // Out of bounds in row
                }
            } else {
                break; // Out of bounds in column
            }
        }
        if count >= 4 {
            return true;
        }

        // Check in the opposite direction (e.g., left, down, opposite diagonal)
        count = 0;
        for i in 1..4 {
            let new_r = r as isize - i * dr;
            let new_c = c as isize - i * dc;

            if new_r < 0 || new_c < 0 || new_c >= self.grid.len() as isize {
                break; // Out of bounds
            }
            let new_r = new_r as usize;
            let new_c = new_c as usize;

            if let Some(col) = self.grid.get(new_c) {
                if let Some(chip) = col.row.get(new_r) {
                    if chip == current_chip {
                        count += 1;
                    } else {
                        break; // Chips don't match
                    }
                } else {
                    break; // Out of bounds in row
                }
            } else {
                break; // Out of bounds in column
            }
        }
        count >= 3 // If initial chip + 3 in opposite direction == 4
    }

    // Checks for a win condition after a chip is dropped at (r, c)
    pub fn is_winner(&self, r: usize, c: usize) -> bool {
        // Check horizontal
        if self.check_direction(r, c, 0, 1) {
            return true;
        }
        // Check vertical
        if self.check_direction(r, c, 1, 0) {
            return true;
        }
        // Check diagonal (top-left to bottom-right)
        if self.check_direction(r, c, 1, 1) {
            return true;
        }
        // Check diagonal (top-right to bottom-left)
        if self.check_direction(r, c, 1, -1) {
            return true;
        }

        false
    }

    pub fn update(&self, pos: usize, player_name: String) -> Connect4 {
        let player_name = player_name.clone();
        let mut new_stat = self.clone();
        let is_plaer1 = player_name == new_stat.player1;
        let players_color = if is_plaer1 { Chip::Red } else { Chip::Yellow };
        let can_play = players_color == new_stat.turn;
        println!("player name: {player_name}");
        println!("plaery1: {:?}", self.player1);
        println!("player collor: {:?}", players_color);
        println!("can play: {can_play}");

        let t = match self.turn {
            Chip::Red => "red",
            Chip::Yellow => "yello",
        };
        if !can_play {
            return new_stat;
        }
        println!("current turn: {t}");
        new_stat.grid[pos].row.push(new_stat.turn.clone());
        let r = new_stat.grid[pos].row.len() - 1; // Correct row index

        if new_stat.is_winner(r, pos) {
            if is_plaer1 {
                new_stat.winner = Winner::Player1;
            } else {
                new_stat.winner = Winner::Player2;
            }
        }
        new_stat.switch_turn()
    }
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Col {
    pub row: Vec<Chip>,
}

impl Col {
    pub fn new() -> Col {
        Col { row: Vec::new() }
    }
    pub fn new_start(chip: Chip) -> Col {
        Col { row: vec![chip] }
    }
}

impl Default for Col {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub enum Winner {
    Player1,
    Player2,
    GameStillGoing,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub enum Chip {
    Red,
    Yellow,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Position {
    pub content: usize,
}

// password should  from env var
pub struct Bot {
    pub name: String,
}

// const BASE_URL: &str = "https://bens-chat.team-stingray.com";
// pub const BASE_URL: &str = "http://localhost:9821";
/// Username the bot logs in as (and joins chats as).
#[derive(Deserialize)]
struct LoginResponse {
    payload: LoginPayload,
    status: String,
}
#[derive(Clone, Deserialize, Debug)]
pub struct LoginPayload {
    pub token: String,
    pub username: String,
}

/// Uses a blocking client, so call it outside of an async runtime
/// (or via `spawn_blocking`). Panics if login fails.
pub fn login_token(name: &String, password: &String) -> String {
    let url = format!("{}/auth/login", base_url());
    let payload = serde_json::json!({
        "username": name,
        "password": password,
    });

    let client = reqwest::blocking::Client::new();

    let res = match client.post(url).json(&payload).send() {
        Ok(res) => res,
        Err(e) => {
            println!("Network or request error: {e}. Please try again.");
            panic!();
        }
    };

    let text = match res.text() {
        Ok(text) => text,
        Err(e) => {
            println!("Failed to read response: {e}. Please try again.");
            panic!();
        }
    };

    let data: LoginResponse = match serde_json::from_str(&text) {
        Ok(data) => data,
        Err(e) => {
            println!("Could not parse login response ({e}). Please try again.");
            panic!();
        }
    };

    if data.status != "success" {
        println!("auth status was not sucsesfull");
        dbg!(data.status);
    }
    let user_info = data.payload;
    user_info.token
}
pub fn try_login_token(name: &str, password: &str) -> Result<String, String> {
    let url = format!("{}/auth/login", base_url());
    let payload = json!({ "username": name, "password": password });
    let text = reqwest::blocking::Client::new()
        .post(url)
        .json(&payload)
        .send()
        .and_then(|r| r.text())
        .map_err(|e| format!("login request failed: {e}"))?;
    let data: LoginResponse =
        serde_json::from_str(&text).map_err(|e| format!("bad login response: {e}"))?;
    if data.status != "success" {
        return Err(format!("login status: {}", data.status));
    }
    Ok(data.payload.token)
}
impl Bot {
    pub fn new(name: String) -> Bot {
        Bot { name }
    }
    pub fn no_responce<F>(self, udf: F)
    where
        F: Fn(Message) + Send + 'static,
    {
        // The async socket.io client is used because the sync one in
        // rust_socketio 0.6.0 leaks a busy-polling thread on every
        // disconnect (its poll iterator never ends once the engine closes).
        // The async client's polling task ends cleanly on disconnect.
        //
        // The socket lives on a small private runtime; events are forwarded
        // over a channel so `udf` runs on this plain thread, where blocking
        // calls (e.g. reqwest::blocking) are safe.
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("failed to build tokio runtime for bot socket");
        let password = env::var("BOT_PASSWORD").unwrap_or_else(|_| "aaa".to_string());

        enum Event {
            Msg(Message),
            Dead,
        }

        loop {
            // Fresh token on every (re)connect, so an expired JWT isn't reused.
            let token = match try_login_token(&self.name, &password) {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("bot login failed: {e}; retrying in 3s");
                    std::thread::sleep(Duration::from_secs(3));
                    continue;
                }
            };

            let (tx, rx) = mpsc::channel::<Event>();
            let msg_tx = tx.clone();
            let close_tx = tx.clone();
            let err_tx = tx;

            let socket = rt.block_on(
                ClientBuilder::new(base_url())
                    .namespace("/")
                    .auth(json!({ "token": token }))
                    .reconnect(false) // we reconnect ourselves
                    .on("new_message", move |payload: Payload, _s| {
                        if let Payload::Text(values) = payload {
                            for v in values {
                                match serde_json::from_value::<Message>(v["data"].clone()) {
                                    Ok(m) => {
                                        let _ = msg_tx.send(Event::Msg(m));
                                    }
                                    Err(e) => eprintln!("bad new_message payload: {e}"),
                                }
                            }
                        }
                        async {}.boxed()
                    })
                    .on("close", move |_, _| {
                        let _ = close_tx.send(Event::Dead);
                        async {}.boxed()
                    })
                    .on("error", move |err, _| {
                        eprintln!("socket error: {err:#?}");
                        let _ = err_tx.send(Event::Dead);
                        async {}.boxed()
                    })
                    .connect(),
            );

            match socket {
                Ok(socket) => {
                    eprintln!("bot socket connected as {}", self.name);
                    // Handle messages until close/error fires (or every
                    // sender is gone, which also means the socket is dead).
                    while let Ok(Event::Msg(m)) = rx.recv() {
                        udf(m);
                    }
                    // Ends the client's polling task; the socket and its
                    // callbacks are dropped at the end of this scope.
                    let _ = rt.block_on(socket.disconnect());
                    eprintln!("bot socket lost; reconnecting in 3s");
                }
                Err(e) => eprintln!("bot connect failed: {e}; retrying in 3s"),
            }
            std::thread::sleep(Duration::from_secs(3));
        }
    }
}
