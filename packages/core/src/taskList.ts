/** A task list entry; the wire's `unknown` status is dropped before it gets here, as the desktop's mapper does. */
export type TaskListItem = { text: string; status: TaskListItemStatus };
export type TaskListItemStatus = "pending" | "in_progress" | "completed" | "cancelled";

export function taskListText(items: TaskListItem[]): string {
  return items
    .map((item) => `${taskListMark(item.status)} ${item.text}`)
    .join("\n");
}

export function taskListProgressLabel(items: TaskListItem[]): string {
  const completed = items.filter((item) => item.status === "completed").length;
  const actionable = items.filter((item) => item.status !== "cancelled").length;
  if (actionable > 0 && completed === actionable) return "Complete";
  return `${completed} of ${actionable || items.length}`;
}

function taskListMark(status: TaskListItemStatus): string {
  if (status === "completed") return "[x]";
  if (status === "in_progress") return "[~]";
  if (status === "cancelled") return "[-]";
  return "[ ]";
}
