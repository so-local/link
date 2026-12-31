use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use link_test_kit::TempDir;

use super::*;
use crate::whole::{killed_after, steps};
use crate::{Actor, InputKind};

mod lost;
mod moved;

const CHAT: &str = "telegram:1";
const OTHER: &str = "telegram:2";

fn stops(name: &str) -> (TempDir, Stops) {
    let root = TempDir::in_memory(name);
    let stops = Stops::of(root.path(), "a1").unwrap();
    stops.make().unwrap();
    (root, stops)
}

fn owner() -> Ingress {
    Ingress {
        actor: Actor::Owner,
        route: CHAT.into(),
        surface: "telegram".into(),
        input_kind: InputKind::Control,
    }
}

/// The owner is told that they were lost.
fn tells(stops: &Stops) {
    let lost = stops.agents().unwrap().lost.unwrap();
    stops.told(lost).unwrap();
}

fn does(stops: &Stops, chat: &str, change: Change) -> News {
    stops.change(chat, change, owner()).unwrap()
}

/// Work made now, for a message of the owner's own.
fn work(stops: &Stops) -> Work {
    Work {
        number: stops.agents().unwrap().number,
        owners: true,
    }
}

fn not_owners(work: Work) -> Work {
    Work {
        owners: false,
        ..work
    }
}

fn holds(stops: &Stops, work: Work) -> Option<Holds> {
    stops.look(CHAT, work).unwrap().0
}

fn set_top(stops: &Stops, top: Top) {
    stops.write_top(&*stops.writes().unwrap(), top).unwrap();
}

fn set_stop(stops: &Stops, stop: &Stop) {
    stops.write_stop(&*stops.writes().unwrap(), stop).unwrap();
}

fn number_file(root: &TempDir) -> std::path::PathBuf {
    root.join("a1/stops/number.json")
}

fn chats_file(root: &TempDir, chat: &str) -> std::path::PathBuf {
    root.join(format!("a1/stops/of/{}.json", key(chat)))
}

#[test]
fn a_stop_ends_whats_from_before_it_for_good_and_nothing_after() {
    let (_root, stops) = stops("stop");
    let before = work(&stops);
    assert_eq!(holds(&stops, before), None);
    does(&stops, CHAT, Change::Stop);
    assert_eq!(holds(&stops, before), Some(Holds::Stopped));
    assert!(Holds::Stopped.for_good());
    assert_eq!(holds(&stops, work(&stops)), None);
    // Another chat's work goes on, whenever it was made.
    assert_eq!(stops.look(OTHER, before).unwrap().0, None);
    // No resume lets it go on, nor any other change.
    for change in [Change::Pause, Change::Resume, Change::Unarchive] {
        does(&stops, CHAT, change);
        assert_eq!(holds(&stops, before), Some(Holds::Stopped), "{change:?}");
    }
    // Work that says no number was made ahead of any stop.
    let unnumbered = Work {
        number: Number::default(),
        owners: true,
    };
    assert_eq!(holds(&stops, unnumbered), Some(Holds::Stopped));
}

#[test]
fn a_pause_and_an_archive_hold_all_until_lifted_and_make_nothing_older() {
    let (_root, stops) = stops("pause");
    let before = work(&stops);
    for (hold, lift, why) in [
        (Change::Pause, Change::Resume, Holds::Paused),
        (Change::Archive, Change::Unarchive, Holds::Archived),
    ] {
        does(&stops, CHAT, hold);
        for work in [before, work(&stops)] {
            assert_eq!(holds(&stops, work), Some(why.clone()));
        }
        assert!(!why.for_good());
        does(&stops, CHAT, lift);
        for work in [before, work(&stops)] {
            assert_eq!(holds(&stops, work), None);
        }
    }
}

