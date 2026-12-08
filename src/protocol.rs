//! Messages exchanged over the WebSocket, as JSON objects tagged by `t`.

use serde::{Deserialize, Serialize};

/// Logical canvas size. Clients scale it to fit the screen.
pub const CANVAS_W: i16 = 800;
pub const CANVAS_H: i16 = 600;
/// Number of colours in the shared palette (index 0 is white).
pub const PALETTE_LEN: u8 = 26;
pub const MAX_BRUSH: u8 = 64;
pub const MAX_POINTS_PER_OP: usize = 512;
pub const MAX_OPS_PER_MSG: usize = 64;

#[derive(Debug, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum ClientMsg {
    Join(JoinReq),
    Chat { text: String },
    Draw { ops: Vec<DrawOp> },
    Undo,
    Clear,
    Pick { i: usize },
    Start,
    Settings(SettingsIn),
    Kick { id: u32 },
    VoteKick { id: u32 },
    Leave,
    Ping,
}

#[derive(Debug, Clone, Deserialize)]
pub struct JoinReq {
    pub name: String,
    #[serde(default)]
    pub avatar: [u8; 3],
    /// "public", "create" or "code".
    pub mode: String,
    #[serde(default)]
    pub code: String,
    /// Reconnect token from an earlier `welcome`.
    #[serde(default)]
    pub token: String,
}

#[derive(Debug, Deserialize)]
pub struct SettingsIn {
    pub rounds: u32,
    pub draw_time: u32,
    pub max_players: usize,
    pub word_count: usize,
    pub hints: u32,
    #[serde(default)]
    pub custom_words: String,
    #[serde(default)]
    pub custom_only: bool,
}

/// One drawing operation. `s` is the stroke id, used by undo.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "k")]
pub enum DrawOp {
    /// A polyline: flat list of x,y pairs.
    #[serde(rename = "l")]
    Line { s: u32, c: u8, w: u8, p: Vec<i16> },
    /// Flood fill from a point.
    #[serde(rename = "f")]
    Fill { s: u32, c: u8, x: i16, y: i16 },
}

impl DrawOp {
    pub fn stroke(&self) -> u32 {
        match self {
            DrawOp::Line { s, .. } | DrawOp::Fill { s, .. } => *s,
        }
    }

    pub fn points(&self) -> usize {
        match self {
            DrawOp::Line { p, .. } => p.len() / 2,
            DrawOp::Fill { .. } => 1,
        }
    }

