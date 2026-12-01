import { memo, useEffect, useState } from 'react';
import { AppState, Text, View } from 'react-native';
import * as Haptics from 'expo-haptics';
import { CONTINUE_PROMPT, harnessTitle, usageLimitNotice } from '@minicode/core';
import type { UsageLimit } from '@minicode/protocol';
import { useClient } from '../app/ClientContext';
import { useClock } from '@minicode/ui-native';
import { operationKey, unresolved } from '../data/commands';
import { useConnection } from '../data/machines';
import { useStyles, useTheme } from '../theme/ThemeProvider';
import { Button } from '../ui/Button';
import { Icon } from '../ui/Icon';
import { makeCardStyles } from './cardStyles';
import { useChat } from './chatContext';
import { OperationView } from './OperationView';
import { stageSessionMessage } from './stageSessionMessage';

const RESET_NOTICE_REFRESH_MS = 30_000;

function useResetTime(deadline: number | undefined) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    if (deadline === undefined) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const refresh = () => {
      const current = Date.now();
      setNow(current);
      const remaining = deadline - current;
      if (remaining > 0) {
        timer = setTimeout(refresh, Math.min(remaining, RESET_NOTICE_REFRESH_MS));
      }
    };
    const foreground = AppState.addEventListener('change', state => {
      clearTimeout(timer);
      if (state === 'active') refresh();
    });
    if (AppState.currentState === 'active') timer = setTimeout(refresh, 0);
    return () => { clearTimeout(timer); foreground.remove(); };
  }, [deadline]);
  return now;
}

export const UsageLimitCard = memo(function UsageLimitCard({ limit, harness }: { limit: UsageLimit; harness: string }) {
  const styles = useStyles(makeCardStyles);
  const theme = useTheme();
  const chat = useChat();
  const { client, snapshot } = useClient();
  const online = useConnection(chat.machineKey)?.status.kind === 'open';
  const key = operationKey(chat.machineKey, `usageLimit:${chat.sessionId}`);
  const clock = useClock();
  const deadline = limit.accountBlock ? undefined : limit.resetsAt ?? undefined;
  const now = useResetTime(deadline);
  const { waiting, text, blocked } = usageLimitNotice(limit, now, clock);
  const sendKey = operationKey(chat.machineKey, `send:${chat.sessionId}`);
  const busy = unresolved(snapshot.operations.get(key));
  function resume() {
    void Haptics.impactAsync(Haptics.ImpactFeedbackStyle.Light);
    stageSessionMessage(client, chat.machineKey, { sessionId: chat.sessionId, text: CONTINUE_PROMPT }, { appWritten: true });
  }
  return <View accessibilityLabel="Usage limit" style={styles.card}>
    <View style={styles.header}>
      <Icon name="gauge" size={17} color={theme.needs} />
      <Text style={styles.title}>{blocked ? 'Account blocked' : `${harnessTitle(harness)} usage limit`}</Text>
      {!blocked && <Text style={styles.meta}>Paused</Text>}
    </View>
    <Text selectable style={styles.text}>{text}</Text>
    <OperationView operationKey={key} />
    <View testID="usage-limit-actions" style={styles.buttons}>
      <View style={styles.flex}><Button label="Dismiss" disabled={!online || busy} onPress={() => { void client.execute(key, 'sessions.usageLimit.update', { sessionId: chat.sessionId, dismiss: true }, { machine: chat.machineKey }); }} /></View>
      {!waiting && <View style={styles.flex}><Button variant="primary" label="Resume"
        disabled={!online || snapshot.dispatching.has(sendKey) || unresolved(snapshot.operations.get(sendKey))} onPress={resume} /></View>}
    </View>
  </View>;
});