/// Each from a program of its own, all at the same moment.
#[test]
fn of_commands_at_once_none_undoes_another() {
    let (root, stops) = stops("at-once");
    for _ in 0..20 {
        does(&stops, CHAT, Change::Resume);
        let before = work(&stops);
        let start = std::sync::Barrier::new(4);
        let numbers: Vec<Number> = std::thread::scope(|scope| {
            let commands = [
                (CHAT, Change::Stop),
                (CHAT, Change::Pause),
                (OTHER, Change::Stop),
                (OTHER, Change::Archive),
            ];
            let runs = commands.map(|(chat, change)| {
                let (root, start) = (&root, &start);
                scope.spawn(move || {
                    let stops = Stops::of(root.path(), "a1").unwrap();
                    start.wait();
                    does(&stops, chat, change).number
                })
            });
            runs.into_iter().map(|run| run.join().unwrap()).collect()
        });
        let mut each = numbers.clone();
        each.sort();
        each.dedup();
        assert_eq!(each.len(), 4, "two have one number: {numbers:?}");
        assert_eq!(stops.agents().unwrap().number, each[3]);
        let chat = stops.stop_of(CHAT).unwrap().unwrap();
        assert!(chat.stopped == numbers[0] && chat.paused);
        assert_eq!(chat.changed, numbers[0].max(numbers[1]));
        let other = stops.stop_of(OTHER).unwrap().unwrap();
        assert!(other.stopped == numbers[2] && other.archived);
        assert_eq!(holds(&stops, before), Some(Holds::Stopped));
    }
}

#[test]
fn a_command_killed_at_any_point_is_done_whole_or_said_to_have_failed() {
    for changes in 0.. {
        let (_root, stops) = stops("killed");
        does(&stops, CHAT, Change::Pause);
        let before = work(&stops);
        let (done, killed) = killed_after(changes, || stops.change(CHAT, Change::Stop, owner()));
        let stop = stops.stop_of(CHAT).unwrap().unwrap();
        // What was there before stays, and nothing counts as lost.
        assert!(stop.paused, "killed after {changes}");
        assert_eq!(stops.news(CHAT).unwrap().lost, None);
        if let Ok(done) = done {
            assert_eq!(stop.stopped, done.number);
        }
        assert!(stops.agents().unwrap().number >= stop.changed.max(before.number));
        // The next one is above whatever the killed one gave.
        let last = stops.agents().unwrap().number;
        assert!(does(&stops, CHAT, Change::Stop).number > last);
        if !killed {
            return;
        }
    }
}

#[test]
fn while_the_stops_are_lost_only_the_owners_own_new_work_starts() {
    let ruined: [fn(&TempDir); 7] = [
        |root| std::fs::remove_file(number_file(root)).unwrap(),
        |root| std::fs::write(number_file(root), "").unwrap(),
        |root| std::fs::write(chats_file(root, CHAT), "").unwrap(),
        |root| std::fs::write(chats_file(root, CHAT), vec![b' '; 100_000]).unwrap(),
        // One chat's file, at another's name.
        |root| {
            std::fs::rename(chats_file(root, OTHER), chats_file(root, CHAT)).unwrap();
        },
        |root| {
            std::fs::remove_file(chats_file(root, CHAT)).unwrap();
            std::os::unix::fs::symlink("/dev/null", chats_file(root, CHAT)).unwrap();
        },
        |root| {
            std::fs::remove_file(number_file(root)).unwrap();
            std::fs::create_dir(number_file(root)).unwrap();
        },
    ];
    for (which, ruin) in ruined.into_iter().enumerate() {
        let (root, stops) = stops("lost");
        does(&stops, CHAT, Change::Pause);
        does(&stops, OTHER, Change::Stop);
        let before = work(&stops);
        ruin(&root);
        assert!(
            matches!(holds(&stops, before), Some(Holds::Lost | Holds::Paused)),
            "{which}"
        );
        // It holds for each of the agent's chats, not only that one's.
        let third = stops.look("cli:main", before).unwrap().0;
        assert_eq!(third, Some(Holds::Lost), "{which}");
        let new = work(&stops);
        assert!(new.number > before.number, "{which}");
        assert_eq!(stops.look("cli:main", new).unwrap().0, None);
        let fired = stops.look("cli:main", not_owners(new)).unwrap().0;
        assert_eq!(fired, Some(Holds::Lost));
        // A stop while they're lost leaves the rest held.
        does(&stops, "cli:main", Change::Stop);
        assert_eq!(
            stops.look("cli:other", before).unwrap().0,
            Some(Holds::Lost)
        );

        tells(&stops);
        does(&stops, CHAT, Change::Resume);
        assert_eq!(holds(&stops, before), None, "{which}");
        let resumed = stops.look("cli:other", not_owners(before)).unwrap().0;
        assert_eq!(resumed, None);
    }
}

