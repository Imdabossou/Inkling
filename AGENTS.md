# Agent notes

## Commands

- Test: `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`
- Run: `INKLING_BIND=127.0.0.1:8080 cargo run`
- Image: `docker build -t inkling .`

## Conventions

- Branches: work on `development`; `main` only gets tested releases.
- The client is plain JavaScript with no build step and no third-party files. It must stay that way (CSP is `'self'` only, so no inline scripts or styles in HTML).
- Put user text into the page with `textContent`, never `innerHTML`.
- UI is monochrome with light and dark themes (system default plus a remembered override). The palette and correct/close/error colours are the only fixed colours, because they mean something.
- Don't add hosting details (IPs, host names, ports of a real deployment) to the repo.

## Traps

- Anything that reveals the word must go through `Room::sync` rules: guessers get only the mask. Check `StateView.word` and the "secret" chat when changing chat or state.
- Drawing ops from the drawer are not echoed back to the drawer (the client draws locally). Undo and clear follow the same rule, so server and client histories must stay in the same order.
- `Room::run` closes a room when it's empty; a new room is kept for 30 s until its first player joins.

## Testing a game by hand

Open three browser windows (or private windows) on the same server: create a private room in one, join with the invite link in the others, and play a 1-round game with 30 s turns.
