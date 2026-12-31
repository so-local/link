//! A tool whose program or script an agent wrote runs from a copy Link keeps.

use super::*;

/// The largest script Link keeps a copy of.
const COPY_MAX: u64 = 1 << 20;

/// Has `tool`, run outside every sandbox, run nothing an agent writes: a
/// script its arguments name is copied where none does, shown and asked
/// first, and anything else is refused. `--yes` passes neither.
pub(super) fn keep_from_agents(
    out: &mut Out,
    dir: &std::path::Path,
    tool: &mut tools::Tool,
) -> Result<(), Report> {
    let name = Name::new("tool", &tool.name);
    while let Some(found) = tools::writable::written(&tool.argv, &tool.env, &tool.accepted)? {
        let refused = Report::error(sentence!(
            "{} is in or leads through {}, which an agent writes, and a tool runs outside every \
             sandbox. Nothing changed.",
            link_format::Path::new(&found.named),
            link_format::Path::new(&found.folder)
        ))
        .why(prose!(
            "The agent could change what runs as you. Move it to a folder no agent writes, then \
             add the tool again."
        ))
        .next(
            cmd!("lnk sandbox tool add {} -- <command>", name.clone()),
            "add it from there",
        );
        // One script of its own, which runs the same from a copy.
        let script = found
            .argument
            .filter(|i| *i > 0 && out.can_ask())
            .filter(|i| {
                tool.argv[*i] == found.named.display().to_string()
                    && found
                        .named
                        .metadata()
                        .is_ok_and(|m| m.is_file() && m.len() <= COPY_MAX)
            });
        let Some(argument) = script else {
            // Asked once, of you at your terminal, and kept with the tool.
            let question = link_format::Question::confirm(
                sentence!(
                    "Tool {} runs what an agent writes in {}. Let it, as you, outside every \
                     sandbox?",
                    name.clone(),
                    link_format::Path::new(&found.folder)
                ),
                false,
            );
            if !out.can_ask() || !out.ask(question)? {
                return Err(refused);
            }
            tool.accepted.push(found.folder);
            continue;
        };
        let folder = tools::writable::copies(dir, &tool.name);
        let copy = folder.join(found.named.file_name().unwrap_or_default());
        if copy.display().to_string() == tool.argv[argument] {
            return Err(refused);
        }
        let allowed = out.ask(
            link_format::Question::confirm(
                sentence!(
                    "An agent writes {}. Keep a copy of {} for tool {}, and run that?",
                    link_format::Path::new(&found.folder),
                    link_format::Path::new(&found.named),
                    name.clone()
                ),
                false,
            )
            .why(prose!(
                "Only that one file is copied, to {}. Later changes to the original don't reach \
                 the tool until you add it again.",
                link_format::Path::new(&copy)
            )),
        )?;
        if !allowed {
            return Err(refused);
        }
        let text = std::fs::read(&found.named).within("reading the script")?;
        link_files::create_private_dir(&folder).within("making its folder")?;
        link_files::write_private(&copy, &text).within("keeping the copy")?;
        tool.argv[argument] = copy.display().to_string();
    }
    Ok(())
}