/// The chat was paused, and its file is damaged. At no point may a reader
/// take that for a chat that never was.
#[test]
fn a_loss_noticed_and_killed_at_any_point_lets_nothing_older_go() {
    for changes in 0.. {
        let (root, stops) = stops("lost-killed");
        does(&stops, CHAT, Change::Pause);
        let before = work(&stops);
        std::fs::write(chats_file(&root, CHAT), "").unwrap();
        let (_, killed) = killed_after(changes, || stops.look(CHAT, before));
        assert_eq!(
            holds(&stops, before),
            Some(Holds::Lost),
            "killed after {changes}"
        );
        if !killed {
            return;
        }
    }
}

#[test]
fn a_number_no_command_gave_is_refused_alone() {
    let (_root, stops) = stops("above");
    let made = work(&stops);
    let forged = Work {
        number: Number(made.number.0 + 1_000_000),
        owners: true,
    };
    assert_eq!(holds(&stops, forged), Some(Holds::NotGiven));
    assert_eq!(stops.news(CHAT).unwrap().lost, None);
    assert_eq!(holds(&stops, made), None);
}

#[test]
fn a_number_rises_though_the_clock_is_behind_it() {
    let (root, stops) = stops("clock");
    let ahead = Number(clock() + 3_600_000);
    set_top(&stops, Top::new(ahead));
    assert_eq!(does(&stops, CHAT, Change::Stop).number.0, ahead.0 + 1);
    // The same, where only a chat's file says it.
    std::fs::remove_file(number_file(&root)).unwrap();
    assert!(stops.agents().unwrap().number.0 > ahead.0 + 1);
}

/// The owner reads "Stopped" once none is halfway out.
#[test]
fn a_stop_waits_for_a_call_that_goes_out_and_lets_no_later_one() {
    let (root, stops) = stops("going");
    let work = work(&stops);
    let Going::Out(going) = stops.go_out(CHAT, work).unwrap() else {
        panic!("it was held");
    };
    let command = Stops::of(root.path(), "a1").unwrap();
    does(&command, CHAT, Change::Stop);
    let soon = || Instant::now() + Duration::from_millis(20);
    assert!(!command.home.none_going_out(soon()).unwrap());
    // Another chat's goes out beside it, and this one's doesn't.
    let other = stops.go_out(OTHER, work).unwrap();
    assert!(matches!(other, Going::Out(_)));
    let Going::Held(why, news) = stops.go_out(CHAT, work).unwrap() else {
        panic!("it went out");
    };
    assert_eq!(why, Holds::Stopped);
    assert_eq!(news.stopped, stops.agents().unwrap().number);
    drop((going, other));
    assert!(command.none_going_out().unwrap());
}

#[test]
fn a_deleted_chats_new_messages_wait_and_its_stop_goes_after_thirty_days() {
    let (_root, stops) = stops("delete");
    let before = work(&stops);
    does(&stops, CHAT, Change::Archive);
    let deletion = does(&stops, CHAT, Change::Delete).deleting.unwrap();
    let new = work(&stops);
    assert_eq!(holds(&stops, new), Some(Holds::Deleting));
    assert_eq!(holds(&stops, before), Some(Holds::Stopped));
    // One nobody finished is found by whoever starts next.
    let unfinished = stops.all().unwrap().stops;
    assert_eq!(
        unfinished[0].deletion,
        Some(Deletion {
            number: deletion,
            done: false
        })
    );
    stops.sweep().unwrap();
    stops.deleted(CHAT, deletion).unwrap();
    assert_eq!(holds(&stops, new), None);
    assert_eq!(holds(&stops, before), Some(Holds::Stopped));
    stops.sweep().unwrap();
    let mut stop = stops.stop_of(CHAT).unwrap().unwrap();
    stop.at -= DELETED_SECS;
    set_stop(&stops, &stop);
    does(&stops, OTHER, Change::Stop);
    stops.sweep().unwrap();
    let left = stops.all().unwrap().stops;
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].conversation, OTHER);
}

#[test]
fn of_two_pieces_of_news_the_newer_counts_whichever_comes_last() {
    let (root, stops) = stops("news");
    let paused = does(&stops, CHAT, Change::Pause);
    let resumed = does(&stops, CHAT, Change::Resume);
    assert!(!paused.clone().newest(resumed.clone()).paused);
    assert!(!resumed.clone().newest(paused).paused);
    // So is a loss, though its chat never had a stop.
    std::fs::remove_file(number_file(&root)).unwrap();
    let lost = stops.news(OTHER).unwrap();
    assert!(lost.lost.is_some());
    assert_eq!(resumed.clone().newest(lost.clone()), lost);
    let lost = stops.news(CHAT).unwrap();
    assert_eq!(resumed.newest(lost.clone()), lost);
}

