import { memo, useContext } from 'react';
import { Linking, Pressable, StyleSheet, Text, View } from 'react-native';
import { handoffLabel, isAgentReport, readableAutomationText } from '@minicode/core';
import { OPACITY, type ThemeTokens } from '@minicode/theme';
import type { AutomationSender } from '@minicode/protocol';
import { font, lineHeight } from '../theme/type';
import { useStyles, useTheme } from '../theme/ThemeProvider';
import { HarnessLogo } from '../ui/HarnessLogo';
import { Icon } from '../ui/Icon';
import { MessageAttachments } from './attachments/MessageAttachments';
import { useChat } from './chatContext';
import { linkRuns, textViewAccessibility, userBubbleWidth } from '@minicode/ui-native';
import { HostDraftActions } from './HostDraftActions';
import type { UserMessageBlock, UserTurnView } from './turns';
import type { MachineKey } from '../data/machines';
import { AgentPlacementContext } from './AgentRows';
import { FeedDivider } from './FeedDivider';
import { MessageBubble } from './MessageBubble';
import { AgentSenderLine } from './AgentSenderLine';
import { AgentReports } from './AgentReport';
import { useSlashParts } from './CommandKinds';
import { UITextView } from '@bsky.app/react-native-uitextview';
import { MessagePress } from './MessageText';


/** The sender's signature opens its session when the machine lists it. */
export function From({ from, to, automation }: { from?: string; to?: string; automation?: AutomationSender | null }) {
  const { machineKey } = useChat();
  const placement = useContext(AgentPlacementContext);
  return <AgentSenderLine machineKey={machineKey} from={from} to={to} automation={automation} onOpen={placement?.open} />;
}
/** Where a turn on a switched-to harness picked the conversation up from (D243). */
function Handoff({ handoff }: { handoff: NonNullable<UserTurnView['block']['handoff']> }) {
  const theme = useTheme();
  return <FeedDivider icon={<HarnessLogo harness={handoff.from} size={font.meta} color={theme.textTertiary} />}>{handoffLabel(handoff)}</FeedDivider>;
}

export const UserTurn = memo(function UserTurn({ turn, editable }: { turn: UserTurnView; editable: boolean }) {
  const styles = useStyles(makeStyles);
  const chat = useChat();
  const { block, envelope } = turn;
  const placement = useContext(AgentPlacementContext);
  const actor = block.actor ?? block.turn?.provenance?.initiatedBy;
  const incoming = !!envelope || actor?.kind === 'agent';
  const reports = block.agentMessages?.filter(message => isAgentReport(message) && !placement?.rowed?.has(message.from));
  const steered = !block.turn && !block.draft;
  const edit = editable && !turn.local && !block.draft && !incoming;
  const theme = useTheme();
  return <View style={styles.group}>
    {block.handoff && <Handoff handoff={block.handoff} />}
    {reports && reports.length > 0 && <AgentReports messages={reports} />}
    <View testID="user-turn-column" style={[styles.turn, incoming ? styles.agentTurn : { maxWidth: userBubbleWidth(block.text) }]}>
    {envelope ? block.agentMessages!.filter(message => !isAgentReport(message)).map((message, index) => <View key={message.deliveryId ?? index} style={styles.message}>
      <From from={message.from} to={message.to} automation={message.automation} />
      <UserBubble machineKey={chat.machineKey} block={index === 0 ? block : { text: message.body }} text={message.body} incoming />
    </View>) : <>
      {incoming && <From from={actor?.sessionId ?? undefined} />}
      <UserBubble machineKey={chat.machineKey} block={block} incoming={incoming} />
    </>}
    {(steered || edit) && <View style={styles.after}>
      {steered && <Text style={styles.tag}>Steered</Text>}
      {edit && <Pressable accessibilityRole="button" accessibilityLabel="Edit and resend" hitSlop={8} onPress={() => chat.editLast(block.text)} style={({ pressed }) => pressed && styles.pressed}>
        <Icon name="pencil" size={15} color={theme.textTertiary} />
      </Pressable>}
    </View>}
    {block.draft && <HostDraftActions block={block} />}
    </View>
  </View>;
});
export function UserBubble({ machineKey, block, text = block.text, incoming = false }: {
  machineKey: MachineKey; block: Pick<UserMessageBlock, 'text' | 'attachments' | 'noteCard'>; text?: string; incoming?: boolean;
}) {
  const styles = useStyles(makeStyles);
  const theme = useTheme();
  const parts = useSlashParts(readableAutomationText(text));
  const content = parts.map((part, at) => part.kind
    ? <UITextView key={at} style={{ color: theme[part.kind] }}>{part.text}</UITextView>
    : linkRuns(part.text).map((run, index) => run.url
      ? <UITextView key={`${at}:${index}`} accessibilityRole="link" style={styles.link} onPress={() => { void Linking.openURL(run.url!); }}>{run.text}</UITextView>
      : run.text));
  const bubble = text ? <MessageBubble incoming={incoming}>
    <UITextView selectable uiTextView {...textViewAccessibility(content)} style={styles.text}>{content}</UITextView>
  </MessageBubble> : null;
  return <>
    <MessageAttachments machineKey={machineKey} attachments={block.attachments} noteCard={block.noteCard} />
    {bubble && <MessagePress>{bubble}</MessagePress>}
  </>;
}
const makeStyles = (theme: ThemeTokens) => StyleSheet.create({
  group: { gap: 6 },
  message: { maxWidth: '100%', alignItems: 'flex-start', gap: 6 },
  turn: { alignSelf: 'flex-end', alignItems: 'flex-end', gap: 6 },
  after: { flexDirection: 'row', alignItems: 'center', gap: 10 },
  pressed: { opacity: OPACITY.pressed },
  agentTurn: { alignSelf: 'flex-start', maxWidth: '86%', alignItems: 'flex-start' },
  text: { color: theme.text, fontSize: font.body, lineHeight: lineHeight.bubble },
  /** Underlined in the bubble's own ink: the link blue would sit on the bubble's blue. */
  link: { textDecorationLine: 'underline' },
  tag: { flexShrink: 1, color: theme.textTertiary, fontSize: font.meta },
});
