//! The list of open rooms, public matchmaking and connection limits.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use rand::Rng;
use tokio::sync::mpsc;

use crate::room::{Room, RoomCmd};

/// Unambiguous characters for room codes (no 0/O, 1/I).
const CODE_CHARS: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const CODE_LEN: usize = 6;

/// Counters a room publishes so matchmaking can read them without asking it.
#[derive(Default)]
pub struct RoomShared {
    pub players: AtomicUsize,
    pub max: AtomicUsize,
}

#[derive(Clone)]
pub struct Entry {
    pub tx: mpsc::Sender<RoomCmd>,
    pub public: bool,
    pub shared: Arc<RoomShared>,
}

pub struct Registry {
    rooms: Mutex<HashMap<String, Entry>>,
    max_rooms: usize,
}

impl Registry {
    pub fn new(max_rooms: usize) -> Arc<Registry> {
        Arc::new(Registry {
            rooms: Mutex::new(HashMap::new()),
            max_rooms,
        })
    }

    pub fn room_count(&self) -> usize {
        self.rooms.lock().expect("registry lock").len()
    }

    pub fn get(&self, code: &str) -> Option<Entry> {
        let code = code.trim().to_ascii_uppercase();
        self.rooms
            .lock()
            .expect("registry lock")
            .get(&code)
            .cloned()
    }

    /// Start a new room task. None when the server is at its room limit.
    pub fn create(self: &Arc<Self>, public: bool) -> Option<(String, Entry)> {
        let mut rooms = self.rooms.lock().expect("registry lock");
        if rooms.len() >= self.max_rooms {
            return None;
        }
        let code = loop {
            let c = new_code();
            if !rooms.contains_key(&c) {
                break c;
            }
        };
        let (tx, rx) = mpsc::channel(1024);
        let shared = Arc::new(RoomShared::default());
        let entry = Entry {
            tx,
            public,
            shared: shared.clone(),
        };
        rooms.insert(code.clone(), entry.clone());
        drop(rooms);
        let room = Room::new(code.clone(), public, self.clone(), shared);
        tokio::spawn(room.run(rx));
        Some((code, entry))
    }

    /// The fullest public room with a free seat, or a new one.
    pub fn find_public(self: &Arc<Self>) -> Option<Entry> {
        let best = {
            let rooms = self.rooms.lock().expect("registry lock");
            rooms
                .values()
                .filter(|e| e.public)
                .filter(|e| {
                    let n = e.shared.players.load(Ordering::Relaxed);
                    n > 0 && n < e.shared.max.load(Ordering::Relaxed)
                })
                .max_by_key(|e| e.shared.players.load(Ordering::Relaxed))
                .cloned()
        };
        best.or_else(|| self.create(true).map(|(_, e)| e))
    }

    /// Called by a room that has no players left. Returns true if it was removed.
    pub fn remove_if_empty(&self, code: &str) -> bool {
        let mut rooms = self.rooms.lock().expect("registry lock");
        match rooms.get(code) {
            Some(e) if e.shared.players.load(Ordering::Relaxed) == 0 => {
                rooms.remove(code);
                true
            }
            Some(_) => false,
            None => true,
        }
    }
}

fn new_code() -> String {
    let mut rng = rand::rng();
    (0..CODE_LEN)
        .map(|_| CODE_CHARS[rng.random_range(0..CODE_CHARS.len())] as char)
        .collect()
}

/// Caps open sockets in total and per client address.
pub struct ConnLimiter {
    inner: Mutex<(usize, HashMap<IpAddr, usize>)>,
    max_total: usize,
    max_per_ip: usize,
}

pub struct ConnGuard {
    limiter: Arc<ConnLimiter>,
    ip: IpAddr,
}

impl ConnLimiter {
    pub fn new(max_total: usize, max_per_ip: usize) -> Arc<ConnLimiter> {
        Arc::new(ConnLimiter {
            inner: Mutex::new((0, HashMap::new())),
            max_total,
            max_per_ip,
        })
    }

    pub fn acquire(self: &Arc<Self>, ip: IpAddr) -> Option<ConnGuard> {
        let mut g = self.inner.lock().expect("limiter lock");
        let per_ip = g.1.get(&ip).copied().unwrap_or(0);
        if g.0 >= self.max_total || per_ip >= self.max_per_ip {
            return None;
        }
        g.0 += 1;
        g.1.insert(ip, per_ip + 1);
        Some(ConnGuard {
            limiter: self.clone(),
            ip,
        })
    }
}

impl Drop for ConnGuard {
    fn drop(&mut self) {
        let mut g = self.limiter.inner.lock().expect("limiter lock");
        g.0 -= 1;
        if let Some(n) = g.1.get_mut(&self.ip) {
            *n -= 1;
            if *n == 0 {
                g.1.remove(&self.ip);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_use_the_alphabet() {
        let c = new_code();
        assert_eq!(c.len(), CODE_LEN);
        assert!(c.bytes().all(|b| CODE_CHARS.contains(&b)));
    }

    #[test]
    fn limiter_caps_per_ip() {
        let l = ConnLimiter::new(10, 2);
        let ip: IpAddr = "10.0.0.1".parse().unwrap();
        let a = l.acquire(ip).unwrap();
        let _b = l.acquire(ip).unwrap();
        assert!(l.acquire(ip).is_none());
        drop(a);
        assert!(l.acquire(ip).is_some());
    }
}