#[test]
fn a_chat_may_be_named_anything() {
    let (_root, stops) = stops("names");
    let long = "\u{1}".repeat(MAX_STOPPED_NAME_BYTES);
    for name in ["../../up", "a/b", "", "\u{1f980} room\n", &long] {
        let before = work(&stops);
        does(&stops, name, Change::Stop);
        assert_eq!(stops.look(name, before).unwrap().0, Some(Holds::Stopped));
    }
    assert_eq!(stops.all().unwrap().stops.len(), 5);
    let longer = format!("{long}x");
    assert!(stops.change(&longer, Change::Stop, owner()).is_err());
    // However long what says who stopped it is.
    let by = Ingress {
        route: "\u{1f980}".repeat(100_000),
        ..owner()
    };
    stops.change(&long, Change::Stop, by).unwrap();
    assert_eq!(stops.news(&long).unwrap().lost, None);
}

/// A new machine, where the agent has no number of its own yet.
fn arrives(root: &TempDir) -> Stops {
    Stops::of(&root.join("there"), "a1").unwrap()
}

#[test]
fn an_agent_that_moves_finds_what_it_was_stopped_and_paused_at() {
    let (root, stops) = stops("move");
    let before = work(&stops);
    does(&stops, CHAT, Change::Stop);
    does(&stops, OTHER, Change::Pause);
    let there = arrives(&root);
    there.take(stops.carried().unwrap()).unwrap();
    assert_eq!(there.all().unwrap().stops, stops.all().unwrap().stops);
    assert_eq!(holds(&there, before), Some(Holds::Stopped));
    let paused = there.look(OTHER, before).unwrap().0;
    assert_eq!(paused, Some(Holds::Paused));
    // It isn't lost, and its work's numbers are ones it gave.
    let made = work(&stops);
    assert_eq!(there.look("cli:main", not_owners(made)).unwrap().0, None);
    assert!(does(&there, CHAT, Change::Stop).number > made.number);
}

/// It was there once, and was stopped there too.
#[test]
fn what_an_agent_brings_lifts_nothing_where_it_arrives() {
    let (root, stops) = stops("move-back");
    let there = arrives(&root);
    there.make().unwrap();
    for change in [Change::Pause, Change::Archive, Change::Stop] {
        does(&there, CHAT, change);
    }
    let (was, number) = (there.stop_of(CHAT).unwrap(), there.agents().unwrap().number);
    let mut brings = stops.carried().unwrap();
    brings.number = Number(1);
    brings.stops = vec![Stop {
        stopped: Number(1),
        changed: Number(1),
        paused: false,
        archived: false,
        ..was.clone().unwrap()
    }];
    there.take(brings).unwrap();
    assert!(there.agents().unwrap().number >= number);
    let is = there.stop_of(CHAT).unwrap().unwrap();
    assert!(is.paused && is.archived);
    assert_eq!(is.stopped, was.unwrap().stopped);
}

#[test]
fn stops_that_were_lost_arrive_lost() {
    let (root, stops) = stops("move-lost");
    let before = work(&stops);
    std::fs::remove_file(number_file(&root)).unwrap();
    let there = arrives(&root);
    there.take(stops.carried().unwrap()).unwrap();
    assert_eq!(holds(&there, before), Some(Holds::Lost));
}

/// Until it's all there, nothing older goes.
#[test]
fn an_arrival_killed_at_any_point_lets_nothing_stopped_go() {
    for changes in 0.. {
        let (root, stops) = stops("move-killed");
        // Its old machine's clock is ahead of this one's.
        let ahead = Number(clock() + 3_600_000);
        set_top(&stops, Top::new(ahead));
        let before = work(&stops);
        does(&stops, CHAT, Change::Stop);
        does(&stops, OTHER, Change::Pause);
        let brings = stops.carried().unwrap();
        let there = arrives(&root);
        let (_, killed) = killed_after(changes, || there.take(brings));
        // From its first file on, what isn't here yet counts as lost, and
        // it says how far.
        let top = there.read_file::<Top>(&File::Number).unwrap();
        let files = there.home.conversations().unwrap().len();
        let held = top.is_some_and(|top| top.lost().is_some_and(|lost| lost.below > before.number));
        let whole = files == 2 && top.is_some_and(|top| top.lost().is_none());
        assert!(files == 0 || held || whole, "killed after {changes}");
        for chat in [CHAT, OTHER] {
            let holds = there.look(chat, before).unwrap().0;
            assert!(holds.is_some(), "{chat} went, killed after {changes}");
        }
        if !killed {
            return;
        }
    }
}

