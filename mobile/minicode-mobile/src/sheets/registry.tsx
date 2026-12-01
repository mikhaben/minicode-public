import type { ModalEntry } from '@minicode/modals';
import { WorktreeChoiceSheet, type WorktreeChoiceProps } from './WorktreeChoiceSheet';
import { host } from '@minicode/host';
import type { AgentModel, FileText, GitBranches, HostDirectory, HostProject, McpServer, Note } from '@minicode/protocol';
import type { AccessMode, MachineIconName, Skill, SkillCatalog } from '@minicode/core';
import type { AttachChoice } from '../chat/attachments/useUploads';
import { savedMachines } from '../data/machineList';
import { BrowseSheet, type BrowseSheetProps } from './BrowseSheet';
import {
  AppearanceResetSheet, DisconnectConfirmSheet, NoteDeleteSheet, NoteDiscardSheet, OperatorConfirmSheet, ResetConfirmSheet, StopAllSheet,
  type DisconnectConfirmProps, type NoteDeleteProps, type OperatorConfirmProps, type ResetConfirmProps, type StopAllProps,
} from './ConfirmSheet';



import { FallbackActionsSheet, type FallbackActionsProps, type FallbackSheetAction } from './FallbackActionsSheet';

import { AccessSheet, type AccessSheetProps } from './AccessSheet';
import { AttachNotesSheet, AttachSheet, CommandsSheet, commandsCatalog, type AttachNotesProps, type AttachSheetProps, type CommandsSheetProps } from './AttachSheets';
import { AgentsSheet, type AgentsSheetProps } from './AgentsSheet';
import { ObjectivesSheet, type ObjectivePick, type ObjectivesSheetProps } from './ObjectivesSheet';
import { PromptsSheet, type PromptsSheetProps } from './PromptsSheet';
import { ContextSheet, type ContextSheetProps } from './ContextSheet';
import { AutomationDeleteSheet, type AutomationDeleteProps } from './AutomationSheets';
import { MachineIconSheet, type MachineIconProps } from './MachineIconSheet';
import { MachinePickSheet, type MachinePickProps } from './MachinePickSheet';
import { MachineInfoSheet } from './MachineInfoSheet';
import { McpServerSheet, type McpServerProps } from './McpServerSheet';
import { McpToolsSheet, type McpToolsProps } from './McpToolsSheet';
import { readSkill, SkillSheet, type SkillSheetProps } from './SkillSheet';
import { QueuedMessageSheet, type QueuedMessageAction, type QueuedMessageProps } from './QueuedMessageSheet';
import { QueuedEditSheet, type QueuedEditProps } from './QueuedEditSheet';
import type { QueuedEditResult } from '../chat/queuedEdits';
import type { MachineKey } from '../data/machines';
import { MascotSheet, type MascotSheetProps } from './MascotSheet';
import { PairScanSheet, type PairScanProps } from './PairScanSheet';
import { ModelSheet, type ModelSheetProps } from './ModelSheet';
import { EffortSheet, type EffortSheetProps } from './EffortSheet';
import { ProjectsSheet, type ProjectsChoice, type ProjectsSheetProps } from './ProjectsSheet';
import { ArchiveSessionSheet, DeleteSessionSheet, StopArchiveSheet, RemindSheet, RenameSheet, SessionMenuSheet, type ArchiveSessionProps, type DeleteSessionProps, type RemindChoice, type RemindProps, type RenameProps, type SessionMenuAction, type SessionMenuProps } from './SessionSheets';
import type { SheetConfig } from './sheetContext';



