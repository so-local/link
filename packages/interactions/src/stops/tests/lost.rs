//! What's lost, whoever finds it, and what can't be read beside it.

use super::*;
use crate::whole::steps;

/// A connection takes a message's number, and so is the first to look.
#[test]
fn a_resume_lifts_no_loss_that_only_another_program_found() {
    let (root, mut stops) = stops("found-by-another");
    does(&stops, CHAT, Change::Pause);
    let before = work(&stops);
    // Not in the millisecond of the pause.
    stops.clock = || clock() + 1000;
    std::fs::write(chats_file(&root, CHAT), "").unwrap();
    std::fs::remove_file(number_file(&root)).unwrap();
    stops.agents().unwrap();
    does(&stops, OTHER, Change::Resume);
    assert_eq!(holds(&stops, before), Some(Holds::Lost));
    // Whichever looks, it's there to be told of.
    let lost = stops.agents().unwrap().lost.unwrap();
    assert!(!lost.told);
    let deleted = stops.deleted(CHAT, Number(1));
    let seen = [stops.make(), deleted, stops.news(OTHER)];
    for news in seen.into_iter().chain([stops.all().map(|all| all.news)]) {
        assert_eq!(news.unwrap().lost, Some(lost));
    }
}

fn long_ago(stops: &Stops, chat: &str) {
    let mut stop = stops.stop_of(chat).unwrap().unwrap();
    stop.at -= DELETED_SECS;
    set_stop(stops, &stop);
}

#[test]
fn a_pause_made_as_its_chat_is_deleted_lasts() {
    for (change, why) in [
        (Change::Pause, Holds::Paused),
        (Change::Archive, Holds::Archived),
    ] {
        let (_root, stops) = stops("pause-deleting");
        let deletion = does(&stops, CHAT, Change::Delete).deleting.unwrap();
        does(&stops, CHAT, change);
        stops.deleted(CHAT, deletion).unwrap();
        long_ago(&stops, CHAT);
        stops.sweep().unwrap();
        assert_eq!(holds(&stops, work(&stops)), Some(why));
    }
}

#[test]
fn a_strangers_file_among_the_stops_is_no_loss() {
    let (root, stops) = stops("stranger");
    does(&stops, CHAT, Change::Stop);
    let short = key(CHAT)[1..].to_string();
    for name in ["notes", "of", &short, &key(OTHER).to_uppercase()] {
        let at = root.join(format!("a1/stops/of/{name}.json"));
        std::fs::write(&at, "mine").unwrap();
        stops.all().unwrap();
        assert_eq!(stops.news(CHAT).unwrap().lost, None, "{name}");
        assert_eq!(std::fs::read_to_string(at).unwrap(), "mine");
    }
}

/// Its one stop was damaged and set aside, and then the number went.
#[test]
fn an_agent_whose_only_stop_was_damaged_isnt_new() {
    let (root, stops) = stops("not-new");
    does(&stops, CHAT, Change::Pause);
    std::fs::write(chats_file(&root, CHAT), "").unwrap();
    stops.agents().unwrap();
    stops.all().unwrap();
    std::fs::remove_file(number_file(&root)).unwrap();
    stops.make().unwrap();
    assert!(stops.news(CHAT).unwrap().lost.is_some());
}

#[test]
fn a_stop_counts_for_whoever_opened_the_folder_earlier() {
    let (root, stops) = stops("replaced");
    let before = work(&stops);
    std::fs::rename(root.join("a1"), root.join("away")).unwrap();
    let again = Stops::of(root.path(), "a1").unwrap();
    again.make().unwrap();
    does(&again, CHAT, Change::Stop);
    assert_eq!(holds(&stops, before), Some(Holds::Stopped));
}

/// It's lost again as its owner is told of the first.
#[test]
fn telling_of_one_loss_says_nothing_of_the_next() {
    let (root, stops) = stops("lost-twice");
    does(&stops, CHAT, Change::Pause);
    std::fs::remove_file(number_file(&root)).unwrap();
    let first = stops.agents().unwrap().lost.unwrap();
    std::fs::write(chats_file(&root, CHAT), "").unwrap();
    let next = stops.news(CHAT).unwrap().lost.unwrap();
    assert!(next.below > first.below);
    stops.told(first).unwrap();
    assert_eq!(does(&stops, CHAT, Change::Resume).lost, Some(next));
    // Whoever heard of it earlier takes this as the newer.
    let heard = stops.agents().unwrap();
    assert!(stops.told(next).unwrap().number > heard.number);
}

