import type { ExtensionAPI } from "@earendil-works/pi-coding-agent";

// Holds each edit and write at Minicode's checkpoint gates. The dialog is answered by Minicode
// and never shown; its placeholder carries the tool event.
export default function (pi: ExtensionAPI) {
  for (const phase of ["tool_call", "tool_result"] as const) {
    pi.on(phase, async (event: any, ctx: any) => {
      if (!["edit", "write"].includes(event.toolName) || !ctx.hasUI) return;
      await ctx.ui.input("minicode.checkpoint", JSON.stringify({ phase, event }), { timeout: 60000 });
    });
  }
}
