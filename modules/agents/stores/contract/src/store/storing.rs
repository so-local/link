//! What keeps an agent's conversations, as its callers call it: the
//! [`Store`] interface, each request typed.

use super::*;

/// What keeps an agent's conversations, as its callers call it: a driver
/// run here ([`Driver`]), or one behind the store bridge ([`Bridged`]).
/// Each call is one [`Request`]; the rest are those calls, typed. A name
/// it answers (a thread, a file's path) is held to what it may be, since
/// a caller makes a path of it and a store's file may be one the agent
/// writes.
pub trait Store: Sync {
    /// Its name, for what it says: the driver's (`sqlite`).
    fn name(&self) -> &str;

    /// One call, its reply: an error when it says one.
    fn call(&self, request: &Request) -> anyhow::Result<Reply>;

    /// The images and documents it keeps beside its conversations: none
    /// for a place that keeps their events alone.
    fn attachments(&self) -> Option<&dyn Attachments> {
        None
    }

    /// The owner's chats' records, kept beside its conversations: none for
    /// a place that keeps their events alone, which say all of one but its
    /// title.
    fn chat_records(&self) -> Option<&dyn ChatRecords> {
        None
    }

    /// [`Request::Append`].
    fn append(&self, agent: &Agent, thread: &str, event: &Value) -> anyhow::Result<Appended> {
        let size = serde_json::to_vec(event)?.len() as u64;
        anyhow::ensure!(
            size <= EVENT_MAX,
            "the event is larger than {EVENT_MAX} bytes"
        );
        let request = Request::Append {
            agent: agent.clone(),
            thread: thread.to_string(),
            event: event.clone(),
        };
        match self.call(&request)? {
            Reply::Done => Ok(Appended::Written),
            Reply::Taken { last } => Ok(Appended::Taken(last)),
            other => unexpected(self.name(), &other),
        }
    }

    /// [`Request::Read`].
    fn read(&self, agent: &Agent, thread: &str, first: u64) -> anyhow::Result<Vec<Value>> {
        let request = Request::Read {
            agent: agent.clone(),
            thread: thread.to_string(),
            first,
        };
        match self.call(&request)? {
            Reply::Events { events } => Ok(events),
            other => unexpected(self.name(), &other),
        }
    }

    /// [`Request::Last`].
    fn last(&self, agent: &Agent, thread: &str) -> anyhow::Result<u64> {
        let request = Request::Last {
            agent: agent.clone(),
            thread: thread.to_string(),
        };
        match self.call(&request)? {
            Reply::Last { last } => Ok(last),
            other => unexpected(self.name(), &other),
        }
    }

    /// [`Request::Threads`].
    fn threads(&self, agent: &Agent) -> anyhow::Result<Vec<Kept>> {
        match self.call(&Request::Threads {
            agent: agent.clone(),
        })? {
            Reply::Threads { threads } => {
                for kept in &threads {
                    check_thread(&kept.thread)
                        .with_context(|| format!("{} answered", self.name()))?;
                }
                Ok(threads)
            }
            other => unexpected(self.name(), &other),
        }
    }

    /// [`Request::Remove`].
    fn remove(&self, agent: &Agent, thread: &str) -> anyhow::Result<()> {
        let request = Request::Remove {
            agent: agent.clone(),
            thread: thread.to_string(),
        };
        match self.call(&request)? {
            Reply::Done => Ok(()),
            other => unexpected(self.name(), &other),
        }
    }

    /// [`Request::Take`].
    fn take(
        &self,
        agent: &Agent,
        thread: &str,
        holder: &str,
        lapse: Duration,
    ) -> anyhow::Result<Took> {
        let request = Request::Take {
            agent: agent.clone(),
            thread: thread.to_string(),
            holder: holder.to_string(),
            lapse_ms: millis(lapse),
        };
        match self.call(&request)? {
            Reply::Took { took } => Ok(took),
            other => unexpected(self.name(), &other),
        }
    }

