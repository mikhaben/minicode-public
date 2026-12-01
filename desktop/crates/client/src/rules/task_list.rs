use minicode_protocol::sessions::{TaskItem, TaskStatus};

pub const COMPLETE: &str = "Complete";

pub fn shown_task_items(items: &[TaskItem]) -> Vec<&TaskItem> {
    items
        .iter()
        .filter(|item| item.status != TaskStatus::Unknown)
        .collect()
}

pub fn task_list_progress_label(items: &[TaskItem]) -> String {
    let shown = shown_task_items(items);
    let completed = shown
        .iter()
        .filter(|item| item.status == TaskStatus::Completed)
        .count();
    let actionable = shown
        .iter()
        .filter(|item| item.status != TaskStatus::Cancelled)
        .count();
    if actionable > 0 && completed == actionable {
        return COMPLETE.to_owned();
    }
    let of = if actionable > 0 {
        actionable
    } else {
        shown.len()
    };
    format!("{completed} of {of}")
}
