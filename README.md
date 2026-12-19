# Bens Chat

A flexible and powerful chat application that prioritizes extensibility.

Connect your own bots and talk to them like any other contact — an AI bot you message through the app, or a plain proxy bot that relays WhatsApp and Google Messages conversations into one inbox.

**Try it:** [bens-chat.team-stingray.com](https://bens-chat.team-stingray.com/)

## Why does this exist?

For many users, messages are scattered across apps, and every AI tool wants its own interface. I wanted one place where a conversation is a conversation — whether the other side is a person, an AI, or a proxy standing in for WhatsApp or Google Messages.

Building that meant solving the unglamorous integration problems: normalizing messages from sources I don't control, designing a bot interface that is as simple as possible for users to hook into, and running the whole thing reliably myself on a VPS.

## Installation / usage

This can be used via the web or by downloading the CLI (recommended for power users).

### Web

Go to [bens-chat.team-stingray.com](https://bens-chat.team-stingray.com/) and create an account.

### CLI

With Cargo:

```bash
cargo install bens-chat-cli
```

On Windows, download and run the exe from [`chat-cli/bens-chat-cli.exe`](https://github.com/max-gaspers-scott/bens_chat/blob/main/chat-cli/bens-chat-cli.exe).

## How it works

```
   WhatsApp ──► proxy bot ──┐
                            │
Google Messages ──► proxy bot ──►  Bens Chat backend  ──►  web app
                            │      (Rust + PostgreSQL)  ──►  CLI
        AI bot ─────────────┘
        your bot ───────────┘
```

- **Backend** — Axum HTTP + socket.io server in Rust, backed by PostgreSQL. Messages form a tree: every message has a parent, and a "chat" is a parent node plus its children, with access controlled through a participants table. That schema was chosen for flexibility and performance as conversations, participants, and bots nest.
- **Shared crate** — `bens-chat-shared` holds the types that cross the backend/client boundary (`User`, `Message`, `SendableContent`) and the `Bot` API third parties build against. Message content is generic: the backend keeps it as raw JSONB from Postgres, while clients deserialize it into a typed enum (text, title, image, even a Connect 4 board).
- **Bots** — first-class participants. A bot connects, receives messages, and replies; whether it generates those replies with AI or forwards them to another messaging app is up to the bot.
- **Clients** — a web app and a CLI, both talking to the same backend.
- **Deployment** — Docker Compose; the live instance is self-hosted and operated by me.

## Write a bot

Bots are written against the `bens-chat-shared` crate. The smallest bot is a name and a callback — this is the real example from [`shared/examples/bot.rs`](shared/examples/bot.rs):

```rust
use bens_chat_shared::{Bot, Message};

fn main() {
    let b = Bot::new(String::from("test0"));
    b.no_responce(|msg: Message| {
        println!("{}: {}", msg.sender_name, msg.content);
    });
}
```

Under the hood, the bot logs in, connects over socket.io, and receives every new message in its chats through your callback. It reconnects automatically with a fresh auth token, so a bot can run unattended as a long-lived proxy or AI participant. Set `BOT_PASSWORD` for the bot account's password, and `BENS_CHAT_URL` if you're pointing at your own instance instead of the live one.

From that callback, a bot can do anything: call an AI model and reply, or forward the message into WhatsApp/Google Messages and relay the response back. The chat app doesn't care which — that's the point.

## Run it yourself

The stack is Rust + PostgreSQL + Docker Compose.

```bash
git clone https://github.com/max-gaspers-scott/bens_chat.git
cd bens_chat
cp .env.example .env   # fill in your values
docker compose up
```

Compose brings up PostgreSQL, RustFS (S3-compatible storage for uploads), and the app, which serves the web client and API on `http://localhost:9821`. At minimum, set real values in `.env` for the database credentials, `JWT_SECRET`, the RustFS/MinIO keys, and `CORS_ALLOWED_ORIGINS` for your deployment's public URL. See [`.env.example`](.env.example) for the full list, including the Cloudflare Tunnel production notes.

## Contributing

Pull requests are welcome. For major changes, please open an issue first to discuss what you would like to change.

## Licence

**[Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0)**

Built with ❤️ by Max Gaspers Scott. Made with the [auto-rust project](https://github.com/max-gaspers-scott/auto-rust).