    /// [`Request::Renew`]: false when the lease isn't `holder`'s.
    fn renew(&self, agent: &Agent, thread: &str, holder: &str) -> anyhow::Result<bool> {
        let request = Request::Renew {
            agent: agent.clone(),
            thread: thread.to_string(),
            holder: holder.to_string(),
        };
        match self.call(&request)? {
            Reply::Done => Ok(true),
            Reply::Lost => Ok(false),
            other => unexpected(self.name(), &other),
        }
    }

    /// [`Request::End`].
    fn end(&self, agent: &Agent, thread: &str, holder: &str) -> anyhow::Result<()> {
        let request = Request::End {
            agent: agent.clone(),
            thread: thread.to_string(),
            holder: holder.to_string(),
        };
        match self.call(&request)? {
            Reply::Done => Ok(()),
            other => unexpected(self.name(), &other),
        }
    }

    /// [`Request::Leases`].
    fn leases(&self, agent: &Agent, lapse: Duration) -> anyhow::Result<Vec<Lease>> {
        let request = Request::Leases {
            agent: agent.clone(),
            lapse_ms: millis(lapse),
        };
        match self.call(&request)? {
            Reply::Leases { leases } => Ok(leases),
            other => unexpected(self.name(), &other),
        }
    }

    /// [`Request::JobPut`]: an error for a job a driver doesn't keep
    /// ([`check_job`]), never sent.
    fn job_put(&self, agent: &Agent, place: Place, job: &Job) -> anyhow::Result<()> {
        check_job(job)?;
        let request = Request::JobPut {
            agent: agent.clone(),
            place,
            job: job.clone(),
        };
        match self.call(&request)? {
            Reply::Done => Ok(()),
            other => unexpected(self.name(), &other),
        }
    }

    /// [`Request::JobGet`].
    fn job_get(&self, agent: &Agent, place: Place, id: &str) -> anyhow::Result<Option<Job>> {
        let request = Request::JobGet {
            agent: agent.clone(),
            place,
            id: id.to_string(),
        };
        match self.call(&request)? {
            Reply::Job { job } => Ok(job),
            other => unexpected(self.name(), &other),
        }
    }

    /// [`Request::JobList`].
    fn job_list(&self, agent: &Agent, place: Place) -> anyhow::Result<Vec<Job>> {
        let request = Request::JobList {
            agent: agent.clone(),
            place,
        };
        match self.call(&request)? {
            Reply::Jobs { jobs } => Ok(jobs),
            other => unexpected(self.name(), &other),
        }
    }

    /// [`Request::JobCount`].
    fn job_count(&self, agent: &Agent, place: Place) -> anyhow::Result<u64> {
        let request = Request::JobCount {
            agent: agent.clone(),
            place,
        };
        match self.call(&request)? {
            Reply::Count { count } => Ok(count),
            other => unexpected(self.name(), &other),
        }
    }

    /// [`Request::JobShift`]: whether it was in `from`.
    fn job_shift(&self, agent: &Agent, id: &str, from: Place, to: Place) -> anyhow::Result<bool> {
        let request = Request::JobShift {
            agent: agent.clone(),
            id: id.to_string(),
            from,
            to,
        };
        match self.call(&request)? {
            Reply::Found { found } => Ok(found),
            other => unexpected(self.name(), &other),
        }
    }

    /// [`Request::JobRemove`]: whether it was there.
    fn job_remove(&self, agent: &Agent, place: Place, id: &str) -> anyhow::Result<bool> {
        let request = Request::JobRemove {
            agent: agent.clone(),
            place,
            id: id.to_string(),
        };
        match self.call(&request)? {
            Reply::Found { found } => Ok(found),
            other => unexpected(self.name(), &other),
        }
    }

    /// [`Request::JobNext`].
    fn job_next(&self, agent: &Agent) -> anyhow::Result<Option<u64>> {
        match self.call(&Request::JobNext {
            agent: agent.clone(),
        })? {
            Reply::Next { next } => Ok(next),
            other => unexpected(self.name(), &other),
        }
    }

