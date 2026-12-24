//! Report options windows for this group of reports; see reports.rs for how they plug in.
use super::reports::ReportDialog;
use cd_core::Session;

/// The options window for the report with this internal name, if it belongs to this group and is built.
pub(super) fn open(name: &str, s: &mut Session) -> Option<Result<Box<dyn ReportDialog>, String>> {
    let _ = (name, s);
    None
}
