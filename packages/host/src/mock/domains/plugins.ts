import type { PluginsListResult } from "@minicode/protocol";
import { plugins } from "../fixtures/demo/plugins";
import type { MockDomain } from "../state";

declare module "../state" {
  interface MockSlices { plugins: PluginsListResult }
}

export const pluginsDomain = {
  createSlice: scenario => ({ plugins: structuredClone(scenario === "empty" ? { ...plugins, plugins: [] } : plugins) }),
  methods: {
    "plugins.list": ctx => {
      const enabled = ctx.slice("settings").settings["plugins.enabled"] ?? [];
      const result = structuredClone(ctx.slice("plugins"));
      result.plugins = result.plugins.map(plugin => {
        const entry = enabled.find(item => item.id === plugin.id);
        return {
          ...plugin,
          enabled: !plugin.problem && entry?.digest === plugin.digest,
          changed: !plugin.problem && entry !== undefined && entry.digest !== plugin.digest,
        };
      }).sort((left, right) => left.id < right.id ? -1 : left.id > right.id ? 1 : 0);
      return result;
    },
  },
  topics: {},
} satisfies MockDomain;
