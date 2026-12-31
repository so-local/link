//! What Link made outside its own folders, which an uninstall takes away.

use super::*;

/// Removes what Link made outside its own folders, now that nothing of its
/// own runs: the folders of sandbox runs that were killed, and those of its
/// services' files, where nothing else is in them. A run that goes on in
/// another terminal keeps its folders, and is said.
pub(super) fn leave_no_folders(out: &mut Out) {
    match link_files::run_folders::left() {
        Ok(left) => {
            left.ended.iter().for_each(|folder| remove(out, folder));
            if !left.running.is_empty() {
                out.block(Report::warning(sentence!(
                    "A command still runs in a sandbox, so {} stays: the command removes it as it ends.",
                    Value::List(
                        (left.running.iter())
                            .map(|folder| Shown::new(folder).into())
                            .collect()
                    )
                )));
            }
        }
        Err(err) => out.block(failed(
            sentence!("Couldn't look for what sandboxes left in the temporary folder."),
            err,
        )),
    }
    if let Err(err) = link_service::forget_folders() {
        out.block(failed(
            sentence!("Couldn't remove the folder of Link's services."),
            err,
        ));
    }
}