#[test]
fn what_was_lifted_elsewhere_stays_lifted_as_the_agent_comes_back() {
    let (root, stops) = stops("move-twice");
    std::fs::remove_file(number_file(&root)).unwrap();
    does(&stops, CHAT, Change::Pause);
    let there = arrives(&root);
    there.take(stops.carried().unwrap()).unwrap();
    tells(&there);
    does(&there, CHAT, Change::Resume);
    stops.take(there.carried().unwrap()).unwrap();
    assert_eq!(stops.look(CHAT, not_owners(work(&stops))).unwrap().0, None);
    assert_eq!(stops.all().unwrap().stops, there.all().unwrap().stops);
}

/// Killed as it arrived where it had been before, it's sent again.
#[test]
fn an_arrival_done_again_after_a_crash_is_whole() {
    for changes in 0.. {
        let (root, stops) = stops("move-again");
        let there = arrives(&root);
        there.take(stops.carried().unwrap()).unwrap();
        let before = work(&stops);
        does(&stops, CHAT, Change::Stop);
        does(&stops, OTHER, Change::Pause);
        let brings = stops.carried().unwrap();
        let was = there.news("cli:main").unwrap();
        let (_, killed) = killed_after(changes, || there.take(brings.clone()));
        // Before its first write it had failed and changed nothing.
        let began = there.news("cli:main").unwrap() != was;
        for chat in [CHAT, OTHER] {
            let holds = there.look(chat, before).unwrap().0;
            assert_eq!(holds.is_some(), began, "{chat}, killed after {changes}");
        }
        there.take(brings).unwrap();
        assert_eq!(there.all().unwrap().stops, stops.all().unwrap().stops);
        let new = not_owners(work(&stops));
        assert_eq!(there.look(CHAT, new).unwrap().0, None);
        if !killed {
            return;
        }
    }
}

/// What a home is asked to do, in order.
struct Told {
    folder: Folder,
    did: std::sync::Arc<std::sync::Mutex<Vec<&'static str>>>,
    full: bool,
    /// What another does right after a chat's file is read.
    then: std::sync::Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

struct Telling<'a>(&'a Told, Box<dyn Writes + 'a>);

impl Told {
    fn did(&self, what: &'static str) {
        self.did.lock().unwrap().push(what);
    }
}

impl Home for Told {
    fn read(&self, file: &File) -> std::io::Result<Option<Vec<u8>>> {
        self.did(match file {
            File::Number => "read number",
            File::Of(_) => "read chat",
        });
        let read = self.folder.read(file);
        if matches!(file, File::Of(_))
            && let Some(then) = self.then.lock().unwrap().take()
        {
            then();
        }
        read
    }

    fn conversations(&self) -> std::io::Result<Vec<File>> {
        self.folder.conversations()
    }

    fn is_new(&self) -> std::io::Result<bool> {
        self.folder.is_new()
    }

    fn writes(&self, until: Instant) -> std::io::Result<Box<dyn Writes + '_>> {
        self.did("lock writes");
        Ok(Box::new(Telling(self, self.folder.writes(until)?)))
    }

    fn goes_out(&self, until: Instant) -> std::io::Result<Held> {
        self.did("lock going");
        self.folder.goes_out(until)
    }

    fn none_going_out(&self, until: Instant) -> std::io::Result<bool> {
        self.folder.none_going_out(until)
    }
}

impl Writes for Telling<'_> {
    fn write(&self, file: &File, bytes: &[u8]) -> std::io::Result<()> {
        self.0.did(match file {
            File::Number => "write number",
            File::Of(_) => "write chat",
        });
        match self.0.full {
            true => Err(std::io::Error::from(std::io::ErrorKind::StorageFull)),
            false => self.1.write(file, bytes),
        }
    }

    fn remove(&self, file: &File) -> std::io::Result<()> {
        self.1.remove(file)
    }

    fn set_aside(&self, file: &File) -> std::io::Result<()> {
        self.1.set_aside(file)
    }
}