/** Every sheet kind: its props, the value it resolves with, and what it prefetches at tap time. */
export type SheetDefs = {
  'machine-info': { props: { machine: string; machines?: never } | { machines: string[]; machine?: never }; result: undefined; data: undefined };
  'worktree-choice': { props: WorktreeChoiceProps; result: string; data: undefined };
  model: { props: ModelSheetProps; result: AgentModel; data: undefined };
  effort: { props: EffortSheetProps; result: true; data: undefined };
  projects: { props: ProjectsSheetProps; result: ProjectsChoice; data: undefined };
  browse: { props: BrowseSheetProps; result: HostProject; data: Promise<HostDirectory> };
  'session-menu': { props: SessionMenuProps; result: SessionMenuAction; data: undefined };
  'queued-message': { props: QueuedMessageProps; result: QueuedMessageAction; data: undefined };
  'queued-edit': { props: QueuedEditProps; result: QueuedEditResult; data: undefined };
  rename: { props: RenameProps; result: string; data: undefined };
  'delete-confirm': { props: DeleteSessionProps; result: boolean; data: undefined };
  'stop-archive': { props: Record<string, never>; result: boolean; data: undefined };
  'archive-confirm': { props: ArchiveSessionProps; result: boolean; data: undefined };
  remind: { props: RemindProps; result: RemindChoice; data: undefined };
  'machine-icon': { props: MachineIconProps; result: MachineIconName; data: undefined };
  'disconnect-confirm': { props: DisconnectConfirmProps; result: true; data: undefined };
  'reset-confirm': { props: ResetConfirmProps; result: true; data: undefined };


  'operator-confirm': { props: OperatorConfirmProps; result: true; data: undefined };
  'stop-all': { props: StopAllProps; result: true; data: undefined };


  'fallback-actions': { props: FallbackActionsProps; result: FallbackSheetAction; data: undefined };






  mascot: { props: MascotSheetProps; result: true; data: undefined };
  access: { props: AccessSheetProps; result: AccessMode; data: undefined };
  context: { props: ContextSheetProps; result: undefined; data: Promise<GitBranches> };
  agents: { props: AgentsSheetProps; result: undefined; data: undefined };
  objectives: { props: ObjectivesSheetProps; result: ObjectivePick; data: undefined };
  prompts: { props: PromptsSheetProps; result: string; data: undefined };
  'auto-delete': { props: AutomationDeleteProps; result: true; data: undefined };
  'note-delete': { props: NoteDeleteProps; result: true; data: undefined };
  'note-discard': { props: Record<string, never>; result: true; data: undefined };
  'appearance-reset': { props: Record<string, never>; result: true; data: undefined };
  attach: { props: AttachSheetProps; result: AttachChoice; data: undefined };
  'attach-notes': { props: AttachNotesProps; result: Note; data: undefined };
  commands: { props: CommandsSheetProps; result: Skill; data: Promise<SkillCatalog> };
  'machine-pick': { props: MachinePickProps; result: MachineKey; data: undefined };
  'mcp-tools': { props: McpToolsProps; result: McpServer; data: undefined };
  'mcp-server': { props: McpServerProps; result: undefined; data: undefined };
  skill: { props: SkillSheetProps; result: undefined; data: Promise<FileText> };
  'pair-scan': { props: PairScanProps; result: string; data: undefined };
};

/** Where Add a project opens (root D30): the folder last added from on that machine, else its home when that folder is gone. */
function browseStart(machine: string): Promise<HostDirectory> {
  const home = () => host.call('projects.browse', {}, { env: machine });
  const last = savedMachines().find(entry => entry.environmentId === machine)?.lastAddFolder;
  return last ? host.call('projects.browse', { path: last }, { env: machine }).catch(home) : home();
}

type Entry<K extends keyof SheetDefs> = ModalEntry<SheetDefs[K], SheetConfig>;

export const SHEETS: { [K in keyof SheetDefs]: Entry<K> } = {
  'worktree-choice': { component: WorktreeChoiceSheet },
  model: {
    component: ModelSheet,
    config: { sizing: 'scroll' },
  },
  effort: { component: EffortSheet },
  projects: { component: ProjectsSheet },
  browse: { component: BrowseSheet, config: { sizing: 'scroll' }, prefetch: ({ machineKey }) => browseStart(machineKey) },
  'session-menu': { component: SessionMenuSheet },
  'queued-message': { component: QueuedMessageSheet },
  'queued-edit': { component: QueuedEditSheet },
  rename: { component: RenameSheet },
  'delete-confirm': { component: DeleteSessionSheet },
  'stop-archive': { component: StopArchiveSheet },
  'archive-confirm': { component: ArchiveSessionSheet },
  remind: { component: RemindSheet },
  'machine-icon': { component: MachineIconSheet },
  'disconnect-confirm': { component: DisconnectConfirmSheet },
  'reset-confirm': { component: ResetConfirmSheet },


  'operator-confirm': { component: OperatorConfirmSheet },
  'stop-all': { component: StopAllSheet },


  'fallback-actions': { component: FallbackActionsSheet },






  mascot: { component: MascotSheet },
  access: { component: AccessSheet },
  context: { component: ContextSheet, prefetch: ({ cwd, machineKey }) => host.call('git.branches', { cwd }, { env: machineKey }) },
  agents: { component: AgentsSheet },
  objectives: { component: ObjectivesSheet, config: { sizing: 'scroll' } },
  prompts: { component: PromptsSheet, config: { sizing: 'scroll' } },
  'auto-delete': { component: AutomationDeleteSheet },
  'note-delete': { component: NoteDeleteSheet },
  'note-discard': { component: NoteDiscardSheet },
  'appearance-reset': { component: AppearanceResetSheet },
  attach: { component: AttachSheet },
  'attach-notes': { component: AttachNotesSheet, config: { sizing: 'scroll' } },
  commands: { component: CommandsSheet, config: { sizing: 'scroll' }, prefetch: commandsCatalog },
  'machine-pick': { component: MachinePickSheet },
  'machine-info': { component: MachineInfoSheet },
  'mcp-tools': { component: McpToolsSheet },
  'mcp-server': { component: McpServerSheet },
  skill: { component: SkillSheet, config: { sizing: 'full' }, prefetch: props => readSkill(props) },
  'pair-scan': { component: PairScanSheet },
};