    /// [`Request::JobDay`]: the day and how many messages went on it.
    fn job_day(&self, agent: &Agent) -> anyhow::Result<(u64, u32)> {
        match self.call(&Request::JobDay {
            agent: agent.clone(),
        })? {
            Reply::Day { day, sent } => Ok((day, sent)),
            other => unexpected(self.name(), &other),
        }
    }

    /// [`Request::JobSetDay`].
    fn job_set_day(&self, agent: &Agent, day: u64, sent: u32) -> anyhow::Result<()> {
        let request = Request::JobSetDay {
            agent: agent.clone(),
            day,
            sent,
        };
        match self.call(&request)? {
            Reply::Done => Ok(()),
            other => unexpected(self.name(), &other),
        }
    }

    /// [`Request::JobMark`].
    fn job_mark(&self, agent: &Agent) -> anyhow::Result<u64> {
        match self.call(&Request::JobMark {
            agent: agent.clone(),
        })? {
            Reply::Mark { mark } => Ok(mark),
            other => unexpected(self.name(), &other),
        }
    }

    /// [`Request::FileRead`]: the file's bytes and version, none when
    /// there's none.
    fn file_read(&self, agent: &Agent, path: &str) -> anyhow::Result<Option<(Vec<u8>, u64)>> {
        use base64::Engine as _;
        match self.call(&Request::FileRead {
            agent: agent.clone(),
            path: path.to_string(),
        })? {
            Reply::File { file: None } => Ok(None),
            Reply::File { file: Some(file) } => {
                let data = base64::engine::general_purpose::STANDARD
                    .decode(&file.data)
                    .with_context(|| {
                        format!("{} answered a file that isn't base64", self.name())
                    })?;
                anyhow::ensure!(
                    data.len() as u64 <= file_max(path),
                    "{} answered a file larger than {} bytes",
                    self.name(),
                    file_max(path)
                );
                Ok(Some((data, file.version)))
            }
            other => unexpected(self.name(), &other),
        }
    }

    /// [`Request::FileList`]: the paths under `folder`.
    fn file_list(&self, agent: &Agent, folder: &str) -> anyhow::Result<Vec<String>> {
        match self.call(&Request::FileList {
            agent: agent.clone(),
            folder: folder.to_string(),
        })? {
            Reply::Files { files } => {
                anyhow::ensure!(
                    files.len() <= FILES_MAX,
                    "{} answered more than {FILES_MAX} paths",
                    self.name()
                );
                for path in &files {
                    check_file_path(path, false)
                        .with_context(|| format!("{} answered", self.name()))?;
                }
                Ok(files)
            }
            other => unexpected(self.name(), &other),
        }
    }

    /// [`Request::FileWrite`]: an error for a path or a size a driver
    /// doesn't keep, never sent.
    fn file_write(
        &self,
        agent: &Agent,
        path: &str,
        data: &[u8],
        version: u64,
    ) -> anyhow::Result<Written> {
        use base64::Engine as _;
        check_file_path(path, false)?;
        check_file_size(path, data.len())?;
        match self.call(&Request::FileWrite {
            agent: agent.clone(),
            path: path.to_string(),
            data: base64::engine::general_purpose::STANDARD.encode(data),
            version,
        })? {
            Reply::Wrote { version } => Ok(Written::Version(version)),
            Reply::Stale { version } => Ok(Written::Stale(version)),
            other => unexpected(self.name(), &other),
        }
    }

    /// [`Request::FileRemove`]: whether it was removed.
    fn file_remove(&self, agent: &Agent, path: &str, version: u64) -> anyhow::Result<bool> {
        check_file_path(path, false)?;
        match self.call(&Request::FileRemove {
            agent: agent.clone(),
            path: path.to_string(),
            version,
        })? {
            Reply::Found { found } => Ok(found),
            other => unexpected(self.name(), &other),
        }
    }

