# Contributing to Inkling

Thanks for helping! A few things to know first.

- **Security comes first.** Inkling is meant to run on the public internet. The server must check every message from a browser, keep its limits (message size, rate, drawing per turn, connections per IP), and never send the word to a guesser early. Read [AGENTS.md](AGENTS.md) for the rules.
- **Branches:** open pull requests against `development`. `main` only gets tested releases.
- **Checks:** `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` must pass, and the Docker image must build. Please also play a short game in a few browser windows if you changed the game or the client.
- **No build step for the client.** Keep `web/` plain HTML, CSS and JavaScript with no third-party files.
- **Word lists:** new words should be things you can draw, one per line in `words/en.txt`.
- **Licence:** contributions are accepted under the project's licence (AGPL-3.0-or-later). Third-party code must be AGPL-compatible.
- **Security issues:** please report them privately, see [SECURITY.md](SECURITY.md).
