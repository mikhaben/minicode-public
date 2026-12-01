import { memo, useEffect, useMemo, useRef } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';
import { forceSteerable, isCompactingSession, queuedEditTag, readableAutomationText, queuedFiles, queuedSteers, SESSION_BUSY, steeringQueued, type HarnessId, type QueuedFile } from '@minicode/core';
import { OPACITY, type ThemeTokens } from '@minicode/theme';
import type { Attachment, HostSession } from '@minicode/protocol';
import { useClient } from '../app/ClientContext';
import { retained, type LoadState } from '../app/types';
import { operationKey, unresolved } from '../data/commands';
import { useSessionSelector } from '../data/sessionStore';
import { font, radius } from '../theme/type';
import { useStyles, useTheme } from '../theme/ThemeProvider';
import { Icon } from '../ui/Icon';
import { useChat } from './chatContext';
import { OperationView } from './OperationView';
import { QueuedFiles } from './QueuedFiles';


/**
 * The user's own queued message as its line shows it: its text, or its files' count when it has
 * none (`filesOnly`, whose line shows the files alone), and the files it carries.
 */
export type QueuedLine = { id: string; text: string; files?: readonly QueuedFile<Attachment>[]; filesOnly?: boolean };
/** A message sent from this iPhone that the machine's queue does not show yet: first when it is a Steer waiting for the harness. */
export type PendingLine = QueuedLine & { first: boolean };
/** The session's queued edit (`queuedEdits`) as its line shows it; `status` replaces the tag while the edit is not plainly held. */
export type EditLine = QueuedLine & { status?: string };
/** A message with only attachments reads as their count. */
export const attachmentsLabel = (files: number) => files === 1 ? '1 attachment' : `${files} attachments`;

/** The queue waits for Resume: the daemon paused it when a turn ended without settling, and nothing runs now. */
export function pausedOf(state: LoadState<HostSession>): boolean {
  const value = retained(state);
  return !!value && value.session.queueStatus === 'paused' && value.status !== 'running' && !value.session.busy;
}

const NO_LINES: readonly QueuedLine[] = [];
/**
 * The user's own queued messages in order; a message with only attachments reads as their count.
 * Another session's waits at the transcript's end instead (`PendingAgentMessages`).
 */
export function queuedLinesOf(state: LoadState<HostSession>): readonly QueuedLine[] {
  const messages = (retained(state)?.session.queuedMessages ?? []).filter(item => !item.agentMessages?.length);
  if (!messages.length) return NO_LINES;
  return messages.map(item => {
    const text = readableAutomationText(item.text).trim(), files = queuedFiles(item.attachments);
    return { id: item.id, text: text || attachmentsLabel(files.length), files, filesOnly: !text && files.length > 0 };
  });
}
export const sameLines = (a: readonly QueuedLine[], b: readonly QueuedLine[]) => a === b
  || (a.length === b.length && a.every((line, index) => line.id === b[index]!.id && line.text === b[index]!.text && sameFiles(line.files, b[index]!.files)));
const sameFiles = (a: readonly QueuedFile[] = [], b: readonly QueuedFile[] = []) => a.length === b.length && a.every((file, index) => file.key === b[index]!.key && file.file.name === b[index]!.file.name);
/** Every queued message's id, the user's and other sessions', one per line. */
const queuedIdsOf = (state: LoadState<HostSession>) => (retained(state)?.session.queuedMessages ?? []).map(item => item.id).join('\n');
/** The queued Steers the machine is already handing to the harness, one id per line. */
const steersOf = (state: LoadState<HostSession>) => {
  const value = retained(state);
  return value ? queuedSteers(value.session.queuedMessages ?? [], value.session.harness as HarnessId).join('\n') : '';
};
/** Whether a turn runs and whether the queue is paused, as `steeringQueued` reads them, and the session's harness. */
const runOf = (state: LoadState<HostSession>) => {
  const value = retained(state);
  return `${!!value && (value.status === 'running' || !!value.session.busy)}\n${value?.session.queueStatus === 'paused'}\n${value?.session.harness ?? ''}\n${!!value && isCompactingSession(value)}`;
};

/** The queue's messages whose delivery is uncertain, one id per line (backend D214). */
export const uncertainOf = (state: LoadState<HostSession>) => (retained(state)?.session.uncertainQueueIds ?? []).join('\n');

/**
 * "Queue paused" with Resume, which starts the queue's head (`sessions.queue.resume`); without
 * `resumable`, the pause alone. While an `uncertain` message holds the queue, the machine refuses
 * Resume, so the pause says what lets it go instead.
 */
