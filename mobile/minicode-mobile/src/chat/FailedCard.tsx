import { memo } from 'react';
import { Text, View } from 'react-native';
import * as Haptics from 'expo-haptics';
import { harnessTitle, stoppedBeforeSending } from '@minicode/core';
import { isKnownBlock, type HostSession } from '@minicode/protocol';
import { useClient } from '../app/ClientContext';
import { retained, type LoadState } from '../app/types';
import { operationKey, unresolved } from '../data/commands';
import { useConnection, useMachinePlatform } from '../data/machines';
import { useSessionSelector } from '../data/sessionStore';
import { useStyles, useTheme } from '../theme/ThemeProvider';
import { Button } from '../ui/Button';
import { Icon } from '../ui/Icon';
import { Orb } from '../orb/Orb';
import { makeCardStyles } from './cardStyles';
import { useChat } from './chatContext';
import type { TurnOrb } from './EndOrb';
import type { AgentTurnView } from './turns';
import { stageSessionMessage } from './stageSessionMessage';


const FAILURE_ORB = 21;

/** The id of the message that started the session's latest turn, while nothing runs; only that turn can be retried. */
function retryableOf(state: LoadState<HostSession>): string | undefined {
  const value = retained(state);
  if (!value || value.status === 'running' || value.session.busy) return undefined;
  const last = (value.session.blocks ?? []).filter(isKnownBlock).findLast(block => block.role === 'user' && !!block.turn);
  return last?.id;
}

/**
 * The next step for a harness that didn't answer while it started, as the desktop's start failure
 * notice gives it: on a Mac the likely cause is a folder prompt nobody saw there, and the
 * Permissions page that allows it is on that Mac (the phone has none). Nothing elsewhere.
 */
export function StartTimeoutStep() {
  const styles = useStyles(makeCardStyles);
  const chat = useChat();
  if (useMachinePlatform(chat.machineKey) !== 'darwin') return null;
  return <Text style={styles.text}>{`Allow folder access on ${chat.machineName}: open Minicode there, Settings › Permissions.`}</Text>;
}

/**
 * A failed turn (mockup app.js:302-303): the red alert with "{harness} couldn't finish", the
 * error, the next step when the harness didn't start in time, and Retry, which sends the turn's
 * message and its attachments again with `sessions.send` and a new command id (D19). Retry is
 * offered on the latest turn while nothing runs, unless nobody typed its message (a wake), and is
 * disabled offline.
 */
export const FailedCard = memo(function FailedCard({ turn, orb }: { turn: AgentTurnView; orb?: TurnOrb }) {
  const styles = useStyles(makeCardStyles);
  const theme = useTheme();
  const chat = useChat();
  const { client, snapshot } = useClient();
  const online = useConnection(chat.machineKey)?.status.kind === 'open';
  const retryable = useSessionSelector(chat.machineKey, chat.sessionId, retryableOf);
  const ready = useSessionSelector(chat.machineKey, chat.sessionId, state => state.kind === 'ready');
  const sendKey = operationKey(chat.machineKey, `send:${chat.sessionId}`);
  const user = turn.user;
  const latest = !!user && !user.wake && retryable === user.id;
  const notSent = stoppedBeforeSending(user?.turn);
  const error = turn.error;
  const harness = harnessTitle(turn.harness);
  function retry() {
    if (!user || !online || !ready) return;
    void Haptics.impactAsync(Haptics.ImpactFeedbackStyle.Light);
    stageSessionMessage(client, chat.machineKey, { sessionId: chat.sessionId, text: user.text, ...(user.attachments?.length ? { attachments: user.attachments } : {}) });
  }
  return <View accessibilityLabel={notSent ? 'Message not sent' : 'Turn failed'} style={[styles.card, { backgroundColor: `${theme.failed}0f`, borderColor: `${theme.failed}38` }]}>
    <View style={styles.header}>{orb ? <Orb testID={`failure-orb-${orb.state}`} state={orb.state} size={FAILURE_ORB} inStepWith={orb.inStepWith} /> : <Icon name="alert" size={17} color={theme.failed} />}<Text style={styles.title}>{notSent ? 'Stopped before sending' : `${harness} couldn't finish`}</Text></View>
    <Text selectable style={styles.text}>{notSent ? 'The model did not receive this message.' : error?.message}</Text>
    {error?.detail && error.detail !== error.message ? <Text selectable style={styles.text}>{error.detail}</Text> : null}
    {error?.startTimedOut && <StartTimeoutStep />}
    {latest && <View style={styles.buttons}>
      <View style={styles.flex}><Button variant="primary" label={notSent ? 'Resend' : 'Retry'} disabled={!online || !ready || snapshot.dispatching.has(sendKey) || unresolved(snapshot.operations.get(sendKey))} onPress={retry} /></View>
    </View>}
  </View>;
});
