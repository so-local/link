//! Blocks: a long conversation's older events copied into fewer objects,
//! so reading them takes fewer requests.
//!
//! Each event keeps its own object, its entry, and a block is only a copy
//! of some of them: losing every block loses nothing. A block's first line
//! lists the entries it copies, each by its number, its size and when it was
//! written, then come the entries, a line each, byte for byte. It's read
//! only when that line says exactly what the listing says of those
//! entries, and each line is its entry's event. The entries are read in its
//! place when it isn't so. The times tell an entry from another
//! of its number and size, in a conversation removed and begun again. A
//! store whose listing gives no times has no blocks.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use anyhow::ensure;

use super::*;
use crate::constants::{BLOCK_BYTES, BLOCK_GROUP, BLOCK_SPARES, BLOCKS_AT_ONCE, READ_AT_ONCE};
use crate::files::is_damaged;

/// The numbers of a conversation's entries, and the size of each and when
/// it was written, as its store lists them ([`crate::files::Object`]).
pub(super) type Entries = BTreeMap<u64, (u64, i64)>;

/// What a conversation's folder lists.
#[derive(Default)]
pub(super) struct Listing {
    pub entries: Entries,
    pub blocks: Vec<Block>,
}

impl Listing {
    /// Whether it says when each entry was written, without which one can't
    /// be told from another that replaced it.
    fn timed(&self) -> bool {
        self.entries.values().all(|(_, at)| *at != 0)
    }

    /// Whether every event that `block` is of has its own object still, up
    /// to the newest there: otherwise the block may hold the only copy.
    fn spares(&self, block: &Block) -> bool {
        let newest = self.entries.keys().last().copied().unwrap_or(0);
        let there = self.entries.range(block.first..=block.last).count() as u64;
        there == (block.last.min(newest) + 1).saturating_sub(block.first)
    }
}

/// A block, as its name says it: its first and last entries' numbers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Block {
    pub first: u64,
    pub last: u64,
}

/// A block's first line.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    /// Each entry's number, its size and when it was written, in order.
    entries: Vec<(u64, u64, i64)>,
}

link_files::specification!(Header, include_str!("blocks/schema.toml"));

impl Block {
    fn named(name: &str) -> Option<Self> {
        let number = |digits: &str| {
            let plain = digits.len() == DIGITS && digits.bytes().all(|b| b.is_ascii_digit());
            digits.parse::<u64>().ok().filter(|_| plain) // not a block's name
        };
        let (first, last) = name.split_once('-')?;
        let block = Self {
            first: number(first)?,
            last: number(last)?,
        };
        (block.first <= block.last).then_some(block)
    }

    fn holds(&self, seq: u64) -> bool {
        (self.first..=self.last).contains(&seq)
    }

    /// Its events in `bytes`, by number: an error unless it copies exactly
    /// the entries `listed` has between its first and last.
    fn events(&self, bytes: &[u8], listed: &Entries) -> anyhow::Result<Vec<(u64, Value)>> {
        let end = bytes.iter().position(|b| *b == b'\n');
        let (header, mut rest) = bytes.split_at(end.context("it has no first line")?);
        let header: Header = link_files::saved::parse_json(header)?;
        let now = listed.range(self.first..=self.last);
        ensure!(
            now.map(|(seq, (size, at))| (*seq, *size, *at))
                .eq(header.entries.iter().copied()),
            "it's no copy of the events there now"
        );
        let mut events = Vec::new();
        for (seq, size, _) in header.entries {
            let line = rest
                .strip_prefix(b"\n")
                .and_then(|rest| rest.split_at_checked(usize::try_from(size).ok()?)) // cut short
                .with_context(|| format!("it's cut short at event {seq}"))?;
            events.push((seq, numbered(line.0, seq)?));
            rest = line.1;
        }
        ensure!(rest == b"\n", "it doesn't end with its last event");
        Ok(events)
    }
}

/// A block of `entries`, in order, each its number, when it was written and
/// its bytes; and the block's bytes.
pub(super) fn block_of(entries: &[(u64, i64, Vec<u8>)]) -> anyhow::Result<(Block, Vec<u8>)> {
    let ((first, ..), (last, ..)) = entries
        .first()
        .zip(entries.last())
        .context("a block of no events")?;
    let block = Block {
        first: *first,
        last: *last,
    };
    let mut bytes = link_files::saved::line(&Header {
        entries: entries
            .iter()
            .map(|(seq, at, bytes)| (*seq, bytes.len() as u64, *at))
            .collect(),
    })?;
    for (.., entry) in entries {
        bytes.extend_from_slice(entry);
        bytes.push(b'\n');
    }
    Ok((block, bytes))
}