#[test]
fn a_stop_is_written_in_order_and_a_look_writes_nothing() {
    let (root, made) = stops("order");
    let did = std::sync::Arc::default();
    let told = |full| {
        Stops::in_home(
            "a1",
            Told {
                folder: Folder::of(root.path(), "a1").unwrap(),
                did: std::sync::Arc::clone(&did),
                full,
                then: Default::default(),
            },
        )
    };
    let took = || std::mem::take(&mut *did.lock().unwrap());
    let before = work(&made);
    let stops = told(false);
    stops.go_out(CHAT, before).unwrap();
    // The conversation first: a loss is written to the number first.
    assert_eq!(took(), ["lock going", "read chat", "read number"]);
    does(&stops, CHAT, Change::Stop);
    let wrote = ["lock writes", "read chat", "read number"];
    assert_eq!(
        took(),
        [&wrote[..], &["write number", "write chat"]].concat()
    );

    // A full disk is told as one, and what held before still does.
    let err = told(true).change(CHAT, Change::Pause, owner()).unwrap_err();
    let kind = err.downcast_ref::<std::io::Error>().unwrap().kind();
    assert_eq!(kind, std::io::ErrorKind::StorageFull);
    assert_eq!(took().last(), Some(&"write number"));
    assert_eq!(holds(&made, before), Some(Holds::Stopped));
}

/// Work made in the millisecond its number was lost in is older too.
#[test]
fn a_number_made_again_is_above_the_clock() {
    let (root, mut stops) = stops("same-moment");
    stops.clock = || 5_000_000_000_000;
    std::fs::remove_file(number_file(&root)).unwrap();
    assert_eq!(stops.agents().unwrap().number, Number(5_000_000_000_001));
    let lost = stops.news(CHAT).unwrap().lost.unwrap();
    assert_eq!(lost.below, Number(5_000_000_000_001));
}

#[test]
fn this_machines_folder_keeps_its_word() {
    let root = TempDir::in_memory("home");
    promises::keeps_its_word(&|| Box::new(Folder::of(root.path(), "a1").unwrap()));
}

#[test]
fn a_command_makes_both_its_files_outlast_a_power_cut() {
    let (_root, stops) = stops("kept");
    let stopped = steps(|| _ = does(&stops, CHAT, Change::Stop));
    assert_eq!(stopped, ["replace", "replace"]);
}

/// Two chats, and every order of what can happen to them. What's heard
/// late or beside a command never sticks: the newest always counts.
#[test]
fn the_newest_news_counts_in_every_order_of_two_chats() {
    type Does = fn(&TempDir, &Stops);
    const ALL: [(&str, Does); 8] = [
        ("stop", |_, stops| _ = does(stops, CHAT, Change::Stop)),
        ("pause", |_, stops| _ = does(stops, CHAT, Change::Pause)),
        ("resume", |_, stops| _ = does(stops, CHAT, Change::Resume)),
        ("delete", |_, stops| _ = does(stops, CHAT, Change::Delete)),
        ("deleted", |_, stops| {
            _ = stops.deleted(CHAT, Number(1)).unwrap();
        }),
        ("resume other", |_, stops| {
            _ = does(stops, OTHER, Change::Resume)
        }),
        ("lose number", |root, _| {
            std::fs::remove_file(number_file(root)).unwrap()
        }),
        ("damage chat", |root, _| {
            std::fs::write(chats_file(root, CHAT), "").unwrap()
        }),
    ];
    for which in 0..ALL.len().pow(3) {
        let order = [which % 8, which / 8 % 8, which / 64].map(|at| ALL[at]);
        let (root, mut stops) = stops("news-orders");
        // Each a moment after the last, as a person's commands are.
        stops.clock = || {
            static TICKS: AtomicU64 = AtomicU64::new(5_000_000_000_000);
            TICKS.fetch_add(10, Ordering::SeqCst)
        };
        does(&stops, CHAT, Change::Pause);
        let look = || {
            let news = stops.news(CHAT).unwrap();
            let stop = stops.stop_of(CHAT).unwrap();
            (news, stop)
        };
        let mut heard = vec![look()];
        for (_, happens) in order {
            happens(&root, &stops);
            heard.push(look());
        }
        let names = order.map(|(name, _)| name);
        let now = &heard.last().unwrap().0;
        for (news, stop) in &heard {
            assert_eq!(&news.clone().newest(now.clone()), now, "{names:?}");
            assert_eq!(&now.clone().newest(news.clone()), now, "{names:?}");
            // A reader that had the chat's file before a command, and the
            // number after it.
            let top = stops.read_file::<Top>(&File::Number).unwrap().unwrap();
            if stop
                .as_ref()
                .is_some_and(|stop| stop.changed > top.lost_at())
            {
                let torn = News::of(top, stop.as_ref());
                assert_eq!(&torn.newest(now.clone()), now, "{names:?}");
            }
        }
    }
}

