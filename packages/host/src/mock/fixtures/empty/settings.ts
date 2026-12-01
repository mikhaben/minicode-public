import { wire } from "../../wire";

export const settings = wire("SettingsState", {
  revision: 0,
  settings: {
    "worktrees.branchNamingMode": "static", "worktrees.branchPrefix": "mc", "worktrees.branchInstructions": "",
    "worktrees.deleteWithSession": false, "worktrees.deleteMerged": false, "worktrees.inactiveDays": null,
    "worktrees.settledDays": null, "worktrees.deleteUnchanged": false,
    "worktrees.keepLocalChanges": "uncommitted-changes", "worktrees.keepUnpushed": true,
    "providers.binaryPaths": {}, "providers.dataFolders": {}, "sessions.followUpBehavior": "steer",
    "sessions.idleCompaction": true,
    "sessions.autoArchiveDays.minicode": null, "sessions.autoArchiveDays.minibot": 7,
    "models.defaults": { defaultModels: {}, defaultModelSettings: {} },
    "models.lastUsed": { settingsByHarness: {} },
    "models.favorites": [],
    "models.pickerHidden": [],
    "models.fallbacks": [],
    "plugins.enabled": [],
    "providers.claudeHooks": true,
    "notifications.projects": {}, "notifications.catalog": [], "notifications.push": true,
    "inbox.scope": null,
    "agents.disableBuiltinSubagents": false,
    "machines.updateMode": "manual",
  },
});
