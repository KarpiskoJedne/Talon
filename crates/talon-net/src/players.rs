use std::collections::BTreeMap;
use std::sync::Mutex;
use talon_game::player::Player;
use tokio::sync::mpsc;

#[derive(Debug, Clone)]
pub struct PlayPacket {
    pub id: i32,
    pub payload: Vec<u8>,
}

type Outbound = mpsc::UnboundedSender<PlayPacket>;

#[derive(Debug)]
pub struct PlayHub {
    state: Mutex<HubState>,
}

#[derive(Debug, Default)]
struct HubState {
    sessions: BTreeMap<u64, SessionEntry>,
}

#[derive(Debug)]
struct SessionEntry {
    player: Player,
    sender: Outbound,
}

impl Default for PlayHub {
    fn default() -> Self {
        Self::new()
    }
}

impl PlayHub {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(HubState::default()),
        }
    }

    pub fn register(&self, player: Player, sender: Outbound) -> Vec<Player> {
        let mut state = self.state.lock().unwrap();
        let existing: Vec<Player> = state.sessions.values().map(|e| e.player.clone()).collect();
        state
            .sessions
            .insert(player.id, SessionEntry { player, sender });
        existing
    }

    pub fn unregister(&self, id: u64) -> Option<Player> {
        let mut state = self.state.lock().unwrap();
        state.sessions.remove(&id).map(|e| e.player)
    }

    pub fn broadcast(&self, packet: PlayPacket, exclude: Option<u64>) {
        let state = self.state.lock().unwrap();
        for (id, entry) in &state.sessions {
            if Some(*id) != exclude {
                let _ = entry.sender.send(packet.clone());
            }
        }
    }
}