    /// [`Request::FilesRead`], page after page: every file under
    /// `folder` (`skills/`), its path, bytes and version, in order, in
    /// one call a [`super::BATCH_MAX`] of them.
    fn files_read(
        &self,
        agent: &Agent,
        folder: &str,
    ) -> anyhow::Result<Vec<(String, Vec<u8>, u64)>> {
        use base64::Engine as _;
        check_file_path(folder, true)?;
        let prefix = match folder.ends_with('/') {
            true => folder.to_string(),
            false => format!("{folder}/"),
        };
        let mut files: Vec<(String, Vec<u8>, u64)> = Vec::new();
        loop {
            let after = files.last().map(|(path, _, _)| path.clone());
            let (page, more) = match self.call(&Request::FilesRead {
                agent: agent.clone(),
                folder: folder.to_string(),
                after: after.clone(),
            })? {
                Reply::Read { files, more } => (files, more),
                other => return unexpected(self.name(), &other),
            };
            anyhow::ensure!(
                !more || !page.is_empty(),
                "{} answered no files and more to follow",
                self.name()
            );
            for named in page {
                check_file_path(&named.path, false)
                    .with_context(|| format!("{} answered", self.name()))?;
                // In order, past the last, under the folder, each within
                // its size: an answer that isn't is refused.
                anyhow::ensure!(
                    named.path.starts_with(&prefix)
                        && files.last().is_none_or(|(last, _, _)| named.path > *last),
                    "{} answered {} out of order or outside {}",
                    self.name(),
                    link_format::clean(&named.path),
                    link_format::clean(folder)
                );
                let data = base64::engine::general_purpose::STANDARD
                    .decode(&named.data)
                    .with_context(|| {
                        format!("{} answered a file that isn't base64", self.name())
                    })?;
                anyhow::ensure!(
                    data.len() as u64 <= file_max(&named.path),
                    "{} answered a file larger than {} bytes",
                    self.name(),
                    file_max(&named.path)
                );
                files.push((named.path, data, named.version));
            }
            anyhow::ensure!(
                files.len() <= FILES_MAX,
                "{} answered more than {FILES_MAX} files",
                self.name()
            );
            if !more {
                return Ok(files);
            }
        }
    }

    /// [`Request::FilesWrite`]: each of `files` (its path, bytes, and the
    /// version it's written over, 0 for none) written as
    /// [`Store::file_write`] writes one, in as few calls as
    /// [`super::BATCH_MAX`] allows, all of one collection: what each came
    /// to, in order.
    fn files_write(
        &self,
        agent: &Agent,
        files: &[(String, Vec<u8>, u64)],
    ) -> anyhow::Result<Vec<Written>> {
        use base64::Engine as _;
        let mut written = Vec::with_capacity(files.len());
        let mut rest = files;
        while !rest.is_empty() {
            let mut bytes = 0u64;
            let n = rest
                .iter()
                .take(FILES_MAX)
                .take_while(|(_, data, _)| {
                    bytes += data.len() as u64;
                    bytes <= super::BATCH_MAX
                })
                .count()
                .max(1);
            let (batch, after) = rest.split_at(n);
            rest = after;
            let puts: Vec<super::Put> = batch
                .iter()
                .map(|(path, data, version)| super::Put {
                    path: path.clone(),
                    data: base64::engine::general_purpose::STANDARD.encode(data),
                    version: *version,
                })
                .collect();
            super::check_puts(&puts)?;
            match self.call(&Request::FilesWrite {
                agent: agent.clone(),
                files: puts,
            })? {
                Reply::Versions { versions } => {
                    anyhow::ensure!(
                        versions.len() == batch.len(),
                        "{} answered {} of {} files",
                        self.name(),
                        versions.len(),
                        batch.len()
                    );
                    written.extend(versions.into_iter().map(Written::from));
                }
                other => return unexpected(self.name(), &other),
            }
        }
        Ok(written)
    }

