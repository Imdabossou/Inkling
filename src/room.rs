//! One game room: an actor task that owns all room state.
//!
//! Connections talk to it through [`RoomCmd`]s; it answers through each
//! player's outgoing channel. A 250 ms tick drives timers, hints and the
//! clean-up of players who dropped and never came back.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use axum::extract::ws::Utf8Bytes;
use rand::Rng;
use rand::seq::{IndexedRandom, SliceRandom};
use tokio::sync::{mpsc, oneshot};

use crate::protocol::{ClientMsg, DrawOp, JoinReq, PlayerView, ServerMsg, Settings, StateView};
use crate::registry::{Registry, RoomShared};
use crate::words;

pub type Out = mpsc::Sender<Utf8Bytes>;

pub enum RoomCmd {
    Join {
        conn: u64,
        req: JoinReq,
        out: Out,
        reply: oneshot::Sender<Result<(), String>>,
    },
    Msg {
        conn: u64,
        msg: ClientMsg,
    },
    Leave {
        conn: u64,
    },
}

const MAX_NAME_CHARS: usize = 20;
const MAX_CHAT_CHARS: usize = 100;
const CHOOSE_TIME: Duration = Duration::from_secs(15);
const TURN_END_TIME: Duration = Duration::from_secs(6);
const GAME_END_TIME: Duration = Duration::from_secs(12);
const PUBLIC_START_DELAY: Duration = Duration::from_secs(12);
const RECONNECT_GRACE: Duration = Duration::from_secs(20);
const CHAT_WINDOW: Duration = Duration::from_secs(3);
const CHAT_MAX_IN_WINDOW: usize = 5;
/// Cap on stored drawing per turn, so a room can't grow without bound.
const MAX_HISTORY_POINTS: usize = 150_000;

struct Conn {
    id: u64,
    out: Out,
}

struct Player {
    id: u32,
    token: String,
    name: String,
    avatar: [u8; 3],
    score: i32,
    guessed: bool,
    conn: Option<Conn>,
    gone_since: Option<Instant>,
    chat_times: VecDeque<Instant>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Lobby,
    Choosing,
    Drawing,
    TurnEnd,
    GameEnd,
}

impl Phase {
    fn name(self) -> &'static str {
        match self {
            Phase::Lobby => "lobby",
            Phase::Choosing => "choosing",
            Phase::Drawing => "drawing",
            Phase::TurnEnd => "turn_end",
            Phase::GameEnd => "game_end",
        }
    }

    fn in_game(self) -> bool {
        matches!(self, Phase::Choosing | Phase::Drawing | Phase::TurnEnd)
    }
}

pub struct Room {
    code: String,
    public: bool,
    registry: Arc<Registry>,
    shared: Arc<RoomShared>,
    settings: Settings,
    players: Vec<Player>,
    host: Option<u32>,
    next_id: u32,
    phase: Phase,
    deadline: Option<Instant>,
    round: u32,
    queue: VecDeque<u32>,
    drawer: Option<u32>,
    word: Option<String>,
    choices: Vec<String>,
    revealed: Vec<usize>,
    turn_start: Instant,
    history: Vec<DrawOp>,
    history_points: usize,
    used: HashSet<String>,
    guess_count: usize,
    gains: Vec<(u32, i32)>,
    votes: HashMap<u32, HashSet<u32>>,
    banned: HashSet<String>,
    autostart: Option<Instant>,
    created: Instant,
    ever_joined: bool,
}

/// A room nobody managed to join is closed after this long.
const EMPTY_ROOM_TTL: Duration = Duration::from_secs(30);

impl Room {
    pub fn new(
        code: String,
        public: bool,
        registry: Arc<Registry>,
        shared: Arc<RoomShared>,
    ) -> Room {
        let settings = Settings::default();
        shared.max.store(settings.max_players, Ordering::Relaxed);
        Room {
            code,
            public,
            registry,
            shared,
            settings,
            players: Vec::new(),
            host: None,
            next_id: 1,
            phase: Phase::Lobby,
            deadline: None,
            round: 0,
            queue: VecDeque::new(),
            drawer: None,
            word: None,
            choices: Vec::new(),
            revealed: Vec::new(),
            turn_start: Instant::now(),
            history: Vec::new(),
            history_points: 0,
            used: HashSet::new(),
            guess_count: 0,
            gains: Vec::new(),
            votes: HashMap::new(),
            banned: HashSet::new(),
            autostart: None,
            created: Instant::now(),
            ever_joined: false,
        }
    }