/// Neither its number nor a pause is taken for lost, and nothing's
/// written.
#[test]
fn a_newer_releases_file_is_refused_and_left_as_it_is() {
    for file in [number_file, |root: &TempDir| chats_file(root, CHAT)] {
        let (root, stops) = stops("newer");
        does(&stops, CHAT, Change::Pause);
        let text = std::fs::read_to_string(file(&root)).unwrap();
        let newer = text.replacen("\"schema\":1", "\"schema\":2", 1);
        assert_ne!(newer, text, "{text}");
        std::fs::write(file(&root), &newer).unwrap();
        let other = std::fs::read(number_file(&root)).unwrap();
        let err = stops
            .look(
                CHAT,
                Work {
                    number: Number(1),
                    owners: true,
                },
            )
            .unwrap_err();
        assert!(link_files::schema::is_newer(&err), "{err:#}");
        assert!(stops.change(CHAT, Change::Resume, owner()).is_err());
        assert_eq!(std::fs::read_to_string(file(&root)).unwrap(), newer);
        assert_eq!(std::fs::read(number_file(&root)).unwrap(), other);
    }
}

/// Its owner wasn't told that they were lost.
#[test]
fn a_resume_that_finds_the_stops_lost_lifts_none_of_it() {
    let (root, stops) = stops("resume-finds");
    let before = work(&stops);
    does(&stops, OTHER, Change::Stop);
    std::fs::write(chats_file(&root, OTHER), "").unwrap();
    std::fs::remove_file(number_file(&root)).unwrap();
    let resumed = does(&stops, CHAT, Change::Resume);
    let lost = resumed.lost.unwrap();
    assert!(!lost.told);
    // Nor does another, until they are.
    assert_eq!(does(&stops, CHAT, Change::Resume).lost, Some(lost));
    assert_eq!(stops.look(OTHER, before).unwrap().0, Some(Holds::Lost));
    assert!(stops.told(lost).unwrap().lost.unwrap().told);
    assert!(does(&stops, CHAT, Change::Resume).lost.is_none());
    assert_eq!(stops.look(OTHER, before).unwrap().0, None);
}

#[test]
fn making_a_number_hides_no_loss() {
    let (root, stops) = stops("make");
    let made = stops.agents().unwrap().number;
    stops.make().unwrap();
    assert_eq!(stops.agents().unwrap().number, made, "it was made again");
    assert_eq!(stops.news(CHAT).unwrap().lost, None);
    does(&stops, CHAT, Change::Pause);
    std::fs::remove_file(number_file(&root)).unwrap();
    stops.make().unwrap();
    assert!(stops.news(CHAT).unwrap().lost.is_some());
}

#[test]
fn a_damaged_file_is_kept_for_a_person_to_look_at() {
    let (root, stops) = stops("aside");
    does(&stops, CHAT, Change::Pause);
    std::fs::write(chats_file(&root, CHAT), "what it said").unwrap();
    stops.agents().unwrap();
    stops.all().unwrap();
    let names = std::fs::read_dir(root.join("a1/stops/of")).unwrap();
    let aside = names
        .map(|entry| entry.unwrap().path())
        .find(|path| path.extension().is_some_and(|end| end == "damaged"))
        .unwrap();
    assert_eq!(std::fs::read_to_string(aside).unwrap(), "what it said");
}