impl<S: Store> Objects<S> {
    pub(super) fn block(&self, thread: &str, block: &Block) -> String {
        format!(
            "{}{BLOCKS}{:0DIGITS$}-{:0DIGITS$}",
            self.conversation(thread),
            block.first,
            block.last
        )
    }

    /// What conversation `thread` holds in `store`: the one place its
    /// objects are listed for their numbers.
    pub(super) fn listing(&self, store: &dyn Store, thread: &str) -> anyhow::Result<Listing> {
        let folder = self.conversation(thread);
        let mut listing = Listing::default();
        store.list_each(&folder, &mut |object| {
            let name = &object.path[folder.len()..];
            if let Some(seq) = name.strip_prefix(EVENTS) {
                if let Ok(seq) = seq.parse() {
                    let said = (object.size, object.modified);
                    listing.entries.insert(seq, said);
                }
            } else if let Some(block) = name.strip_prefix(BLOCKS).and_then(Block::named) {
                listing.blocks.push(block);
            }
        })?;
        Ok(listing)
    }

    /// This store, `told` of each conversation a read finds without some of
    /// its blocks, or removes bad ones of, before it reads their events: a
    /// fold makes them. The read then ends in time for that fold to go on.
    pub fn telling(mut self, told: impl Fn(&str) + Send + Sync + 'static) -> Self {
        self.unfolded = Some(Box::new(told));
        self
    }

    /// Copies conversation `thread`'s older entries into blocks, for each
    /// group that a later entry shows is finished: how many it wrote. It
    /// may be stopped at any moment, and two may run at once: what no block
    /// holds is the next one's to do. It ends when a removal begins, or
    /// another fold here writes one.
    pub fn fold(&self, thread: &str) -> anyhow::Result<usize> {
        let mut removals = self.store.removals()?;
        let listing = self.listing(&self.store, thread)?;
        let mut wrote = 0;
        for entries in planned(&listing) {
            let mut read = self.each(thread, &entries)?;
            let mut kept: Vec<(u64, i64, Vec<u8>)> = Vec::new();
            for seq in entries {
                let (size, at) = listing.entries[&seq];
                match read.remove(&seq) {
                    // With the time it was listed with: a block of one that
                    // was replaced before it was read is never used.
                    Some(bytes) if bytes.len() as u64 == size => {
                        numbered(&bytes, seq)?;
                        kept.push((seq, at, bytes));
                    }
                    // A removal has taken it since.
                    _ => return Ok(wrote),
                }
            }
            let (block, bytes) = block_of(&kept)?;
            drop(kept);
            let hold = self.store.hold()?;
            let store = held(&hold, &self.store);
            if store.removals()? != removals {
                return Ok(wrote);
            }
            // For a removal under way, whose next part takes it first, and
            // for another fold.
            store.removing()?;
            removals = store.removals()?;
            store.put_copy(&self.block(thread, &block), &bytes)?;
            wrote += 1;
        }
        Ok(wrote)
    }

    /// The events of `listing` from number `first` on, by number, from its
    /// blocks where those spare enough requests: one that's gone since it
    /// was listed is left out. Each object's bytes go as its events are
    /// read out of them. The read began at `started`.
    pub(super) fn entries(
        &self,
        thread: &str,
        listing: &Listing,
        first: u64,
        started: Instant,
    ) -> anyhow::Result<BTreeMap<u64, Value>> {
        let blocks = worthwhile(listing, first);
        let single = |seq: &u64| !blocks.iter().any(|block| block.holds(*seq));
        let entries = listing.entries.range(first..).map(|(seq, _)| *seq);
        let mut alone: Vec<u64> = entries.filter(single).collect();
        let unfolded = self.unfolded.is_some() && !planned(listing).is_empty();
        if blocks.is_empty() {
            let until = self.folded_until(thread, unfolded, started);
            return self.events_alone(thread, &alone, until);
        }
        let later = alone.split_off(alone.len().min(READ_AT_ONCE));
        let mut names: Vec<String> = alone.iter().map(|seq| self.event(thread, *seq)).collect();
        names.extend(blocks.iter().map(|block| self.block(thread, block)));
        let mut fetched = self.store.get_some(&self.conversation(thread), &names)?;
        let failed: BTreeSet<String> = fetched.unread.drain(..).collect();
        let mut found = BTreeMap::new();
        let mut unread = Vec::new();
        for (seq, name) in alone.iter().zip(&names) {
            match fetched.found.remove(name) {
                Some((bytes, _)) => drop(found.insert(*seq, numbered(&bytes, *seq)?)),
                None if failed.contains(name) => unread.push(*seq),
                None => {}
            }
        }
        // Each block that gave no events, and why where that's known.
        let mut left = Vec::new();
        for block in &blocks {
            match fetched.found.remove(&self.block(thread, block)) {
                Some((bytes, _)) => match block.events(&bytes, &listing.entries) {
                    Ok(events) => found.extend(events),
                    Err(why) => left.push((block, Some(why))),
                },
                None => left.push((block, None)),
            }
        }
        let (instead, removed) = self.without_blocks(thread, listing, left, &mut found)?;
        let until = self.folded_until(thread, unfolded || removed, started);
        unread.extend(instead);
        unread.extend(later);
        found.extend(self.events_alone(thread, &unread, until)?);
        // What a block holds of those before.
        Ok(match first {
            0 | 1 => found,
            _ => found.split_off(&first),
        })
    }

