import { useEffect, useState, type ReactNode } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';
import { contextPercent, contextTooltip } from '@minicode/core';
import type { ThemeTokens } from '@minicode/theme';
import type { GitBranches, HostSession } from '@minicode/protocol';
import { useClient } from '../app/ClientContext';
import { retained, type LoadState } from '../app/types';
import { OperationView } from '../chat/OperationView';
import { useMachineSessions } from '../data/agents';
import { operationKey, unresolved } from '../data/commands';
import { useConnection, type MachineKey } from '../data/machines';
import { useSessionIndex } from '../data/sessionIndex';
import { useSessionSelector } from '../data/sessionStore';
import { useAutomations } from '../features/automations/store';
import { fontFamily, font, radius, size } from '../theme/type';
import { useStyles, useTheme } from '../theme/ThemeProvider';
import { Button } from '../ui/Button';
import { Icon } from '../ui/Icon';
import { MachineIcon } from '../ui/MachineIcon';
import { sessionStats } from './sessionStats';
import type { SheetContentProps } from './sheetContext';


export type ContextSheetProps = {
  machineKey: MachineKey; sessionId: string; projectId: string; machineName: string;
  /** Where the session works, its worktree or its folder, whose Git branch the sheet reads at tap time. */
  cwd: string;
  /** Opens the automation that started the session (D81). */
  onOpenAutomation: (automationId: string) => void;
  /** Opens the chat of the session that started this one. */
  onOpenSession: (sessionId: string, projectId: string) => void;
};

/** "36% · 71K / 200K tokens", the desktop's context meter in one line; none until the harness reports both halves. */
function contextText(usage: HostSession['session']['context']): string | undefined {
  const percent = usage ? contextPercent(usage) : null;
  return usage && percent !== null ? `${percent}% · ${contextTooltip(usage).detail}` : undefined;
}

/**
 * The branch checked out where the session works, from the machine's `git.branches` requested at
 * tap time: the session's own `branch` names only a worktree's, so a session in its project folder
 * has none. Undefined while it reads and for a folder that is not a Git repository.
 */
function useCurrentBranch(read: Promise<GitBranches>): string | undefined {
  const [branch, setBranch] = useState<string>();
  useEffect(() => {
    let live = true;
    read.then(branches => { if (live) setBranch(branches.current ?? undefined); }, () => {});
    return () => { live = false; };
  }, [read]);
  return branch;
}


function Info({ icon, label, value, mono = false, trailing }: { icon: ReactNode; label: string; value: string; mono?: boolean; trailing?: ReactNode }) {
  const styles = useStyles(makeStyles);
  return <View accessible accessibilityLabel={`${label}, ${value}`} style={styles.row}>
    <View style={styles.tile}>{icon}</View>
    <View style={styles.middle}>
      <Text style={styles.label}>{label}</Text>
      <Text style={[styles.value, mono && styles.mono]}>{value}</Text>
    </View>
    {trailing}
  </View>;
}