/// It had arrived in part, and its owner stopped a chat there meanwhile.
#[test]
fn an_arrival_done_again_keeps_a_stop_made_there_meanwhile() {
    for changes in 1.. {
        let (root, stops) = stops("move-meanwhile");
        does(&stops, OTHER, Change::Pause);
        let there = arrives(&root);
        let brings = stops.carried().unwrap();
        let (_, killed) = killed_after(changes, || there.take(brings.clone()));
        there.make().unwrap();
        let before = work(&there);
        does(&there, CHAT, Change::Stop);
        there.take(brings).unwrap();
        assert_eq!(holds(&there, before), Some(Holds::Stopped));
        let paused = there.look(OTHER, work(&there)).unwrap().0;
        assert_eq!(paused, Some(Holds::Paused));
        if !killed {
            return;
        }
    }
}

/// Its old machine lost the number, and its clock is far behind.
#[test]
fn a_loss_with_a_clock_behind_arrives_as_one() {
    let (root, mut stops) = stops("move-behind");
    let there = arrives(&root);
    there.take(stops.carried().unwrap()).unwrap();
    does(&there, CHAT, Change::Stop);
    let before = work(&there);
    std::fs::remove_file(number_file(&root)).unwrap();
    stops.clock = || 1;
    let brings = stops.carried().unwrap();
    assert!(brings.lost && brings.number < before.number);
    there.take(brings).unwrap();
    assert_eq!(there.look(OTHER, before).unwrap().0, Some(Holds::Lost));
}

/// An upgrade that converts the file has read it already.
#[test]
fn a_stop_waits_for_an_upgrade_that_converts_its_file() {
    let (root, stops) = stops("upgrade");
    does(&stops, CHAT, Change::Pause);
    let converts = link_files::saved::lock(&chats_file(&root, CHAT)).unwrap();
    let put_back = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let stopping = scope.spawn(|| {
            does(&stops, CHAT, Change::Stop);
            assert!(put_back.load(Ordering::SeqCst), "it didn't wait");
        });
        let read = std::fs::read(chats_file(&root, CHAT)).unwrap();
        // The stop has written its number, and is at its chat's file.
        while stops.agents().unwrap().number == stops.news(CHAT).unwrap().changed {
            std::thread::yield_now();
        }
        std::fs::write(chats_file(&root, CHAT), read).unwrap();
        put_back.store(true, Ordering::SeqCst);
        drop(converts);
        stopping.join().unwrap();
    });
    assert!(stops.stop_of(CHAT).unwrap().unwrap().stopped.0 > 0);
}

/// A reader had the chat's pause, and then it was lost.
#[test]
fn a_stop_lost_as_its_read_is_read_again() {
    let (root, mut stops) = stops("torn");
    // All in one millisecond, so no number tells the two apart.
    stops.clock = || 5_000_000_000_000;
    does(&stops, CHAT, Change::Pause);
    let (chat, number) = (chats_file(&root, CHAT), number_file(&root));
    let folder = Folder::of(root.path(), "a1").unwrap();
    let told = Told {
        did: Default::default(),
        full: false,
        folder,
        then: std::sync::Mutex::new(Some(Box::new(move || {
            std::fs::write(&chat, "").unwrap();
            std::fs::remove_file(&number).unwrap();
            stops.agents().unwrap();
            stops.all().unwrap();
        }))),
    };
    let news = Stops::in_home("a1", told).news(CHAT).unwrap();
    assert!(news.lost.is_some() && !news.paused, "{news:?}");
}

/// On this disk (`cargo test --release -p link-interactions --lib costs --
/// --ignored --nocapture`).
#[test]
#[ignore = "measured by hand, release build"]
fn what_a_look_and_a_stop_cost() {
    const ROUNDS: usize = 1000;
    let root = TempDir::new("costs");
    let stops = Stops::of(root.path(), "a1").unwrap();
    stops.make().unwrap();
    // An agent with a long history of them.
    for n in 0..ROUNDS {
        does(&stops, &format!("telegram:{n}"), Change::Stop);
    }
    let work = work(&stops);
    let measure = |what: &str, run: &dyn Fn()| {
        let mut took: Vec<_> = (0..ROUNDS)
            .map(|_| {
                let start = Instant::now();
                run();
                start.elapsed()
            })
            .collect();
        took.sort();
        let (median, late) = (took[ROUNDS / 2], took[ROUNDS * 95 / 100]);
        println!("{what}: median {median:?}, p95 {late:?}");
    };
    let goes = |chat: &str| _ = stops.go_out(chat, work).unwrap();
    measure("a call, never stopped", &|| goes("cli:main"));
    measure("a call, stopped once", &|| goes(CHAT));
    measure("a stop", &|| _ = does(&stops, CHAT, Change::Stop));
}
