import type { FullDiskAccess, PermissionsReport } from "@minicode/protocol";
import type { MockContext, MockDomain } from "../state";

declare module "../state" {
  interface MockSlices { permissions: { fullDiskAccess: FullDiskAccess; revision: number } }
}

function report(ctx: MockContext): PermissionsReport {
  const { homeDir, platform } = ctx.slice("backend").description;
  if (platform !== "darwin") return { platform, executable: `${homeDir}/.minicode-public/prod/current/linux-x64/minicode-public-host` };
  return {
    platform,
    executable: `${homeDir}/.minicode-public/prod/current/darwin-arm64/Minicode Public.app/Contents/MacOS/minicode-public-host`,
    fullDiskAccess: ctx.slice("permissions").fullDiskAccess,
    listedAs: "Minicode Public",
  };
}

export const permissionsDomain = {
  createSlice: () => ({ permissions: { fullDiskAccess: "off", revision: 0 } }),
  methods: {
    "backend.permissions.get": (ctx) => report(ctx),
  },
  topics: {
    "backend.permissions": (ctx, _params, sink) => {
      sink.snapshot(report(ctx), String(ctx.slice("permissions").revision));
      return { close() {} };
    },
  },
} satisfies MockDomain;
