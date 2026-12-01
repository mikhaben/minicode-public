import { Fragment, useContext } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';
import { isAgentReport, isAgentSteer } from '@minicode/core';
import { OPACITY, type ThemeTokens } from '@minicode/theme';
import type { HostSession, QueuedMessage } from '@minicode/protocol';
import { useClient } from '../app/ClientContext';
import { retained, type LoadState } from '../app/types';
import { operationKey } from '../data/commands';
import { useConnection } from '../data/machines';
import { useSessionSelector } from '../data/sessionStore';
import { jsonEqual } from '../data/storeKit';
import { font } from '../theme/type';
import { useStyles } from '../theme/ThemeProvider';
import { AgentReports } from './AgentReport';
import { AgentPlacementContext } from './AgentRows';
import { useChat } from './chatContext';
import { pausedOf, QueuePaused } from './QueueStrip';
import { From, UserBubble } from './UserTurn';


/**
 * The queue's messages other sessions sent, and what the chat shows around them: `steering`, the
 * ids of those on their way into the running turn; `uncertain`, those the harness may already
 * have, which the queue doesn't resume past until the user discards them; `resumable` unless
 * it is archived; `own` while the
 * user's messages wait too, whose strip shows the pause.
 */
type Pending = { incoming: readonly QueuedMessage[]; steering: readonly string[]; uncertain: readonly string[]; own: boolean; paused: boolean; resumable: boolean; ready: boolean };
const NONE: Pending = { incoming: [], steering: [], uncertain: [], own: false, paused: false, resumable: false, ready: false };
function pendingOf(state: LoadState<HostSession>): Pending {
  const value = retained(state);
  const messages = value?.session.queuedMessages ?? [];
  if (!value || !messages.some(item => item.agentMessages?.length)) return NONE;
  const incoming = messages.filter(message => message.agentMessages?.length);
  const running = value.status === 'running' || !!value.session.busy;
  const uncertain = incoming.filter(message => value.session.uncertainQueueIds?.includes(message.id)).map(message => message.id);
  return {
    incoming, uncertain, steering: incoming.filter(message => isAgentSteer(message, running) && !uncertain.includes(message.id)).map(message => message.id),
    own: messages.some(item => !item.agentMessages?.length), paused: pausedOf(state),
    resumable: !value.archived, ready: state.kind === 'ready',
  };
}

/**
 * Messages other sessions queued for this one (D237), after the last turn until each starts its
 * own or the running turn takes it in. They go as they came, so the chat offers no control over
 * them: a report is its read-only row, a task or message its body under its sender in the
 * tinted bubble, tagged Queued unless it steers the running turn. One whose delivery is
 * uncertain says so and offers Discard, the user's only way past it; any still waiting in a paused
 * queue offers Discard too (backend D298). With none of the user's
 * messages waiting, a paused queue says so here.
 */
export function PendingAgentMessages() {
  const styles = useStyles(makeStyles);
  const { machineKey, sessionId } = useChat();
  const pending = useSessionSelector(machineKey, sessionId, pendingOf, jsonEqual);
  const rowed = useContext(AgentPlacementContext)?.rowed;
  const online = useConnection(machineKey)?.status.kind === 'open';
  const { client } = useClient();
  const incoming = pending.incoming.map(message => {
    const steer = pending.steering.includes(message.id);
    const uncertain = pending.uncertain.includes(message.id);
    const envelopes = message.agentMessages!.filter(envelope => !(!uncertain && (!pending.paused || steer) && rowed?.has(envelope.from) && isAgentReport(envelope)));
    return { message, steer, uncertain, envelopes };
  }).filter(item => item.envelopes.length > 0);
  if (!incoming.length) return null;
  const discard = (queueId: string) => {
    void client.execute(operationKey(machineKey, `queue.remove:${sessionId}:${queueId}`), 'sessions.queue.remove', { sessionId, queueId }, { machine: machineKey });
  };
  return <View testID="pending-agent-messages" style={styles.list}>
    {pending.paused && !pending.own && <QueuePaused disabled={!online || !pending.ready} resumable={pending.resumable} uncertain={pending.uncertain.length > 0} />}
    {incoming.map(({ message, steer, uncertain, envelopes }) => {
      const discardable = uncertain || (pending.paused && !steer);
      const reports = envelopes.filter(isAgentReport);
      const others = envelopes.filter(envelope => !isAgentReport(envelope));
      return <Fragment key={message.id}>
        {reports.length > 0 && <AgentReports messages={reports} queued={!steer} />}
        {others.length > 0 && <View style={styles.message}>
          {others.map((envelope, at) => <Fragment key={at}>
            <From from={envelope.from} to={envelope.to} automation={envelope.automation} />
            <UserBubble machineKey={machineKey} block={at === 0 && !reports.length ? message : { text: envelope.body }} text={envelope.body} incoming />
          </Fragment>)}
          {!steer && !uncertain && <Text style={styles.tag}>Queued</Text>}
        </View>}
        {discardable && <View style={styles.discard}>
          {uncertain && <Text style={styles.tag}>Delivery uncertain</Text>}
          <Pressable accessibilityRole="button" accessibilityLabel="Discard" accessibilityState={{ disabled: !online }} disabled={!online} hitSlop={8} onPress={() => discard(message.id)}>
            <Text style={[styles.action, !online && styles.disabled]}>Discard</Text>
          </Pressable>
        </View>}
      </Fragment>;
    })}
  </View>;
}

const makeStyles = (theme: ThemeTokens) => StyleSheet.create({
  /** The transcript's gap between turns, under each message and the last. */
  list: { gap: 10, paddingBottom: 10 },
  /** `UserTurn`'s column. */
  message: { alignSelf: 'flex-start', maxWidth: '86%', alignItems: 'flex-start', gap: 6 },
  tag: { color: theme.textTertiary, fontSize: font.meta },
  discard: { alignSelf: 'flex-start', flexDirection: 'row', alignItems: 'center', gap: 10 },
  action: { color: theme.text, fontSize: font.meta, fontWeight: '600' },
  disabled: { opacity: OPACITY.disabled },
});