export function QueuePaused({ disabled, resumable = true, uncertain = false }: { disabled: boolean; resumable?: boolean; uncertain?: boolean }) {
  const styles = useStyles(makeStyles);
  const theme = useTheme();
  const chat = useChat();
  const { client, snapshot } = useClient();
  const resumeKey = operationKey(chat.machineKey, `queue.resume:${chat.sessionId}`);
  const resuming = unresolved(snapshot.operations.get(resumeKey));
  const resume = () => { void client.execute(resumeKey, 'sessions.queue.resume', { sessionId: chat.sessionId }, { machine: chat.machineKey }); };
  return <View style={styles.line}>
    <Icon name="pause" size={font.meta} color={theme.textTertiary} />
    <Text style={styles.paused}>{uncertain ? 'Queue paused: discard the uncertain message to resume' : 'Queue paused'}</Text>
    {resumable && !uncertain && <Pressable accessibilityRole="button" accessibilityLabel="Resume the queue" accessibilityState={{ disabled: disabled || resuming }} disabled={disabled || resuming} hitSlop={8} onPress={resume}>
      <Text style={[styles.action, (disabled || resuming) && styles.disabled]}>Resume</Text>
    </Pressable>}
  </View>;
}

/** The commands on one queued message, whose refusal shows only while it is still queued. */
const MESSAGE_COMMANDS = ['queue.remove', 'queue.steer', 'queue.forceSteer', 'queue.update', 'queue.hold', 'queue.release'];

/**
 * The user's messages waiting for the running turn (mockup `qlist`), one line each over the field:
 * the message, which a tap opens for Steer, Edit, Remove and Clear queue. The one being edited
 * takes the edit's tint and its tag ("Editing", or "Queue waits for this edit" once it holds the
 * idle queue, or `edit.status`), and a tap opens its edit again, unless the field shows it; an edit whose message left the
 * queue keeps a line of its own at the end. A line on its way into the turn (an accepted Steer,
 * a sent Steer that waits for the harness, or a command the machine refused `session_busy`
 * because it is already sending it) reads "Steering…" with its actions off until `steeringQueued`
 * gives it back; on Claude and OpenCode it offers a red Force steer, which stops the turn and
 * sends it next (backend D274), and reads "Sending now…" while that runs. A line whose delivery is uncertain
 * offers only Discard, under `discardLabel`, which says where the message goes. Each of
 * `pendingLines` comes first or last without actions. A paused queue (wiring gap 3) heads the lines with `QueuePaused`.
 */