/// Every other chat goes on, and what it says isn't lost.
#[test]
fn a_newer_releases_stop_holds_its_own_chat_alone() {
    let (root, stops) = stops("newer-beside");
    does(&stops, CHAT, Change::Pause);
    does(&stops, OTHER, Change::Stop);
    let at = chats_file(&root, CHAT);
    let text = std::fs::read_to_string(&at).unwrap();
    let newer = text.replacen("\"schema\":1", "\"schema\":2", 1);
    std::fs::write(&at, &newer).unwrap();
    let all = stops.all().unwrap();
    assert_eq!(all.newer, [File::Of(key(CHAT))]);
    assert_eq!(all.stops.len(), 1);
    assert_eq!(all.news.lost, None);
    stops.sweep().unwrap();
    // Where it's taken, what it says is lost.
    assert!(stops.carried().unwrap().lost);
    let brings = stops.carried().unwrap();
    // The number is made again beside it, and other chats go on.
    std::fs::remove_file(number_file(&root)).unwrap();
    let lost = stops.agents().unwrap().lost;
    assert!(lost.is_some());
    assert_eq!(stops.look(OTHER, work(&stops)).unwrap().0, None);
    // One that arrives doesn't write over it.
    let mut brings = brings;
    let mut one = brings.stops[0].clone();
    one.conversation = CHAT.into();
    brings.stops.push(one);
    stops.take(brings).unwrap();
    assert_eq!(std::fs::read_to_string(&at).unwrap(), newer);
}

/// Another program holds the lock and was halted.
#[test]
fn a_lock_thats_never_let_go_is_waited_for_only_so_long() {
    let (_root, stops) = stops("halted");
    let halted = stops.home.writes(Instant::now()).unwrap();
    let late = stops.home.writes(Instant::now()).err().unwrap();
    assert_eq!(late.kind(), std::io::ErrorKind::TimedOut);
    drop(halted);
    let going = stops.home.goes_out(Instant::now()).unwrap();
    assert!(!stops.home.none_going_out(Instant::now()).unwrap());
    drop(going);
    stops.home.writes(Instant::now()).unwrap();
}

#[test]
fn a_new_folder_and_a_file_that_goes_are_synced() {
    let root = TempDir::in_memory("synced");
    let made = steps(|| drop(Folder::of(root.path(), "a1").unwrap()));
    // `stops`, the agent's folder, and the one that holds it.
    assert_eq!(made, ["sync folder"; 3]);
    let stops = Stops::of(root.path(), "a1").unwrap();
    stops.make().unwrap();
    does(&stops, CHAT, Change::Stop);
    let writes = stops.home.writes(Instant::now()).unwrap();
    let file = File::Of(key(CHAT));
    let aside = steps(|| writes.set_aside(&file).unwrap());
    assert_eq!(aside, ["rename", "sync folder"]);
    let gone = steps(|| writes.remove(&File::Number).unwrap());
    assert_eq!(gone.last(), Some(&"sync folder"));
}

/// Its folder was moved away, and nothing says what it held.
#[test]
fn a_folder_thats_gone_is_neither_new_nor_lost() {
    let (root, stops) = stops("gone");
    does(&stops, CHAT, Change::Stop);
    std::fs::rename(root.join("a1"), root.join("away")).unwrap();
    assert!(stops.agents().is_err() && stops.make().is_err());
    assert!(stops.home.read(&File::Of(key(CHAT))).is_err());
    std::fs::rename(root.join("away"), root.join("a1")).unwrap();
    assert_eq!(stops.agents().unwrap().lost, None);
}

/// Its number was damaged and set aside, and then the new one went.
#[test]
fn an_agent_whose_number_was_damaged_isnt_new() {
    let (root, stops) = stops("number-aside");
    std::fs::write(number_file(&root), "").unwrap();
    stops.agents().unwrap();
    std::fs::remove_file(number_file(&root)).unwrap();
    assert!(stops.make().unwrap().lost.is_some());
}

/// A chat was paused, and then the number alone was lost.
#[test]
fn news_of_the_whole_agent_says_nothing_of_a_chat() {
    let (root, stops) = stops("agents-news");
    does(&stops, CHAT, Change::Pause);
    std::fs::remove_file(number_file(&root)).unwrap();
    let paused = stops.news(CHAT).unwrap();
    let lost = paused.lost.unwrap();
    for news in [
        stops.told(lost).unwrap(),
        stops.agents().unwrap(),
        stops.make().unwrap(),
        stops.all().unwrap().news,
        stops.take(stops.carried().unwrap()).unwrap(),
    ] {
        assert!(news.lost.is_some());
        for both in [
            paused.clone().newest(news.clone()),
            news.clone().newest(paused.clone()),
        ] {
            assert!(both.paused, "{news:?}");
            assert_eq!(both.number, news.number.max(paused.number));
        }
    }
}

/// The first erased the log late, once the second was under way.
#[test]
fn a_deletion_finishes_only_itself() {
    let (_root, stops) = stops("deleted-twice");
    let first = does(&stops, CHAT, Change::Delete).deleting.unwrap();
    let second = does(&stops, CHAT, Change::Delete).deleting.unwrap();
    assert_eq!(stops.deleted(CHAT, first).unwrap().deleting, Some(second));
    // A stop that comes meanwhile is no other deletion.
    does(&stops, CHAT, Change::Stop);
    assert_eq!(stops.deleted(CHAT, second).unwrap().deleting, None);
    let third = does(&stops, CHAT, Change::Delete).deleting;
    assert_eq!(stops.deleted(CHAT, second).unwrap().deleting, third);
}
