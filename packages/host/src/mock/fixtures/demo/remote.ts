import { wire } from "../../wire";
import { settings as local } from "./settings";

export const binaries = {
  claude: wire("ProviderBinary", { path: "/home/demo/.local/bin/claude", version: "2.1.280 (Claude Code)" }),
  codex: wire("ProviderBinary", { path: "/usr/local/bin/codex", version: "codex-cli 0.158.0" }),
  opencode: wire("ProviderBinary", { path: "/home/demo/.opencode/bin/opencode", version: "2.0.24" }),
  pi: wire("ProviderBinary", { path: "/home/demo/.npm-global/bin/pi", version: "pi 0.60.0" }),
};

export const settings = wire("SettingsState", {
  revision: 1,
  settings: {
    ...structuredClone(local.settings),
    "models.defaults": {
      defaultHarness: "claude",
      defaultModels: { claude: "claude:sonnet-5-5", codex: "codex:gpt-6-1" },
      defaultModelSettings: {},
    },
    "models.lastUsed": { harness: "codex", model: "codex:gpt-6-1", settingsByHarness: {} },
    "providers.claudeHooks": false,
  },
});
