import { wire } from "../../wire";

export const plugins = wire("PluginsListResult", {
  folder: "/synthetic/minicode/plugins",
  truncated: false,
  plugins: [
    {
      id: "broken", badges: [], digest: "", enabled: false, changed: false,
      problem: "badges must contain between 1 and 4 entries",
    },
    {
      id: "ci-status", name: "CI status", version: "1.0.0",
      badges: [{ key: "status", command: ["./status.sh"] }],
      digest: "c".repeat(64), enabled: false, changed: false,
      lastError: { at: 0, badgeKey: "status", message: "Command exited with status 1" },
    },
    {
      id: "edited", name: "Edited plugin", version: "1.0.0",
      badges: [{ key: "status", command: ["./status.sh"] }],
      digest: "e".repeat(64), enabled: false, changed: true,
    },
    {
      id: "git-dirty", name: "Git changes", version: "1.0.0",
      badges: [{ key: "changes", command: ["./changes.sh"] }],
      digest: "a".repeat(64), enabled: false, changed: false,
    },
  ],
});
