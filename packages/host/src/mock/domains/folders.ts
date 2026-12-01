import type { FoldersState } from "@minicode/protocol";
import * as demo from "../fixtures/demo/folders";
import * as empty from "../fixtures/empty/folders";
import * as stress from "../fixtures/stress/folders";
import { localWorld } from "../worldDescriptor";
import { folderFixtures } from "../contextFixtures";
import type { MockContext, MockDomain } from "../state";

declare module "../state" { interface MockSlices { folders: FoldersState } }
const fixtures = { demo, empty, stress, agents: demo };
function projectState(ctx: MockContext, projectId: string): FoldersState {
  if (!ctx.slice("projects").some((project) => project.id === projectId)) ctx.fail("not_found", "project_not_found", `Unknown project ${projectId}`);
  const state = ctx.slice("folders");
  return { revision: state.revision, folders: (state.folders ?? []).filter((folder) => folder.projectId === projectId).sort((a, b) => a.sort - b.sort) };
}
function publish(ctx: MockContext, projectId: string): FoldersState {
  ctx.slice("folders").revision++;
  const state = projectState(ctx, projectId);
  ctx.publish("folders", (params) => params.projectId === projectId, { kind: "event", data: state, cursor: String(state.revision) });
  return state;
}
export const foldersDomain = {
  createSlice: (scenario, _workspace, world = localWorld(scenario)) => ({ folders: folderFixtures(fixtures[scenario].folders, world) }),
  methods: {
    "folders.upsert": (ctx, { folder }) => {
      projectState(ctx, folder.projectId);
      const state = ctx.slice("folders");
      const owner = (state.folders ?? []).find((item) => item.id === folder.id);
      if (owner && owner.projectId !== folder.projectId) ctx.fail("bad_request", "folder_in_other_project", `Folder ${folder.id} belongs to another project`);
      const members = [...new Set(folder.sessionIds ?? [])];
      for (const id of members) {
        const session = ctx.slice("sessions").get(id);
        if (session && session.projectId !== folder.projectId) ctx.fail("bad_request", "session_in_other_project", `Session ${id} belongs to another project`);
      }
      state.folders = (state.folders ?? []).filter((item) => item.id !== folder.id).map((item) => item.projectId === folder.projectId ? { ...item, sessionIds: (item.sessionIds ?? []).filter((id) => !members.includes(id)) } : item);
      state.folders.push({ ...structuredClone(folder), sessionIds: members });
      state.folders = state.folders.filter((item) => item.projectId !== folder.projectId || (item.sessionIds ?? []).length > 0);
      return publish(ctx, folder.projectId);
    },
    "folders.delete": (ctx, { projectId, folderId }) => {
      projectState(ctx, projectId);
      ctx.slice("folders").folders = (ctx.slice("folders").folders ?? []).filter((folder) => folder.projectId !== projectId || folder.id !== folderId);
      return publish(ctx, projectId);
    },
    "folders.assign": (ctx, { projectId, sessionId, folderId, sort }) => {
      const state = projectState(ctx, projectId);
      const session = ctx.slice("sessions").get(sessionId);
      if (session && session.projectId !== projectId) ctx.fail("bad_request", "session_in_other_project", `Session ${sessionId} belongs to another project`);
      const target = folderId ? (state.folders ?? []).find((folder) => folder.id === folderId) : undefined;
      if (folderId && !target) ctx.fail("not_found", "folder_not_found", `Unknown folder ${folderId}`);
      for (const folder of state.folders ?? []) folder.sessionIds = (folder.sessionIds ?? []).filter((id) => id !== sessionId);
      if (target) target.sessionIds!.splice(sort ?? target.sessionIds!.length, 0, sessionId);
      ctx.slice("folders").folders = (ctx.slice("folders").folders ?? []).filter((folder) => folder.projectId !== projectId || (folder.sessionIds ?? []).length > 0);
      publish(ctx, projectId); return { ok: true };
    },
  }, topics: {
    folders: (ctx, { projectId }, sink) => { const state = projectState(ctx, projectId); sink.snapshot(state, String(state.revision)); return { close() {} }; },
  },
} satisfies MockDomain;