    /// Tells of conversation `thread` where it's `unfolded`: until when the
    /// read that began at `started` may go on beside its fold, none for as
    /// long as it takes.
    fn folded_until(&self, thread: &str, unfolded: bool, started: Instant) -> Option<Instant> {
        let told = self.unfolded.as_ref().filter(|_| unfolded)?;
        told(thread);
        Some(started + self.read_within)
    }

    /// Looks at each of `blocks`, which gave no events, for the reason beside
    /// it: reads into `found` those of one that reads now, and returns the
    /// numbers of the others', to be read from their own objects, and whether
    /// it removed any. A block
    /// that's bad is removed, unless it may hold the only copy of an event,
    /// and before any of those is read: a read that's stopped for taking
    /// too long leaves the next one less to do. One that failed for now is
    /// kept.
    fn without_blocks(
        &self,
        thread: &str,
        listing: &Listing,
        blocks: Vec<(&Block, Option<anyhow::Error>)>,
        found: &mut BTreeMap<u64, Value>,
    ) -> anyhow::Result<(Vec<u64>, bool)> {
        let folder = format!("{}{BLOCKS}", self.conversation(thread));
        let mut instead = Vec::new();
        let mut bad = Vec::new();
        let mut removed = false;
        for (block, why) in blocks {
            let name = self.block(thread, block);
            let failed = match why {
                Some(why) => Some((why, true)),
                None => match self.store.get(&name) {
                    // Gone since it was listed, as a removal takes it.
                    Ok(None) => None,
                    Ok(Some((bytes, _))) => match block.events(&bytes, &listing.entries) {
                        Ok(events) => {
                            found.extend(events);
                            continue;
                        }
                        Err(why) => Some((why, true)),
                    },
                    Err(why) => {
                        let damaged = is_damaged(&why);
                        Some((why, damaged))
                    }
                },
            };
            let entries = listing.entries.range(block.first..=block.last);
            instead.extend(entries.map(|(seq, _)| *seq));
            if let Some((why, is_bad)) = failed {
                link_format::aside_failed(
                    &format!("use {name}, so its events are read one by one"),
                    &format!("{why:#}"),
                );
                if is_bad && listing.spares(block) {
                    bad.push(name);
                }
            }
            if bad.len() == BLOCKS_AT_ONCE {
                removed |= self.unblocked(&folder, &bad);
                bad.clear();
            }
        }
        if !bad.is_empty() {
            removed |= self.unblocked(&folder, &bad);
        }
        Ok((instead, removed))
    }

    /// Removes blocks `names` of `folder`, whose events are all there for a
    /// fold to copy again: whether it did.
    fn unblocked(&self, folder: &str, names: &[String]) -> bool {
        let removed = self.store.delete_many(folder, names);
        if let Err(err) = &removed {
            let what = format!("remove {} bad blocks of {folder}", names.len());
            link_format::aside_failed(&what, &format!("{err:#}"));
        }
        removed.is_ok()
    }

    /// The events of entries `seqs`, by number, each from its own object,
    /// a part at a time: an error once it's past `until` with some left.
    fn events_alone(
        &self,
        thread: &str,
        seqs: &[u64],
        until: Option<Instant>,
    ) -> anyhow::Result<BTreeMap<u64, Value>> {
        let mut events = BTreeMap::new();
        for part in seqs.chunks(READ_AT_ONCE) {
            ensure!(
                until.is_none_or(|until| Instant::now() < until),
                "it's a long conversation, and its older events are being gathered so it reads \
                 sooner: try again in a minute"
            );
            for (seq, bytes) in self.each(thread, part)? {
                events.insert(seq, numbered(&bytes, seq)?);
            }
        }
        Ok(events)
    }

