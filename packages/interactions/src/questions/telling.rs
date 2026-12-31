//! The chats still to be told what came of a question they were asked.

use super::*;

/// A question that's over, and the chats that haven't heard so.
pub struct Owed<'a> {
    questions: &'a Questions,
    pub settled: Settled,
    /// The chats left to tell.
    pub places: Vec<Place>,
}

impl Questions {
    /// Every settled question with a chat still to tell. A question's
    /// `sent` file outlasts it for this, so whoever dies meanwhile, the
    /// agent's bridge finds it here as it starts. Only that bridge asks,
    /// from one place at a time.
    pub fn owed(&self) -> anyhow::Result<Vec<Owed<'_>>> {
        let mut owed = Vec::new();
        for (code, name) in self.sent_and_over()? {
            match self.owed_of(&code, &name) {
                Ok(Some(one)) => owed.push(one),
                // It says nothing to anyone.
                Ok(None) => self.forget_sent(&name),
                Err(err) => {
                    let what = format!("find who to tell what came of the question {code}");
                    link_format::aside_failed(&what, &format!("{err:#}"));
                    if is_unreadable(&err) {
                        self.forget_sent(&name);
                    }
                }
            }
        }
        Ok(owed)
    }

    /// Notes that `question`, as `code`, reached the chat at `place`,
    /// whether it still waits or is over. A chat that's been told what
    /// came of it isn't owed that again. Only the agent's bridge does.
    pub fn noted(&self, code: &str, question: &RequestId, place: &Place) -> anyhow::Result<()> {
        let name = format!("{code}{SENT}");
        let sent = read::<Sent>(&self.open, &name)?;
        if let Some(mut sent) = sent.filter(|sent| sent.question == *question)
            && let Some(one) = sent.places.iter_mut().find(|one| one.route == place.route)
        {
            one.clone_from(place);
            replace(&self.open, &name, &print_json(&sent)?)
                .with_context(|| format!("writing {name}"))?;
        }
        if let Some((at, mut settled)) = self.settled_found(code)?
            && settled.ending.question == *question
            && add(&mut settled.places, std::slice::from_ref(place))
        {
            self.rewrite(&at, &settled)?;
        }
        Ok(())
    }

    /// Writes the settled question at `at` again, as `settled`.
    fn rewrite(&self, (asker, name): &(String, String), settled: &Settled) -> anyhow::Result<()> {
        let folder = self.settled_folder(asker)?;
        let folder = folder.context("its folder of settled questions is gone")?;
        replace(&folder, name, &print_json(settled)?).with_context(|| format!("writing {name}"))
    }

    /// The `sent` files whose question is over, each with its code.
    pub(super) fn sent_and_over(&self) -> anyhow::Result<Vec<(String, String)>> {
        let mut sent: Vec<_> = names(&self.open)?
            .into_iter()
            .filter_map(|name| Some((name.strip_suffix(SENT)?.to_string(), name)))
            .filter(|(code, _)| is_code(code))
            .collect();
        if sent.is_empty() {
            return Ok(sent);
        }
        // A question comes before that file, so one that isn't listed
        // after it is over.
        let open = self.codes()?;
        sent.retain(|(code, _)| !open.contains(code));
        sent.sort();
        Ok(sent)
    }

    fn owed_of(&self, code: &str, name: &str) -> anyhow::Result<Option<Owed<'_>>> {
        let Some((at, mut settled)) = self.settled_found(code)? else {
            return Ok(None);
        };
        let places = match read::<Sent>(&self.open, name) {
            Ok(Some(sent)) if sent.question == settled.ending.question => sent.places,
            Ok(_) => return Ok(None),
            // Which of them heard can't be known, so all do.
            Err(err) if is_unreadable(&err) => settled.places.clone(),
            Err(err) => return Err(err),
        };
        // It may have been settled as it was being sent, before the chat
        // and its messages were noted. A reply to one finds it here.
        if add(&mut settled.places, &places)
            && let Err(err) = self.rewrite(&at, &settled)
        {
            let what = format!("note where the question {code} was asked");
            link_format::aside_failed(&what, &format!("{err:#}"));
        }
        Ok((!places.is_empty()).then_some(Owed {
            questions: self,
            settled,
            places,
        }))
    }

    pub(super) fn forget_sent(&self, name: &str) {
        if let Err(err) = remove(&self.open, name) {
            link_format::aside_failed(&format!("remove {name}"), &err);
        }
    }
}

/// Adds to `places` what `known` says of where a question was asked and
/// they don't: a chat, or the messages it took there. Answers whether it
/// added any.
fn add(places: &mut Vec<Place>, known: &[Place]) -> bool {
    let mut added = false;
    for place in known {
        match places.iter_mut().find(|one| one.route == place.route) {
            None => places.push(place.clone()),
            Some(one) if place.sent && one != place => one.clone_from(place),
            Some(_) => continue,
        }
        added = true;
    }
    added
}

impl Owed<'_> {
    /// Notes that the chat at `place` was told, or is given up on. A
    /// bridge that dies before this tells it again.
    pub fn told(&mut self, place: &Place) -> anyhow::Result<()> {
        let left: Vec<_> = self
            .places
            .iter()
            .filter(|one| *one != place)
            .cloned()
            .collect();
        let name = format!("{}{SENT}", self.settled.code);
        let open = &self.questions.open;
        if left.is_empty() {
            remove(open, &name).with_context(|| format!("removing {name}"))?;
        } else {
            let sent = Sent {
                question: self.settled.ending.question.clone(),
                places: left.clone(),
            };
            replace(open, &name, &print_json(&sent)?).with_context(|| format!("writing {name}"))?;
        }
        self.places = left;
        Ok(())
    }
}