    pub async fn run(mut self, mut rx: mpsc::Receiver<RoomCmd>) {
        let mut tick = tokio::time::interval(Duration::from_millis(250));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                cmd = rx.recv() => match cmd {
                    Some(cmd) => self.handle(cmd),
                    None => break,
                },
                _ = tick.tick() => self.tick(Instant::now()),
            }
            let abandoned = self.ever_joined || self.created.elapsed() > EMPTY_ROOM_TTL;
            if self.players.is_empty() && abandoned && self.registry.remove_if_empty(&self.code) {
                break;
            }
        }
        tracing::debug!(room = %self.code, "room closed");
    }

    fn handle(&mut self, cmd: RoomCmd) {
        match cmd {
            RoomCmd::Join {
                conn,
                req,
                out,
                reply,
            } => {
                let result = self.join(conn, req, out);
                let _ = reply.send(result);
            }
            RoomCmd::Msg { conn, msg } => {
                if let Some(id) = self.player_by_conn(conn) {
                    self.on_msg(id, msg);
                }
            }
            RoomCmd::Leave { conn } => self.on_disconnect(conn),
        }
    }

    // ----- players -----------------------------------------------------

    fn idx(&self, id: u32) -> Option<usize> {
        self.players.iter().position(|p| p.id == id)
    }

    fn player(&self, id: u32) -> Option<&Player> {
        self.players.iter().find(|p| p.id == id)
    }

    fn player_by_conn(&self, conn: u64) -> Option<u32> {
        self.players
            .iter()
            .find(|p| p.conn.as_ref().is_some_and(|c| c.id == conn))
            .map(|p| p.id)
    }

    fn name_of(&self, id: u32) -> String {
        self.player(id).map(|p| p.name.clone()).unwrap_or_default()
    }

    fn update_shared(&self) {
        self.shared
            .players
            .store(self.players.len(), Ordering::Relaxed);
        self.shared
            .max
            .store(self.settings.max_players, Ordering::Relaxed);
    }

    fn join(&mut self, conn: u64, req: JoinReq, out: Out) -> Result<(), String> {
        // Reconnect: same token, same seat, score kept.
        if !req.token.is_empty()
            && let Some(i) = self.players.iter().position(|p| p.token == req.token)
        {
            let p = &mut self.players[i];
            p.conn = Some(Conn { id: conn, out });
            p.gone_since = None;
            let id = p.id;
            self.welcome(id);
            self.sync();
            return Ok(());
        }
        if !req.token.is_empty() && self.banned.contains(&req.token) {
            return Err("You were removed from this room.".into());
        }
        if self.players.len() >= self.settings.max_players {
            return Err("That room is full.".into());
        }

        let id = self.next_id;
        self.next_id += 1;
        let mut name: String = words::clean_text(&req.name)
            .chars()
            .take(MAX_NAME_CHARS)
            .collect();
        name = name.trim().to_string();
        if name.is_empty() {
            name = format!("Player {id}");
        }
        let avatar = [req.avatar[0] % 12, req.avatar[1] % 8, req.avatar[2] % 8];
        let token = new_token();
        self.players.push(Player {
            id,
            token,
            name: name.clone(),
            avatar,
            score: 0,
            guessed: false,
            conn: Some(Conn { id: conn, out }),
            gone_since: None,
            chat_times: VecDeque::new(),
        });
        self.ever_joined = true;
        if !self.public && self.host.is_none() {
            self.host = Some(id);
        }
        if self.phase.in_game() {
            // Late joiners still get a turn this round.
            self.queue.push_back(id);
        }
        self.update_shared();
        self.welcome(id);
        self.info(&format!("{name} joined the room."), "good");
        self.check_autostart();
        self.sync();
        Ok(())
    }

    fn welcome(&mut self, id: u32) {
        let Some(p) = self.player(id) else { return };
        let msg = ServerMsg::Welcome {
            you: id,
            token: &p.token,
            code: &self.code,
        }
        .json();
        self.send_to(id, msg);
        let history = ServerMsg::History { ops: &self.history }.json();
        self.send_to(id, history);
    }

    fn on_disconnect(&mut self, conn: u64) {
        let Some(id) = self.player_by_conn(conn) else {
            return;
        };
        if let Some(i) = self.idx(id) {
            self.players[i].conn = None;
            self.players[i].gone_since = Some(Instant::now());
        }
        // A missing drawer can't finish the turn: move on now.
        if self.drawer == Some(id) && matches!(self.phase, Phase::Choosing | Phase::Drawing) {
            self.info(&format!("{} left while drawing.", self.name_of(id)), "bad");
            if self.phase == Phase::Drawing {
                self.end_turn();
            } else {
                self.next_turn();
            }
        }
        self.check_all_guessed();
        self.sync();
    }

    fn remove_player(&mut self, id: u32, text: &str) {
        let Some(i) = self.idx(id) else { return };
        self.players.remove(i);
        self.queue.retain(|&q| q != id);
        self.votes.remove(&id);
        for voters in self.votes.values_mut() {
            voters.remove(&id);
        }
        if self.host == Some(id) {
            self.host = if self.public {
                None
            } else {
                self.players.first().map(|p| p.id)
            };
        }
        self.update_shared();
        if self.players.is_empty() {
            return;
        }
        self.info(text, "bad");
        if self.phase.in_game() && self.players.len() < 2 {
            self.info("Not enough players left. Back to the lobby.", "info");
            self.back_to_lobby();
        } else if self.drawer == Some(id) && matches!(self.phase, Phase::Choosing | Phase::Drawing)
        {
            if self.phase == Phase::Drawing {
                self.end_turn();
            } else {
                self.next_turn();
            }
        }
        self.check_all_guessed();
        self.check_autostart();
        self.sync();
    }

    fn kick(&mut self, id: u32, by_vote: bool) {
        let Some(p) = self.player(id) else { return };
        let (token, name) = (p.token.clone(), p.name.clone());
        self.banned.insert(token);
        let msg = ServerMsg::Kicked {
            msg: if by_vote {
                "The other players voted to remove you."
            } else {
                "The host removed you from the room."
            },
        }
        .json();
        self.send_to(id, msg);
        // Removing the player drops its channel, which closes the socket.
        self.remove_player(id, &format!("{name} was kicked."));
    }

    // ----- sending -----------------------------------------------------

    fn send_to(&mut self, id: u32, text: String) {
        let Some(i) = self.idx(id) else { return };
        let p = &mut self.players[i];
        if let Some(c) = &p.conn
            && c.out.try_send(Utf8Bytes::from(text)).is_err()
        {
            // Too slow or gone: treat it as a disconnect.
            p.conn = None;
            p.gone_since = Some(Instant::now());
        }
    }

    fn send_where(&mut self, text: String, filter: impl Fn(&Player) -> bool) {
        let bytes = Utf8Bytes::from(text);
        let now = Instant::now();
        for p in self.players.iter_mut().filter(|p| filter(p)) {
            if let Some(c) = &p.conn
                && c.out.try_send(bytes.clone()).is_err()
            {
                p.conn = None;
                p.gone_since = Some(now);
            }
        }
    }

    fn broadcast(&mut self, text: String) {
        self.send_where(text, |_| true);
    }

    fn info(&mut self, text: &str, kind: &'static str) {
        let msg = ServerMsg::Chat {
            kind,
            id: None,
            name: None,
            text,
        }
        .json();
        self.broadcast(msg);
    }

    fn private(&mut self, id: u32, text: &str, kind: &'static str) {
        let msg = ServerMsg::Chat {
            kind,
            id: None,
            name: None,
            text,
        }
        .json();
        self.send_to(id, msg);
    }

    /// Send every player their own view of the room.
    fn sync(&mut self) {
        let now = Instant::now();
        let remaining_ms = self
            .deadline
            .map(|d| d.saturating_duration_since(now).as_millis() as u64)
            .unwrap_or(0);
        let starts_in_ms = self
            .autostart
            .map(|d| d.saturating_duration_since(now).as_millis() as u64);
        let players: Vec<PlayerView> = self
            .players
            .iter()
            .map(|p| PlayerView {
                id: p.id,
                name: &p.name,
                avatar: p.avatar,
                score: p.score,
                guessed: p.guessed,
                connected: p.conn.is_some(),
            })
            .collect();
        let hint = match (self.phase, &self.word) {
            (Phase::Drawing, Some(w)) => Some(words::mask(w, &self.revealed)),
            _ => None,
        };
        let custom_text = self.settings.custom_words.join(", ");
        let mut outgoing: Vec<(usize, String)> = Vec::new();
        for (i, p) in self.players.iter().enumerate() {
            if p.conn.is_none() {
                continue;
            }
            let is_drawer = self.drawer == Some(p.id);
            let word = match self.phase {
                Phase::Drawing if is_drawer || p.guessed => self.word.as_deref(),
                Phase::TurnEnd => self.word.as_deref(),
                _ => None,
            };
            let view = StateView {
                t: "state",
                code: &self.code,
                public: self.public,
                you: p.id,
                host: self.host,
                settings: &self.settings,
                custom_words: (self.host == Some(p.id)).then(|| custom_text.clone()),
                custom_count: self.settings.custom_words.len(),
                players: players.clone(),
                phase: self.phase.name(),
                round: self.round,
                drawer: self.drawer,
                remaining_ms,
                hint: hint.clone(),
                word,
                choices: (self.phase == Phase::Choosing && is_drawer).then_some(&self.choices[..]),
                gains: (self.phase == Phase::TurnEnd).then(|| self.gains.clone()),
                starts_in_ms,
            };
            outgoing.push((i, serde_json::to_string(&view).expect("state serializes")));
        }
        drop(players);
        let now = Instant::now();
        for (i, text) in outgoing {
            let p = &mut self.players[i];
            if let Some(c) = &p.conn
                && c.out.try_send(Utf8Bytes::from(text)).is_err()
            {
                p.conn = None;
                p.gone_since = Some(now);
            }
        }
    }

    // ----- messages ----------------------------------------------------

    fn on_msg(&mut self, id: u32, msg: ClientMsg) {
        match msg {
            ClientMsg::Join(_) => {}
            ClientMsg::Ping => self.send_to(id, ServerMsg::Pong.json()),
            ClientMsg::Chat { text } => self.on_chat(id, &text),
            ClientMsg::Draw { ops } => self.on_draw(id, ops),
            ClientMsg::Undo => {
                if self.is_drawing(id)
                    && let Some(s) = self.history.last().map(DrawOp::stroke)
                {
                    while self.history.last().is_some_and(|op| op.stroke() == s) {
                        let op = self.history.pop().expect("checked above");
                        self.history_points -= op.points();
                    }
                    self.send_where(ServerMsg::Undo { s }.json(), |p| p.id != id);
                }
            }
            ClientMsg::Clear => {
                if self.is_drawing(id) {
                    self.history.clear();
                    self.history_points = 0;
                    self.send_where(ServerMsg::Clear.json(), |p| p.id != id);
                }
            }
            ClientMsg::Pick { i } => {
                if self.phase == Phase::Choosing
                    && self.drawer == Some(id)
                    && i < self.choices.len()
                {
                    let w = self.choices[i].clone();
                    self.start_drawing(w);
                }
            }
            ClientMsg::Start => {
                if self.public || self.host != Some(id) || self.phase != Phase::Lobby {
                    return;
                }
                if self.players.len() < 2 {
                    self.private(id, "You need at least 2 players to start.", "bad");
                    return;
                }
                self.start_game();
            }
            ClientMsg::Settings(s) => {
                if !self.public && self.host == Some(id) && self.phase == Phase::Lobby {
                    let wanted = s.custom_only;
                    self.settings = Settings::from_input(&s);
                    if wanted && !self.settings.custom_only {
                        self.private(
                            id,
                            "\"Custom words only\" needs at least 10 custom words.",
                            "bad",
                        );
                    }
                    if self.settings.max_players < self.players.len() {
                        self.settings.max_players = self.players.len();
                    }
                    self.update_shared();
                    self.sync();
                }
            }
            ClientMsg::Kick { id: target } => {
                if !self.public
                    && self.host == Some(id)
                    && target != id
                    && self.player(target).is_some()
                {
                    self.kick(target, false);
                }
            }
            ClientMsg::VoteKick { id: target } => self.vote_kick(id, target),
            ClientMsg::Leave => {
                let name = self.name_of(id);
                self.remove_player(id, &format!("{name} left the room."));
            }
        }
    }

    fn is_drawing(&self, id: u32) -> bool {
        self.phase == Phase::Drawing && self.drawer == Some(id)
    }

    fn on_draw(&mut self, id: u32, mut ops: Vec<DrawOp>) {
        if !self.is_drawing(id) || ops.len() > crate::protocol::MAX_OPS_PER_MSG {
            return;
        }
        ops.retain_mut(DrawOp::sanitize);
        let points: usize = ops.iter().map(DrawOp::points).sum();
        if ops.is_empty() || self.history_points + points > MAX_HISTORY_POINTS {
            return;
        }
        self.history_points += points;
        let msg = ServerMsg::Draw { ops: &ops }.json();
        self.history.extend(ops);
        self.send_where(msg, |p| p.id != id);
    }

    fn on_chat(&mut self, id: u32, raw: &str) {
        let text: String = words::clean_text(raw)
            .chars()
            .take(MAX_CHAT_CHARS)
            .collect();
        if text.is_empty() {
            return;
        }
        let now = Instant::now();
        let Some(i) = self.idx(id) else { return };
        {
            let times = &mut self.players[i].chat_times;
            while times
                .front()
                .is_some_and(|t| now.duration_since(*t) > CHAT_WINDOW)
            {
                times.pop_front();
            }
            if times.len() >= CHAT_MAX_IN_WINDOW {
                self.private(id, "Slow down: you're sending messages too fast.", "bad");
                return;
            }
            times.push_back(now);
        }
        let name = self.players[i].name.clone();
        let guessed = self.players[i].guessed;

        if self.phase == Phase::Drawing
            && let Some(word) = self.word.clone()
        {
            let is_drawer = self.drawer == Some(id);
            if is_drawer || guessed {
                if is_drawer && words::contains_word(&text, &word) {
                    self.private(id, "You can't say the word!", "bad");
                    return;
                }
                // Only people who already know the word see this.
                let drawer = self.drawer;
                let msg = ServerMsg::Chat {
                    kind: "secret",
                    id: Some(id),
                    name: Some(&name),
                    text: &text,
                }
                .json();
                self.send_where(msg, |p| p.guessed || Some(p.id) == drawer);
                return;
            }
            if words::normalize(&text) == words::normalize(&word) {
                self.correct_guess(id, &name);
                return;
            }
            let msg = ServerMsg::Chat {
                kind: "msg",
                id: Some(id),
                name: Some(&name),
                text: &text,
            }
            .json();
            self.broadcast(msg);
            if words::is_close(&text, &word) {
                self.private(id, &format!("'{text}' is close!"), "close");
            }
            return;
        }
        let msg = ServerMsg::Chat {
            kind: "msg",
            id: Some(id),
            name: Some(&name),
            text: &text,
        }
        .json();
        self.broadcast(msg);
    }

    fn correct_guess(&mut self, id: u32, name: &str) {
        let total = Duration::from_secs(self.settings.draw_time as u64).as_secs_f64();
        let left = self
            .deadline
            .map(|d| d.saturating_duration_since(Instant::now()).as_secs_f64())
            .unwrap_or(0.0);
        let points = guess_points(left / total, self.guess_count);
        self.guess_count += 1;
        if let Some(i) = self.idx(id) {
            self.players[i].guessed = true;
            self.players[i].score += points;
        }
        self.gains.push((id, points));
        self.info(&format!("{name} guessed the word!"), "good");
        self.check_all_guessed();
        self.sync();
    }

    fn vote_kick(&mut self, voter: u32, target: u32) {
        if voter == target || self.player(target).is_none() {
            return;
        }
        let n = self.players.len();
        if n < 3 {
            self.private(voter, "Vote kick needs at least 3 players.", "bad");
            return;
        }
        let needed = (n - 1) / 2 + 1;
        let voters = self.votes.entry(target).or_default();
        if !voters.insert(voter) {
            return;
        }
        let have = voters.len();
        let text = format!(
            "{} is voting to kick {} ({have}/{needed}).",
            self.name_of(voter),
            self.name_of(target)
        );
        self.info(&text, "info");
        if have >= needed {
            self.kick(target, true);
        }
    }

    // ----- game flow ---------------------------------------------------

    fn check_autostart(&mut self) {
        if !self.public || self.phase != Phase::Lobby {
            return;
        }
        if self.players.len() >= 2 {
            if self.autostart.is_none() {
                self.autostart = Some(Instant::now() + PUBLIC_START_DELAY);
            }
        } else {
            self.autostart = None;
        }
    }

    fn start_game(&mut self) {
        self.autostart = None;
        for p in &mut self.players {
            p.score = 0;
            p.guessed = false;
        }
        self.round = 0;
        self.info("The game is starting!", "info");
        self.next_round();
    }

    fn next_round(&mut self) {
        self.round += 1;
        if self.round > self.settings.rounds {
            self.round = self.settings.rounds;
            self.end_game();
            return;
        }
        self.queue = self.players.iter().map(|p| p.id).collect();
        self.info(
            &format!("Round {} of {}", self.round, self.settings.rounds),
            "info",
        );
        self.next_turn();
    }

    fn next_turn(&mut self) {
        for p in &mut self.players {
            p.guessed = false;
        }
        self.word = None;
        self.revealed.clear();
        self.gains.clear();
        self.guess_count = 0;
        self.history.clear();
        self.history_points = 0;
        self.broadcast(ServerMsg::Clear.json());
        let next = loop {
            match self.queue.pop_front() {
                None => break None,
                Some(id) if self.player(id).is_some_and(|p| p.conn.is_some()) => break Some(id),
                Some(_) => continue,
            }
        };
        let Some(drawer) = next else {
            self.drawer = None;
            self.next_round();
            return;
        };
        self.drawer = Some(drawer);
        self.choices = self.pick_words();
        self.phase = Phase::Choosing;
        self.deadline = Some(Instant::now() + CHOOSE_TIME);
        self.info(
            &format!("{} is choosing a word.", self.name_of(drawer)),
            "info",
        );
        self.sync();
    }

    fn pick_words(&mut self) -> Vec<String> {
        let mut pool: Vec<&String> = self.settings.custom_words.iter().collect();
        if !self.settings.custom_only {
            pool.extend(words::default_words());
        }
        let mut fresh: Vec<&String> = pool
            .iter()
            .copied()
            .filter(|w| !self.used.contains(*w))
            .collect();
        if fresh.len() < self.settings.word_count {
            self.used.clear();
            fresh = pool;
        }
        let mut rng = rand::rng();
        fresh.shuffle(&mut rng);
        let mut out: Vec<String> = Vec::new();
        for w in fresh {
            if out
                .iter()
                .all(|o| words::normalize(o) != words::normalize(w))
            {
                out.push(w.clone());
            }
            if out.len() == self.settings.word_count {
                break;
            }
        }
        out
    }

    fn start_drawing(&mut self, word: String) {
        self.used.insert(word.clone());
        self.word = Some(word);
        self.choices.clear();
        self.phase = Phase::Drawing;
        self.turn_start = Instant::now();
        self.deadline = Some(self.turn_start + Duration::from_secs(self.settings.draw_time as u64));
        if let Some(d) = self.drawer {
            self.info(&format!("{} is drawing now!", self.name_of(d)), "info");
        }
        self.sync();
    }

    /// End the turn once every guesser has the word.
    fn check_all_guessed(&mut self) {
        if self.phase != Phase::Drawing || self.guess_count == 0 {
            return;
        }
        // Someone mid-refresh still counts; they drop out when their grace ends.
        let waiting = self
            .players
            .iter()
            .any(|p| Some(p.id) != self.drawer && !p.guessed);
        if !waiting {
            self.end_turn();
        }
    }

    fn end_turn(&mut self) {
        if self.phase != Phase::Drawing {
            return;
        }
        // The drawer earns the average of what the guessers made.
        let guessers = self
            .players
            .iter()
            .filter(|p| Some(p.id) != self.drawer)
            .count()
            .max(1);
        let total: i32 = self.gains.iter().map(|(_, g)| g).sum();
        let drawer_points = total / guessers as i32;
        if let Some(d) = self.drawer
            && let Some(i) = self.idx(d)
        {
            self.players[i].score += drawer_points;
            self.gains.insert(0, (d, drawer_points));
        }
        self.phase = Phase::TurnEnd;
        self.deadline = Some(Instant::now() + TURN_END_TIME);
        if let Some(w) = self.word.clone() {
            self.info(&format!("The word was '{w}'."), "good");
        }
        self.sync();
    }

    fn end_game(&mut self) {
        self.phase = Phase::GameEnd;
        self.drawer = None;
        self.word = None;
        self.queue.clear();
        self.deadline = Some(Instant::now() + GAME_END_TIME);
        let mut ranking: Vec<(&str, i32)> = self
            .players
            .iter()
            .map(|p| (p.name.as_str(), p.score))
            .collect();
        ranking.sort_by_key(|r| std::cmp::Reverse(r.1));
        if let Some((name, _)) = ranking.first() {
            let text = format!("{name} wins the game!");
            self.info(&text, "good");
        }
        self.sync();
    }

    fn back_to_lobby(&mut self) {
        self.phase = Phase::Lobby;
        self.drawer = None;
        self.word = None;
        self.choices.clear();
        self.queue.clear();
        self.deadline = None;
        self.round = 0;
        for p in &mut self.players {
            p.guessed = false;
        }
        self.history.clear();
        self.history_points = 0;
        self.broadcast(ServerMsg::Clear.json());
        self.check_autostart();
        self.sync();
    }

    fn tick(&mut self, now: Instant) {
        // Drop players whose connection has been gone too long.
        let expired: Vec<(u32, String)> = self
            .players
            .iter()
            .filter(|p| {
                p.gone_since
                    .is_some_and(|t| now.duration_since(t) > RECONNECT_GRACE)
            })
            .map(|p| (p.id, p.name.clone()))
            .collect();
        for (id, name) in expired {
            self.remove_player(id, &format!("{name} left the room."));
        }

        if self.phase == Phase::Lobby {
            if let Some(at) = self.autostart
                && now >= at
            {
                if self.players.len() >= 2 {
                    self.start_game();
                } else {
                    self.autostart = None;
                    self.sync();
                }
            }
            return;
        }

        if self.phase == Phase::Drawing {
            self.reveal_hints(now);
        }

        let Some(deadline) = self.deadline else {
            return;
        };
        if now < deadline {
            return;
        }
        match self.phase {
            Phase::Choosing => {
                let w = self.choices.choose(&mut rand::rng()).cloned();
                match w {
                    Some(w) => self.start_drawing(w),
                    None => self.next_turn(),
                }
            }
            Phase::Drawing => self.end_turn(),
            Phase::TurnEnd => self.next_turn(),
            Phase::GameEnd => self.back_to_lobby(),
            Phase::Lobby => {}
        }
    }

    fn reveal_hints(&mut self, now: Instant) {
        let Some(word) = &self.word else { return };
        let max = words::max_reveals(word, self.settings.hints);
        if max == 0 || self.revealed.len() >= max {
            return;
        }
        let total = self.settings.draw_time as f64;
        let elapsed = now.duration_since(self.turn_start).as_secs_f64();
        // Hints are spread evenly: the k-th at k/(max+1) of the turn.
        let due = ((elapsed / total) * (max as f64 + 1.0)).floor() as usize;
        let due = due.min(max);
        if due <= self.revealed.len() {
            return;
        }
        let mut rng = rand::rng();
        let hidden: Vec<usize> = words::hideable_positions(word)
            .into_iter()
            .filter(|i| !self.revealed.contains(i))
            .collect();
        while self.revealed.len() < due {
            let candidates: Vec<usize> = hidden
                .iter()
                .copied()
                .filter(|i| !self.revealed.contains(i))
                .collect();
            let Some(&pos) = candidates.choose(&mut rng) else {
                break;
            };
            self.revealed.push(pos);
        }
        self.sync();
    }
}

/// Points for a correct guess: faster and earlier is worth more.
pub fn guess_points(time_left_frac: f64, earlier_guessers: usize) -> i32 {
    let base = 100.0 + 400.0 * time_left_frac.clamp(0.0, 1.0);
    let order = (1.0 - 0.1 * earlier_guessers as f64).max(0.5);
    ((base * order) / 5.0).round() as i32 * 5
}

fn new_token() -> String {
    let mut rng = rand::rng();
    (0..32)
        .map(|_| char::from_digit(rng.random_range(0..16), 16).expect("hex digit"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_favour_speed_and_order() {
        assert_eq!(guess_points(1.0, 0), 500);
        assert_eq!(guess_points(0.0, 0), 100);
        assert!(guess_points(0.5, 0) > guess_points(0.5, 3));
        assert_eq!(guess_points(0.0, 20), 50);
    }

    #[test]
    fn tokens_are_hex() {
        let t = new_token();
        assert_eq!(t.len(), 32);
        assert!(t.chars().all(|c| c.is_ascii_hexdigit()));
    }
}
