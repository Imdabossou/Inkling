# Building Inkling

## Requirements

- Rust (stable, edition 2024)
- Or just Docker

## Run from source

```sh
cargo run --release
# open http://127.0.0.1:8080
```

## Run with Docker

```sh
docker compose up --build
# open http://localhost:8080
```

The image is a static musl binary on `distroless/static`, runs as a non-root user and needs no volume: all game state lives in memory. It works with a read-only root filesystem and all capabilities dropped.

## Tests

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## Configuration

All settings are environment variables.

| Variable | Default | Meaning |
| --- | --- | --- |
| `INKLING_BIND` | `127.0.0.1:8080` (`0.0.0.0:8080` in the image) | Address and port to listen on |
| `INKLING_REAL_IP_HEADER` | unset | Header holding the client's real IP when behind a reverse proxy or tunnel, e.g. `CF-Connecting-IP` or `X-Forwarded-For`. Only set this if the proxy always overwrites it |
| `INKLING_MAX_PER_IP` | `12` | Open game connections allowed per client IP |
| `INKLING_MAX_CONNECTIONS` | `4000` | Open game connections in total |
| `INKLING_MAX_ROOMS` | `1000` | Rooms open at once |
| `RUST_LOG` | `inkling=info` | Log filter |

Behind a reverse proxy, WebSockets must be passed through on `/ws`. `GET /healthz` answers `ok`, and `inkling healthcheck` checks it from inside the container.

## Source layout

| Path | What |
| --- | --- |
| `src/main.rs` | HTTP server, static files, WebSocket connections, rate limits |
| `src/registry.rs` | Open rooms, public matchmaking, connection limits |
| `src/room.rs` | One room's game: turns, timers, hints, scoring, chat, kicks |
| `src/protocol.rs` | JSON messages and drawing operations |
| `src/words.rs` | Word list, guess checking, hint masks |
| `words/en.txt` | Built-in word list, one per line |
| `web/` | Browser client (plain HTML, CSS and JavaScript, embedded in the binary) |

## Good to know

- Each room is one Tokio task that owns its state; connections send it commands over a channel. Nothing is shared between rooms.
- The canvas is a logical 800×600. Drawing is sent as polylines and fills with a stroke id, so undo removes the last stroke on every screen. Fills run in each browser.
- The server checks every message: only the drawer can draw, ops are clamped to the canvas, chat is rate limited, and each turn's drawing is capped.
- A player who drops keeps their seat and score for 20 seconds, so a page refresh rejoins the same game.
- Guessers only ever receive the masked word. The word reaches a player only when they draw it, guess it, or the turn ends.
