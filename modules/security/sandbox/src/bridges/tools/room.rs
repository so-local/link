//! The memory the bridge holds for tool calls: each message's bytes and
//! what it takes once parsed, both ways, taken before they're held and let
//! go once the call is answered. Every agent's calls share one bridge, so
//! each may hold only so much, and all of them only so much together: the
//! call that would pass either is refused, never one of another agent's.
//! So are the questions an agent has waiting: each holds a thread they all
//! share.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde_json::Value;

use crate::constants::TOOL_QUESTIONS;

/// The most held for one agent's calls: a few of the largest messages at
/// once, each held as it came, parsed, and as it's sent on.
pub const PER_AGENT: usize = 96 << 20;

/// The most held for all agents' calls beyond each one's [`OWN`].
pub const SHARED: usize = 256 << 20;

/// What each agent may always hold, whatever the others do: enough for
/// ordinary calls, so agents that fill [`SHARED`] stop no other's.
pub const OWN: usize = 1 << 20;

/// What the calls of every agent hold now.
#[derive(Debug, Default)]
pub struct Room {
    held: Mutex<HashMap<String, usize>>,
    /// The questions each agent has waiting.
    asking: Mutex<HashMap<String, usize>>,
}

/// One agent's part of the room.
#[derive(Clone, Debug)]
pub struct Part {
    room: Arc<Room>,
    agent: String,
}

/// Bytes taken of the room, let go when dropped.
#[derive(Debug)]
pub struct Taken {
    part: Part,
    bytes: usize,
}

/// One of an agent's waiting questions, done when dropped.
#[derive(Debug)]
pub struct Asking {
    part: Part,
}

/// Why a question isn't asked: its agent has all it may waiting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Waiting;

impl std::fmt::Display for Waiting {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "this agent has {TOOL_QUESTIONS} questions waiting, the most it may: try again once one \
             is answered or its time is up"
        )
    }
}

/// Why a message isn't held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Full {
    /// It would take more than one agent's calls may, alone.
    TooLarge,
    /// The agent's other calls hold what it may.
    Agent,
    /// Every agent's calls together hold what they may.
    Shared,
}

/// Why, and what to do, for a call that wasn't made.
impl std::fmt::Display for Full {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.why())?;
        f.write_str(match self {
            Full::TooLarge => ": send it in smaller parts",
            Full::Agent => ": try again once one is answered",
            Full::Shared => ": try again once some are answered",
        })
    }
}

impl std::error::Error for Full {}

impl Full {
    /// Why alone, for an answer whose call was made already.
    pub fn why(self) -> String {
        let mib = PER_AGENT >> 20;
        match self {
            Full::TooLarge => {
                format!("it takes more memory than the {mib} MB one agent's calls may")
            }
            Full::Agent => format!("this agent's other calls hold the {mib} MB they may"),
            Full::Shared => "large calls of other agents are under way".into(),
        }
    }

    /// The HTTP status a call is refused with.
    pub fn status(self) -> &'static str {
        match self {
            Full::TooLarge => "413 Content Too Large",
            Full::Agent | Full::Shared => "429 Too Many Requests",
        }
    }
}

impl Room {
    /// The part of agent `agent`, by its ID.
    pub fn part(self: &Arc<Self>, agent: &str) -> Part {
        Part {
            room: self.clone(),
            agent: agent.into(),
        }
    }
}

impl Part {
    /// Takes `bytes`, or says why they can't be held.
    pub fn take(&self, bytes: usize) -> Result<Taken, Full> {
        let mut taken = Taken {
            part: self.clone(),
            bytes: 0,
        };
        taken.more(bytes)?;
        Ok(taken)
    }

    /// What its agent's calls hold now.
    #[cfg(test)]
    pub fn held(&self) -> usize {
        let held = self.room.held.lock().unwrap_or_else(|e| e.into_inner());
        held.get(&self.agent).copied().unwrap_or_default()
    }

    /// Counts one more question waiting, or says why it can't be asked.
    pub fn ask(&self) -> Result<Asking, Waiting> {
        let mut asking = self.asking();
        let mine = asking.entry(self.agent.clone()).or_default();
        if *mine >= TOOL_QUESTIONS {
            return Err(Waiting);
        }
        *mine += 1;
        Ok(Asking { part: self.clone() })
    }

    fn asking(&self) -> std::sync::MutexGuard<'_, HashMap<String, usize>> {
        self.room.asking.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Drop for Asking {
    fn drop(&mut self) {
        let mut asking = self.part.asking();
        if let Some(mine) = asking.get_mut(&self.part.agent) {
            *mine -= 1;
            if *mine == 0 {
                asking.remove(&self.part.agent);
            }
        }
    }
}

impl Taken {
    /// Takes `bytes` more, or says why not, holding what it did.
    pub fn more(&mut self, bytes: usize) -> Result<(), Full> {
        if self.bytes.saturating_add(bytes) > PER_AGENT {
            return Err(Full::TooLarge);
        }
        let mut held = self
            .part
            .room
            .held
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mine = held.get(&self.part.agent).copied().unwrap_or_default();
        let after = mine.saturating_add(bytes);
        if after > PER_AGENT {
            return Err(Full::Agent);
        }
        let beyond = |held: usize| held.saturating_sub(OWN);
        let shared: usize = held.values().map(|held| beyond(*held)).sum();
        let added = beyond(after) - beyond(mine);
        if added > 0 && shared.saturating_add(added) > SHARED {
            return Err(Full::Shared);
        }
        held.insert(self.part.agent.clone(), after);
        self.bytes += bytes;
        Ok(())
    }
}

impl Drop for Taken {
    fn drop(&mut self) {
        let mut held = self
            .part
            .room
            .held
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some(mine) = held.get_mut(&self.part.agent) {
            *mine -= self.bytes;
            if *mine == 0 {
                held.remove(&self.part.agent);
            }
        }
    }
}

/// What one more value in an array takes.
const VALUE: usize = size_of::<Value>();
/// What one more entry of an object takes: its name, its value, its hash,
/// and its place in the index.
const ENTRY: usize = VALUE + size_of::<String>() + 16;
/// What the allocator adds to each allocation, and rounds it up to.
const ALLOCATED: usize = 32;
/// An array's or an object's first allocation holds this many.
const FIRST: usize = 4;

/// What `json` takes once parsed, before it is: small values take many
/// times their text. A little more than it does, never less, for text
/// that is JSON.
pub fn parsed(json: &[u8]) -> usize {
    let (mut entries, mut values, mut strings, mut text) = (0, 1, 0, 0);
    let (mut objects, mut arrays) = (0usize, 0usize);
    let mut bytes = json.iter();
    while let Some(byte) = bytes.next() {
        match byte {
            b'"' => {
                strings += 1;
                while let Some(byte) = bytes.next() {
                    match byte {
                        b'"' => break,
                        b'\\' => {
                            bytes.next();
                        }
                        _ => {}
                    }
                    text += 1;
                }
            }
            b':' => entries += 1,
            b',' => values += 1,
            b'{' => {
                objects += 1;
                values += 1;
            }
            b'[' => {
                arrays += 1;
                values += 1;
            }
            _ => {}
        }
    }
    let in_arrays: usize = usize::saturating_sub(values, entries);
    entries * ENTRY
        + in_arrays * VALUE
        + objects * (FIRST * ENTRY + 2 * ALLOCATED)
        + arrays * (FIRST * VALUE + ALLOCATED)
        + strings * ALLOCATED
        + text
}

#[cfg(test)]
mod tests;