    /// [`Request::FileAppend`]: the file's new version.
    fn file_append(&self, agent: &Agent, path: &str, data: &[u8]) -> anyhow::Result<u64> {
        use base64::Engine as _;
        check_file_path(path, false)?;
        check_file_size(path, data.len())?;
        match self.call(&Request::FileAppend {
            agent: agent.clone(),
            path: path.to_string(),
            data: base64::engine::general_purpose::STANDARD.encode(data),
        })? {
            Reply::Wrote { version } => Ok(version),
            other => unexpected(self.name(), &other),
        }
    }

    /// [`Request::ToolsRead`]: none when nothing narrowed `thread`.
    fn tools_read(&self, agent: &Agent, thread: &str) -> anyhow::Result<Option<Vec<String>>> {
        match self.call(&Request::ToolsRead {
            agent: agent.clone(),
            thread: thread.to_string(),
        })? {
            Reply::Tools { tools } => {
                if let Some(tools) = &tools {
                    check_tools(tools).with_context(|| format!("{} answered", self.name()))?;
                }
                Ok(tools)
            }
            other => unexpected(self.name(), &other),
        }
    }

    /// [`Request::ToolsList`]: each conversation narrowed, by its
    /// thread, and what it may use.
    fn tools_list(&self, agent: &Agent) -> anyhow::Result<BTreeMap<String, Vec<String>>> {
        match self.call(&Request::ToolsList {
            agent: agent.clone(),
        })? {
            Reply::Narrowed { narrowed } => {
                for (thread, tools) in &narrowed {
                    check_thread(thread).with_context(|| format!("{} answered", self.name()))?;
                    check_tools(tools).with_context(|| format!("{} answered", self.name()))?;
                }
                Ok(narrowed)
            }
            other => unexpected(self.name(), &other),
        }
    }

    /// [`Request::ToolsNarrow`]: what `thread` may use now. A driver
    /// answering none, or a tool not in `tools`, has widened it: an
    /// error.
    fn tools_narrow(
        &self,
        agent: &Agent,
        thread: &str,
        tools: &[String],
    ) -> anyhow::Result<Vec<String>> {
        match self.call(&Request::ToolsNarrow {
            agent: agent.clone(),
            thread: thread.to_string(),
            tools: tools.to_vec(),
        })? {
            Reply::Tools { tools: Some(now) } if now.iter().all(|t| tools.contains(t)) => Ok(now),
            Reply::Tools { .. } => bail!("{} widened a conversation's tools", self.name()),
            other => unexpected(self.name(), &other),
        }
    }
}

/// The images and documents of a store's conversations, each a file by
/// its name in its conversation's [`super::folder::PARTS`], which an
/// event names.
pub trait Attachments: Sync {
    /// The names kept of conversation `thread`'s.
    fn names(&self, thread: &str) -> anyhow::Result<Vec<String>>;

    /// `name` of conversation `thread`: none when it isn't there, an
    /// error for one larger than `max`, or that isn't a file.
    fn read(&self, thread: &str, name: &str, max: u64) -> anyhow::Result<Option<Vec<u8>>>;

    /// Keeps `bytes` as `name` of conversation `thread`, over one there.
    fn write(&self, thread: &str, name: &str, bytes: &[u8]) -> anyhow::Result<()>;

    /// Removes `name` of conversation `thread`.
    fn remove(&self, thread: &str, name: &str) -> anyhow::Result<()>;
}

/// The owner's chats' records, each beside its conversation in the
/// agent's folder ([`super::folder::CHAT`]), whichever store its events
/// are in.
pub trait ChatRecords: Sync {
    /// Each chat's record, whether or not anything was said in it.
    /// One that can't be read is said aside, and its events say it again.
    fn all(&self) -> anyhow::Result<Vec<super::folder::ChatRecord>>;

    /// Keeps `record` as its chat's, over one there.
    fn keep(&self, record: &super::folder::ChatRecord) -> anyhow::Result<()>;
}
