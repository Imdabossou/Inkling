# <img src="docs/icon.svg" width="36" align="top" alt=""> Inkling

A free multiplayer draw-and-guess game for the browser. One player draws, everyone else races to guess the word.

No account, no ads, no tracking. Pick a name and play with strangers, or make a private room for friends.

<p>
  <img src="docs/screenshots/game-light.png" width="420" alt="Guessing a word while another player draws">
  <img src="docs/screenshots/lobby-dark.png" width="420" alt="Private room settings in the dark theme">
  <img src="docs/screenshots/game-over.png" width="420" alt="The podium at the end of a game">
  <img src="docs/screenshots/phone.png" width="150" alt="The game on a phone">
</p>

## Features

- **Play with anyone** in public rooms that start on their own, or **invite friends** with a link
- **Room settings**: rounds, draw time, max players, word choices, letter hints
- **Your own words**: add custom words, or play with nothing else
- **Proper drawing tools**: 26 colours, four brush sizes, eraser, fill and undo
- **Fair play**: close-guess hints, vote kick, and the drawer can't type the word
- **Works on phones**, rejoins after a refresh, and follows your light or dark theme

## Play

Inkling runs as a single small server. Start it with Docker (`docker compose up --build`) or from source, then open it in a browser. See [BUILDING.md](BUILDING.md).

## Licence

Free and open source under the [GNU AGPL v3 or later](LICENSE). Want to build or host it yourself? See [BUILDING.md](BUILDING.md).
