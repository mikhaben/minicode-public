import { describe, expect, it } from "vitest";
import { taskListProgressLabel, taskListText } from "./taskList";

describe("task lists", () => {
  it("keeps a searchable text representation", () => {
    const items = [
      { text: "Inspect", status: "completed" as const },
      { text: "Implement", status: "in_progress" as const },
      { text: "Verify", status: "pending" as const },
    ];
    expect(taskListText(items)).toBe("[x] Inspect\n[~] Implement\n[ ] Verify");
  });

  it("summarizes progress without counting cancelled tasks", () => {
    expect(
      taskListProgressLabel([
        { text: "One", status: "completed" },
        { text: "Two", status: "cancelled" },
      ]),
    ).toBe("Complete");
    expect(
      taskListProgressLabel([
        { text: "One", status: "completed" },
        { text: "Two", status: "pending" },
      ]),
    ).toBe("1 of 2");
  });
});