    /// Check and clamp an op from a client. Returns false if it must be dropped.
    pub fn sanitize(&mut self) -> bool {
        match self {
            DrawOp::Line { c, w, p, .. } => {
                if *c >= PALETTE_LEN || *w == 0 || *w > MAX_BRUSH {
                    return false;
                }
                if p.len() < 2 || p.len() % 2 != 0 || p.len() > MAX_POINTS_PER_OP * 2 {
                    return false;
                }
                for (i, v) in p.iter_mut().enumerate() {
                    let max = if i % 2 == 0 { CANVAS_W } else { CANVAS_H };
                    *v = (*v).clamp(0, max);
                }
                true
            }
            DrawOp::Fill { c, x, y, .. } => {
                if *c >= PALETTE_LEN {
                    return false;
                }
                *x = (*x).clamp(0, CANVAS_W - 1);
                *y = (*y).clamp(0, CANVAS_H - 1);
                true
            }
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Settings {
    pub rounds: u32,
    pub draw_time: u32,
    pub max_players: usize,
    pub word_count: usize,
    pub hints: u32,
    pub custom_only: bool,
    #[serde(skip)]
    pub custom_words: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            rounds: 3,
            draw_time: 80,
            max_players: 8,
            word_count: 3,
            hints: 2,
            custom_only: false,
            custom_words: Vec::new(),
        }
    }
}

impl Settings {
    pub fn from_input(i: &SettingsIn) -> Settings {
        let custom_words = crate::words::parse_custom(&i.custom_words);
        Settings {
            rounds: i.rounds.clamp(1, 10),
            draw_time: i.draw_time.clamp(30, 240),
            max_players: i.max_players.clamp(2, 12),
            word_count: i.word_count.clamp(1, 5),
            hints: i.hints.clamp(0, 5),
            // "custom only" needs enough words to choose from.
            custom_only: i.custom_only && custom_words.len() >= 10,
            custom_words,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct PlayerView<'a> {
    pub id: u32,
    pub name: &'a str,
    pub avatar: [u8; 3],
    pub score: i32,
    pub guessed: bool,
    pub connected: bool,
}

/// Full room state, sent to each player whenever something changes.
/// Fields that would give the word away are only filled for the drawer.
#[derive(Debug, Serialize)]
pub struct StateView<'a> {
    pub t: &'static str,
    pub code: &'a str,
    pub public: bool,
    pub you: u32,
    pub host: Option<u32>,
    pub settings: &'a Settings,
    /// Custom words as text, for the host's settings form only.
    pub custom_words: Option<String>,
    pub custom_count: usize,
    pub players: Vec<PlayerView<'a>>,
    pub phase: &'static str,
    pub round: u32,
    pub drawer: Option<u32>,
    pub remaining_ms: u64,
    pub hint: Option<String>,
    pub word: Option<&'a str>,
    pub choices: Option<&'a [String]>,
    pub gains: Option<Vec<(u32, i32)>>,
    pub starts_in_ms: Option<u64>,
}

#[derive(Debug, Serialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum ServerMsg<'a> {
    Welcome {
        you: u32,
        token: &'a str,
        code: &'a str,
    },
    History {
        ops: &'a [DrawOp],
    },
    Draw {
        ops: &'a [DrawOp],
    },
    Undo {
        s: u32,
    },
    Clear,
    Chat {
        kind: &'static str,
        #[serde(skip_serializing_if = "Option::is_none")]
        id: Option<u32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        name: Option<&'a str>,
        text: &'a str,
    },
    Error {
        msg: &'a str,
    },
    Kicked {
        msg: &'a str,
    },
    Pong,
}

impl ServerMsg<'_> {
    pub fn json(&self) -> String {
        serde_json::to_string(self).expect("server messages always serialize")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_client_messages() {
        let m: ClientMsg = serde_json::from_str(
            r#"{"t":"draw","ops":[{"k":"l","s":1,"c":3,"w":6,"p":[1,2,3,4]}]}"#,
        )
        .unwrap();
        assert!(matches!(m, ClientMsg::Draw { .. }));
        let m: ClientMsg = serde_json::from_str(r#"{"t":"vote_kick","id":4}"#).unwrap();
        assert!(matches!(m, ClientMsg::VoteKick { id: 4 }));
        let m: ClientMsg =
            serde_json::from_str(r#"{"t":"join","name":"a","mode":"public"}"#).unwrap();
        assert!(matches!(m, ClientMsg::Join(_)));
    }

    #[test]
    fn sanitize_ops() {
        let mut op = DrawOp::Line {
            s: 1,
            c: 2,
            w: 4,
            p: vec![-5, 900, 10, 10],
        };
        assert!(op.sanitize());
        if let DrawOp::Line { p, .. } = &op {
            assert_eq!(p, &vec![0, 600, 10, 10]);
        }
        let mut bad = DrawOp::Line {
            s: 1,
            c: PALETTE_LEN,
            w: 4,
            p: vec![1, 1],
        };
        assert!(!bad.sanitize());
        let mut odd = DrawOp::Line {
            s: 1,
            c: 1,
            w: 4,
            p: vec![1, 1, 1],
        };
        assert!(!odd.sanitize());
    }

    #[test]
    fn settings_are_clamped() {
        let s = Settings::from_input(&SettingsIn {
            rounds: 99,
            draw_time: 1,
            max_players: 100,
            word_count: 0,
            hints: 9,
            custom_words: "a1, b2".into(),
            custom_only: true,
        });
        assert_eq!(
            (s.rounds, s.draw_time, s.max_players, s.word_count, s.hints),
            (10, 30, 12, 1, 5)
        );
        assert!(!s.custom_only, "too few custom words for custom-only");
    }
}