export function ContextSheet({ machineKey, sessionId, projectId, machineName, onOpenAutomation, onOpenSession, data }: SheetContentProps<'context'>) {
  const styles = useStyles(makeStyles);
  const theme = useTheme();
  const { client, snapshot } = useClient();
  const open = useConnection(machineKey)?.status.kind === 'open';
  const state = useSessionSelector<LoadState<HostSession>>(machineKey, sessionId, value => value);
  const value = retained(state);
  const session = value?.session;
  const project = useSessionIndex(machineKey).getProjects().find(item => item.id === projectId);
  const read = useCurrentBranch(data);
  const automationName = useAutomations(machineKey).rows.find(row => row.id === session?.automationId)?.name ?? 'Started by an automation';
  const sessions = useMachineSessions(machineKey);
  const parentId = session?.parentSessionId ?? undefined;
  const parent = parentId === undefined ? undefined : sessions.find(row => row.id === parentId);
  if (!session) return <View />;
  const compactKey = operationKey(machineKey, `compact:${sessionId}`);
  const running = !!session.busy || value?.status === 'running';
  const worktree = session.worktreeCwd ?? (project && session.cwd !== project.cwd ? session.cwd : undefined);
  const branch = read ?? session.branch ?? undefined;
  // A worktree by its folder's name, with the branch it has checked out.
  const worktreeText = worktree === undefined ? undefined : [worktree.split('/').filter(Boolean).pop() ?? worktree, branch].filter(Boolean).join(' · ');
  const stats = sessionStats(session.blocks ?? []);
  const context = contextText(session.context);
  const tint = theme.textTertiary;
  return <View>
    <Info icon={<MachineIcon machineKey={machineKey} size={size.rowIcon} color={tint} />} label="Machine" value={machineName} />
    {worktreeText !== undefined
      ? <Info icon={<Icon name="branch" size={size.rowIcon} color={tint} />} label="Worktree" value={worktreeText} mono />
      : branch !== undefined ? <Info icon={<Icon name="branch" size={size.rowIcon} color={tint} />} label="Branch" value={branch} mono /> : null}
    {stats.cache !== undefined && <Info icon={<Icon name="database" size={size.rowIcon} color={tint} />} label="Cache" value={stats.cache} />}
    {stats.session !== undefined && <Info icon={<Icon name="message" size={size.rowIcon} color={tint} />} label="Session" value={stats.session} />}
    {context !== undefined && <>
      <Info icon={<Icon name="gauge" size={size.rowIcon} color={tint} />} label="Context" value={context}
        trailing={parentId === undefined && <Button small label="Compact" disabled={running || !open || unresolved(snapshot.operations.get(compactKey))}
          onPress={() => { void client.execute(compactKey, 'sessions.compact', { sessionId }, { machine: machineKey }); }} />} />
      {parentId === undefined && <OperationView operationKey={compactKey} />}
    </>}
    {session.automationId ? <Pressable accessibilityRole="button" accessibilityLabel={`Automation, ${automationName}`} onPress={() => onOpenAutomation(session.automationId!)}
      style={({ pressed }) => [styles.row, pressed && styles.pressed]}>
      <View style={styles.tile}><Icon name="automation" size={size.rowIcon} color={tint} /></View>
      <View style={styles.middle}><Text style={styles.label}>Automation</Text><Text style={styles.value}>{automationName}</Text></View>
      <Icon name="right" size={16} color={theme.textFaint} />
    </Pressable> : null}
    {parentId !== undefined && <Pressable accessibilityRole="button" accessibilityLabel={`Started by, ${parent?.title ?? ''}`} onPress={() => onOpenSession(parentId, parent?.projectId ?? projectId)}
      style={({ pressed }) => [styles.row, pressed && styles.pressed]}>
      <View style={styles.tile}><Icon name="parent" size={size.rowIcon} color={tint} /></View>
      <View style={styles.middle}><Text style={styles.label}>Started by</Text><Text numberOfLines={1} style={styles.value}>{parent?.title ?? ''}</Text></View>
      <Icon name="right" size={16} color={theme.textFaint} />
    </Pressable>}
  </View>;
}
const makeStyles = (theme: ThemeTokens) => StyleSheet.create({
  row: { flexDirection: 'row', alignItems: 'center', gap: 14, minHeight: size.sheetRow, paddingVertical: 8, paddingHorizontal: 10, borderRadius: radius.md },
  pressed: { backgroundColor: theme.fillSubtle },
  tile: { width: 24, height: 24, alignItems: 'center', justifyContent: 'center' },
  middle: { flex: 1, minWidth: 0, gap: 1 },
  label: { color: theme.textTertiary, fontSize: font.meta },
  value: { color: theme.text, fontSize: font.rowTitleSmall, fontWeight: '600' },
  mono: { fontFamily: fontFamily.mono, fontSize: 14.5, fontWeight: '500' },
});