    /// Entries `seqs`, by number, each from its own object.
    fn each(&self, thread: &str, seqs: &[u64]) -> anyhow::Result<BTreeMap<u64, Vec<u8>>> {
        let names: Vec<String> = seqs.iter().map(|seq| self.event(thread, *seq)).collect();
        let folder = format!("{}{EVENTS}", self.conversation(thread));
        let mut kept = self.store.get_many(&folder, &names)?;
        Ok(seqs
            .iter()
            .zip(&names)
            .filter_map(|(seq, name)| Some((*seq, kept.remove(name)?.0)))
            .collect())
    }
}

/// The group that entry `seq` is in: 1 to [`BLOCK_GROUP`] are the first's.
fn group(seq: u64) -> u64 {
    seq.saturating_sub(1) / BLOCK_GROUP
}

/// The conversation to fold ([`Objects::fold`]) once `request` is answered
/// `reply`: one an event was added to that begins a group.
pub fn to_fold<'a>(request: &'a Request, reply: &Reply) -> Option<&'a str> {
    match (request, reply) {
        (Request::Append { thread, event, .. }, Reply::Done) => {
            let seq = seq_of(event)?;
            (group(seq) != group(seq.saturating_sub(1))).then_some(thread)
        }
        _ => None,
    }
}

/// The entries that blocks are yet to be made of, a list each: those of
/// finished groups that no block holds, in as few blocks as they fit. A
/// block that no read would take ([`worthwhile`]) isn't made.
fn planned(listing: &Listing) -> Vec<Vec<u64>> {
    if !listing.timed() {
        return Vec::new();
    }
    let newest = listing.entries.keys().last().map_or(0, |seq| group(*seq));
    let mut plan: Vec<Vec<u64>> = Vec::new();
    let mut bytes = 0;
    // Whether the next entry begins a block, as after one already made.
    let mut begins = true;
    let mut blocks: Vec<&Block> = listing.blocks.iter().collect();
    blocks.sort_unstable_by_key(|block| block.first);
    let mut blocks = blocks.into_iter().peekable();
    // The last number that a block which starts by here holds.
    let mut held = 0;
    for (&seq, &(size, _)) in &listing.entries {
        if group(seq) >= newest {
            break;
        }
        while let Some(block) = blocks.next_if(|block| block.first <= seq) {
            held = held.max(block.last);
        }
        if seq <= held {
            begins = true;
            continue;
        }
        let fits = |at: &Vec<u64>| {
            at.last().is_some_and(|last| group(*last) == group(seq)) && bytes + size < BLOCK_BYTES
        };
        match plan.last_mut().filter(|at| !begins && fits(at)) {
            Some(block) => {
                block.push(seq);
                bytes += size + 1;
            }
            None => {
                plan.push(vec![seq]);
                bytes = size + 1;
            }
        }
        begins = false;
    }
    plan.retain(|entries| entries.len() > BLOCK_SPARES);
    plan
}

/// The blocks to read of `listing` from number `first` on: each spares
/// [`BLOCK_SPARES`] requests or more, and no two overlap. Of two that do,
/// the one that starts first, then the longer.
fn worthwhile(listing: &Listing, first: u64) -> Vec<Block> {
    if !listing.timed() {
        return Vec::new();
    }
    let mut blocks: Vec<Block> = listing
        .blocks
        .iter()
        .filter(|block| {
            let from = first.max(block.first);
            from <= block.last && listing.entries.range(from..=block.last).count() > BLOCK_SPARES
        })
        .cloned()
        .collect();
    blocks.sort_by_key(|block| (block.first, std::cmp::Reverse(block.last)));
    let mut end = 0;
    blocks.retain(|block| {
        let after = block.first > end;
        if after {
            end = block.last;
        }
        after
    });
    blocks
}

/// `events`, by number, from number `first` on, or the number that's
/// missing and the next one there.
pub(super) fn events_of(
    events: BTreeMap<u64, Value>,
    first: u64,
) -> Result<Vec<Value>, (u64, u64)> {
    (first..)
        .zip(events)
        .map(|(next, (seq, event))| match seq == next {
            true => Ok(event),
            false => Err((next, seq)),
        })
        .collect()
}
