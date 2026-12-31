//! Which commands stop an agent, so that one its own tool gives runs on
//! past that stop. Every command is named: a new one says which it is
//! before it builds.

use link_agent::cli::Command as C;
use link_format::{Note, Out, sentence};
use link_service::apart;

/// Whether `command` stops a running agent here, or may, to start it again.
fn stops_agents(command: &C) -> bool {
    match command {
        C::AgentStart(_)
        | C::AgentStop(_)
        | C::AgentRestart(_)
        | C::AgentDelete(_)
        | C::AgentMove(_)
        | C::AgentRestore(_)
        | C::AgentBackup(_)
        | C::AgentMigrate(_)
        | C::AgentConnect(_)
        | C::AgentDisconnect(_)
        | C::AgentRoute(_)
        | C::AgentSecret(_)
        | C::HarnessSet(_)
        | C::HarnessReset(_)
        | C::HarnessDelete(_)
        | C::HarnessPermissionAdd(_)
        | C::HarnessPermissionRemove(_)
        | C::ModelSet(_)
        | C::ToolAdd(_)
        | C::ToolRemove(_)
        | C::SkillAdd(_)
        | C::SkillRemove(_)
        | C::PermissionAdd(_)
        | C::PermissionRemove(_)
        | C::ShareAdd(_)
        | C::ShareRemove(_)
        | C::WebhookDelete(_)
        | C::MemoryStart(_)
        | C::MemoryStop(_)
        | C::TeamAdd(_)
        | C::TeamCreate(_)
        | C::TeamDelete(_)
        | C::TeamRemove(_)
        | C::TeamStart(_)
        | C::TeamStop(_)
        | C::TeamMove(_)
        | C::TeamRestore(_)
        | C::TeamMemoryStart(_)
        | C::TeamMemoryStop(_) => true,
        // The core gives it, itself run apart by then.
        C::Uninstall(_) => false,
        // It shows its secret once, which a command run apart would write
        // to a log, and restarts the agent only where it can ask, which it
        // can't be from the agent's own tool.
        C::WebhookCreate(_) => false,
        // A move's own steps, which the move runs, itself apart.
        C::AgentReceive(_)
        | C::AgentStateSend(_)
        | C::AgentPause(_)
        | C::AgentResume(_)
        | C::AgentDeliver(_)
        | C::AgentNeeds(_)
        | C::AgentLeft(_)
        | C::TeamReceive(_)
        | C::TeamStateSend(_)
        | C::TeamLeft(_) => false,
        // What serves an agent, until it's stopped.
        C::AgentAcp(_)
        | C::AgentActionBridge(_)
        | C::AgentBridge(_)
        | C::AgentBridges(_)
        | C::AgentContextMcp(_)
        | C::AgentSchedulerServe(_)
        | C::AgentShared(_)
        | C::AgentUnsandboxed(_)
        | C::MemoryConnect(_)
        | C::MemoryServe(_)
        | C::MemoryService(_)
        | C::GuestService(_)
        | C::Answer(_) => false,
        // What makes one, or reads, asks and writes with none stopped.
        C::AgentCreate(_)
        | C::AgentList(_)
        | C::AgentSend(_)
        | C::AgentShow(_)
        | C::BrowserClick(_)
        | C::BrowserClose(_)
        | C::BrowserOpen(_)
        | C::BrowserRead(_)
        | C::BrowserScreenshot(_)
        | C::BrowserScroll(_)
        | C::BrowserSelect(_)
        | C::BrowserType(_)
        | C::ChatAsk(_)
        | C::ChatCompact(_)
        | C::ChatCreate(_)
        | C::ChatExport(_)
        | C::ChatFork(_)
        | C::ChatGet(_)
        | C::ChatGoal(_)
        | C::ChatList(_)
        | C::ChatQueue(_)
        | C::ChatRename(_)
        | C::ChatReset(_)
        | C::ChatResume(_)
        | C::ChatSend(_)
        | C::ChatSet(_)
        | C::ChatShow(_)
        | C::ChatStart(_)
        | C::ChatStatus(_)
        | C::ChatSteer(_)
        | C::ChatStop(_)
        | C::ChatVerbose(_)
        | C::ChatPlaceRemove(_)
        | C::CronCreate(_)
        | C::CronDelete(_)
        | C::CronList(_)
        | C::DesktopClick(_)
        | C::DesktopDrag(_)
        | C::DesktopKey(_)
        | C::DesktopScreenshot(_)
        | C::DesktopScroll(_)
        | C::DesktopType(_)
        | C::FileDefinition(_)
        | C::FileDiagnostics(_)
        | C::FileEdit(_)
        | C::FileGlob(_)
        | C::FileGrep(_)
        | C::FileRead(_)
        | C::FileReferences(_)
        | C::FileWrite(_)
        | C::HarnessPermissionList(_)
        | C::HarnessCheck(_)
        | C::HarnessList(_)
        | C::HarnessRun(_)
        | C::HarnessShow(_)
        | C::LogShow(_)
        | C::MemoryLinks(_)
        | C::MemoryList(_)
        | C::MemoryRead(_)
        | C::MemorySearch(_)
        | C::MemoryShow(_)
        | C::ModelChat(_)
        | C::ModelContext(_)
        | C::ModelCount(_)
        | C::ModelEmbed(_)
        | C::ModelList(_)
        | C::ModelShow(_)
        | C::ModelStatus(_)
        | C::ModelTranscribe(_)
        | C::ModelUsage(_)
        | C::NotepadShow(_)
        | C::PictureShow(_)
        | C::QuestionCreate(_)
        | C::QuestionList(_)
        | C::ReadymadeList(_)
        | C::ShareList(_)
        | C::SkillList(_)
        | C::SkillWrite(_)
        | C::StateExport(_)
        | C::TaskAgent(_)
        | C::TaskList(_)
        | C::TaskRead(_)
        | C::TaskRun(_)
        | C::TaskSend(_)
        | C::TaskStop(_)
        | C::TeamMemberAdd(_)
        | C::TeamBackup(_)
        | C::TeamJoin(_)
        | C::TeamLeave(_)
        | C::TeamList(_)
        | C::TeamShow(_)
        | C::ToolNamespaceList(_)
        | C::ToolList(_)
        | C::WebFetch(_)
        | C::WebSearch(_)
        | C::WebhookList(_)
        | C::WebhookRotate(_)
        | C::SpecShow(_)
        | C::TeamSpecShow(_) => false,
    }
}

/// Whether `command` runs an agent in the terminal it's given in.
fn in_the_foreground(command: &C) -> bool {
    match command {
        C::AgentStart(args) => args.foreground,
        C::AgentRestore(args) => args.foreground,
        C::HarnessSet(args) => args.foreground,
        _ => false,
    }
}

/// Runs `command` apart, where it stops the agent whose own tool gave it:
/// its exit code, none where it runs here. In the foreground there an
/// agent would end with that tool, so it starts in the background.
pub(super) async fn apart(out: &mut Out, command: &C) -> anyhow::Result<Option<i32>> {
    // A restart an agent asked of itself waits for its answer to end.
    if matches!(command, C::AgentRestart(_))
        && let Some(code) = crate::restarting::waited_for_turn().await?
    {
        return Ok(Some(code));
    }
    if !stops_agents(command) {
        return Ok(None);
    }
    if !in_the_foreground(command) || !apart::inside()? {
        return apart::again();
    }
    out.block(Note(sentence!(
        "An agent's own tool gave this, so the agent starts in the background."
    )));
    apart::again_without(Some("--foreground")).map(Some)
}