const NO_PENDING: readonly PendingLine[] = [];
export const QueueStrip = memo(function QueueStrip({ disabled, discardLabel, edit, pendingLines = NO_PENDING, onOpen, onOpenEdit, onSteer, onForceSteer, onDiscard }: {
  disabled: boolean; discardLabel: (line: QueuedLine) => string; edit?: EditLine; pendingLines?: readonly PendingLine[];
  onOpen: (line: QueuedLine) => void; onOpenEdit: () => void; onSteer: (line: QueuedLine) => void; onForceSteer: (line: QueuedLine) => void;
  onDiscard: (line: QueuedLine) => void;
}) {
  const styles = useStyles(makeStyles);
  const theme = useTheme();
  const chat = useChat();
  const { client, snapshot } = useClient();
  const paused = useSessionSelector(chat.machineKey, chat.sessionId, pausedOf);
  const lines = useSessionSelector(chat.machineKey, chat.sessionId, queuedLinesOf, sameLines);
  const queuedIds = useSessionSelector(chat.machineKey, chat.sessionId, queuedIdsOf);
  const steers = useSessionSelector(chat.machineKey, chat.sessionId, steersOf);
  const uncertainIds = useSessionSelector(chat.machineKey, chat.sessionId, uncertainOf);
  const uncertain = new Set(uncertainIds ? uncertainIds.split('\n') : []);
  const [runningText, pausedText, harness, compacting] = useSessionSelector(chat.machineKey, chat.sessionId, runOf).split('\n');
  const running = runningText === 'true', queuePaused = pausedText === 'true';
  const forceable = !!harness && forceSteerable(harness as HarnessId);
  const resumeKey = operationKey(chat.machineKey, `queue.resume:${chat.sessionId}`);
  const prefixes = MESSAGE_COMMANDS.map(name => operationKey(chat.machineKey, `${name}:${chat.sessionId}:`));
  const queued = new Set(queuedIds.split('\n'));
  // The commands that put a line on its way, by the line's id.
  const marks = [...snapshot.operations].flatMap(([key, operation]) => {
    const prefix = prefixes.find(item => key.startsWith(item));
    const steered = prefix?.includes('queue.steer:') && operation.kind === 'accepted';
    return prefix && (steered || (operation.kind === 'refused' && operation.reason === SESSION_BUSY)) ? [{ key, id: key.slice(prefix.length) }] : [];
  });
  const sent = snapshot.operations.get(operationKey(chat.machineKey, `send:${chat.sessionId}`));
  const steeredSend = sent?.kind === 'accepted' && sent.method === 'sessions.steer' ? [sent.command.commandId] : [];
  const markedIds = [...marks.map(mark => mark.id), ...steeredSend, ...(steers ? steers.split('\n') : [])].join('\n');
  // A Force steer under way: its row stays locked from the tap until it leaves the queue, the forced Stop having ended the turn.
  const forcePrefix = operationKey(chat.machineKey, `queue.forceSteer:${chat.sessionId}:`);
  const forcing = new Set([...snapshot.operations].flatMap(([key, operation]) =>
    key.startsWith(forcePrefix) && operation.kind !== 'refused' && !queuePaused ? [key.slice(forcePrefix.length)] : []).filter(id => queued.has(id)));
  const steering = useMemo(() => steeringQueued(markedIds ? markedIds.split('\n') : [], { ids: queuedIds.split('\n'), running, paused: queuePaused }), [markedIds, queuedIds, running, queuePaused]);
  // A line the machine gave back forgets what marked it: its accepted Steer at once, a refusal once it
  // showed as on its way (one refused while the queue was paused stays, as any refusal does).
  const shown = useRef<ReadonlySet<string>>(new Set());
  useEffect(() => {
    for (const mark of marks) if (!steering.has(mark.id) && (snapshot.operations.get(mark.key)?.kind === 'accepted' || shown.current.has(mark.id))) client.forget(mark.key);
    shown.current = steering;
    // A forced line that left the queue was sent, or given back: its Force steer has nothing left to show.
    for (const [key, operation] of snapshot.operations)
      if (key.startsWith(forcePrefix) && operation.kind === 'accepted' && !queued.has(key.slice(forcePrefix.length))) client.forget(key);
  });
  const operations = [...snapshot.operations].flatMap(([key, operation]) => {
    if (operation.kind === 'accepted') return [];
    if (key === resumeKey) return [key];
    const prefix = prefixes.find(item => key.startsWith(item));
    if (!prefix) return [];
    const id = key.slice(prefix.length);
    if (operation.kind === 'refused' && operation.reason === SESSION_BUSY && steering.has(id)) return [];
    if (operation.kind === 'pending' && key.startsWith(forcePrefix)) return [];
    return operation.kind !== 'refused' || queued.has(id) ? [key] : [];
  });
  const pendingRow = (line: PendingLine) => {
    if (lines.some(item => item.id === line.id)) return null;
    return <View key={line.id} testID="queue-pending" style={styles.row}>
      <Icon name="listEnd" size={14} color={theme.textTertiary} />
      <Text numberOfLines={1} style={[styles.text, styles.message]}>{line.text}</Text>
    </View>;
  };
  return <>
    {operations.map(key => <OperationView key={key} operationKey={key} />)}
    {(lines.length > 0 || pendingLines.length > 0 || edit) && <View testID="queue" style={styles.list}>
      {paused && <QueuePaused disabled={disabled} uncertain={uncertain.size > 0} />}
      {pendingLines.filter(line => line.first).map(pendingRow)}
      {lines.map(line => {
        const forced = forcing.has(line.id);
        const edited = edit?.id === line.id;
        const text = edited ? edit.text : line.text;
        const shown = edited ? edit : line;
        const waitingForCompact = compacting === 'true' && steering.has(line.id) && !forced;
        const sending = !edited && (forced || (steering.has(line.id) && !waitingForCompact));
        // The machine takes nothing but its removal while its delivery is uncertain.
        if (uncertain.has(line.id) && !edited) return <View key={line.id} style={styles.row}>
          <Icon name="listEnd" size={14} color={theme.textTertiary} />
          <View style={styles.message}>
            {!line.filesOnly && <Text numberOfLines={1} style={styles.text}>{line.text}</Text>}
            <QueuedFiles machineKey={chat.machineKey} files={line.files} />
          </View>
          <Text style={styles.steering}>Delivery uncertain</Text>
          <Pressable accessibilityRole="button" accessibilityLabel={`${discardLabel(line)}: ${line.text}`} accessibilityState={{ disabled }} disabled={disabled} hitSlop={8} onPress={() => onDiscard(line)}>
            <Text style={[styles.action, disabled && styles.disabled]}>{discardLabel(line)}</Text>
          </Pressable>
        </View>;
        return <View key={line.id} style={[styles.row, edited && styles.editedRow]}>
          <Icon name={edited ? 'pencil' : 'listEnd'} size={14} color={edited ? theme.accent : theme.textTertiary} />
          <Pressable accessibilityRole="button" accessibilityLabel={edited ? `${text}, open edit` : `${text}, actions`} accessibilityState={{ disabled: sending }} disabled={sending} onPress={() => edited ? onOpenEdit() : onOpen(line)} style={styles.message}>
            {({ pressed }) => <>
              {!shown.filesOnly && <Text numberOfLines={1} style={[styles.text, pressed && styles.pressed, edited && styles.editing]}>{text}</Text>}
              <QueuedFiles machineKey={chat.machineKey} files={shown.files} />
            </>}
          </Pressable>
          {edited
            ? <Text style={styles.tag}>{edit?.status ?? queuedEditTag({ ids: [...queued], running, paused: queuePaused }, line.id)}</Text>
            : sending || waitingForCompact
              ? <>
                <Pressable accessibilityRole="button" accessibilityLabel={`${waitingForCompact ? 'Queued' : 'Steering'}: ${line.text}`} accessibilityState={{ disabled: true }} disabled>
                  <Text style={styles.steering}>{forced ? 'Sending now…' : waitingForCompact ? 'Queued' : 'Steering…'}</Text>
                </Pressable>
                {forceable && !forced && <Pressable accessibilityRole="button" accessibilityLabel={`Force steer: ${line.text}`} accessibilityState={{ disabled: disabled || forcing.size > 0 }} disabled={disabled || forcing.size > 0} hitSlop={8} onPress={() => onForceSteer(line)}>
                  <Text style={[styles.force, (disabled || forcing.size > 0) && styles.disabled]}>Force steer</Text>
                </Pressable>}
              </>
              : <Pressable accessibilityRole="button" accessibilityLabel={`Steer: ${line.text}`} accessibilityState={{ disabled }} disabled={disabled} hitSlop={8} onPress={() => onSteer(line)}>
                <Text style={[styles.action, disabled && styles.disabled]}>Steer</Text>
              </Pressable>}
        </View>;
      })}
      {edit && !lines.some(line => line.id === edit.id) && <View key={`edit:${edit.id}`} style={[styles.row, styles.editedRow]}>
        <Icon name="pencil" size={14} color={theme.accent} />
        <Pressable accessibilityRole="button" accessibilityLabel={`${edit.text}, open edit`} onPress={onOpenEdit} style={styles.message}>
          {({ pressed }) => <>
            {!edit.filesOnly && <Text numberOfLines={1} style={[styles.text, pressed && styles.pressed, styles.editing]}>{edit.text}</Text>}
            <QueuedFiles machineKey={chat.machineKey} files={edit.files} />
          </>}
        </Pressable>
        <Text style={styles.tag}>{edit.status}</Text>
      </View>}
      {pendingLines.filter(line => !line.first).map(pendingRow)}
    </View>}
  </>;
});
const makeStyles = (theme: ThemeTokens) => StyleSheet.create({
  list: { marginHorizontal: 6, marginBottom: 6 },
  line: { flexDirection: 'row', alignItems: 'center', gap: 8, minHeight: 20, marginBottom: 2 },
  paused: { flex: 1, color: theme.textTertiary, fontSize: font.meta },
  row: { flexDirection: 'row', alignItems: 'center', gap: 8, minHeight: 30 },
  message: { flex: 1, minWidth: 0, gap: 4, paddingVertical: 5 },
  text: { color: theme.textSecondary, fontSize: font.meta },
  pressed: { color: theme.text },
  editing: { color: theme.textFaint },
  // The edited message's line takes the edit's tint, as its field does.
  editedRow: { marginHorizontal: -6, paddingHorizontal: 6, borderRadius: radius.sm, backgroundColor: theme.accentSoft },
  tag: { color: theme.accent, fontSize: font.meta, fontWeight: '600' },
  force: { color: theme.failed, fontSize: font.meta, fontWeight: '600' },
  action: { color: theme.text, fontSize: font.meta, fontWeight: '600' },
  steering: { color: theme.textTertiary, fontSize: font.meta },
  disabled: { opacity: OPACITY.disabled },
});
