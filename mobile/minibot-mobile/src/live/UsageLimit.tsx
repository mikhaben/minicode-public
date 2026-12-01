import { StyleSheet, Text, View } from 'react-native';
import type { SessionRef } from '@minicode/client';
import { useStoreSelector } from '@minicode/client/react';
import { CONTINUE_PROMPT, harnessTitle, usageLimitNotice } from '@minicode/core';
import type { UsageLimit as Limit } from '@minicode/protocol';
import { useClock } from '@minicode/ui-native';
import { Button } from '../ui/Button';
import { Icon } from '../ui/Icon';
import { type } from '../theme/type';
import { colors, themed } from '../theme/tokens';
import { refKey } from '../app/source';
import { useNow, useRuntime } from './runtime';

export function UsageLimit({ limit, harness, target, enabled }: { limit: Limit; harness: string; target: SessionRef; enabled: boolean }) {
  const { source } = useRuntime(), key = `${refKey(target)}:usageLimit`, sendKey = `${refKey(target)}:send`;
  const busy = useStoreSelector(source.client.commands, values => [values.get(key)?.kind, values.get(sendKey)?.kind].some(kind => kind === 'pending' || kind === 'uncertain'));
  const disabled = !enabled || busy;
  const { waiting, text, blocked } = usageLimitNotice(limit, useNow(), useClock());
  return <View accessibilityLabel="Usage limit" style={styles.card}>
    <View style={styles.header}><Icon name="pause" size={17} color={colors.ink2} /><Text style={styles.title}>{blocked ? 'Account blocked' : `${harnessTitle(harness)} usage limit`}</Text>{!blocked && <Text style={type.meta}>Paused</Text>}</View>
    <Text selectable style={styles.text}>{text}</Text>
    <View style={styles.buttons}>
      {!waiting && <Button label="Resume" disabled={disabled} onPress={() => source.client.commands.execute(sendKey, target.environmentId, 'sessions.send', { sessionId: target.sessionId, text: CONTINUE_PROMPT }).then(() => {})} />}
      <Button label="Dismiss" variant="quiet" disabled={disabled} onPress={() => source.client.commands.execute(key, target.environmentId, 'sessions.usageLimit.update', { sessionId: target.sessionId, dismiss: true }).then(() => {})} />
    </View>
  </View>;
}

/** TurnErrors' card in Mini's neutral surface: a pause is not an error. */
const styles = themed(() => StyleSheet.create({
  card: { alignSelf: 'stretch', borderRadius: 14, padding: 16, borderWidth: 1, backgroundColor: colors.surface, borderColor: colors.line },
  header: { flexDirection: 'row', alignItems: 'center', gap: 8 },
  title: { ...type.label, flex: 1 },
  text: { ...type.body, color: colors.ink2, marginTop: 8, fontSize: 14.5, lineHeight: 21 },
  buttons: { marginTop: 12, gap: 8 },
}));
