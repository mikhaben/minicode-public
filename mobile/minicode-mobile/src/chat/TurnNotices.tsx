import { memo } from 'react';
import { StyleSheet, Text, View } from 'react-native';
import type { ThemeTokens } from '@minicode/theme';
import { font } from '../theme/type';
import { useStyles, useTheme } from '../theme/ThemeProvider';
import { Icon } from '../ui/Icon';
import { makeCardStyles } from './cardStyles';
import { StartTimeoutStep } from './FailedCard';
import type { TurnNotice } from './turns';


/**
 * The notices in a turn the reader must not miss, as the desktop shows every notice row
 * (`isNoticeBlock`): that a quit or restart cut the turn short, as one quiet line, and a harness
 * error, in the failed card's red even in a turn that settled, with the next step when the harness
 * didn't start in time. Interjections stay hidden (D106).
 */
export const TurnNotices = memo(function TurnNotices({ notices }: { notices: readonly TurnNotice[] }) {
  const styles = useStyles(makeStyles);
  const cards = useStyles(makeCardStyles);
  const theme = useTheme();
  return <>{notices.map(notice => notice.kind === 'interrupt'
    ? <Text key={notice.id} testID="notice-interrupt" style={styles.interrupt}>{notice.text}</Text>
    : <View key={notice.id} accessibilityLabel="Error" style={[cards.card, { backgroundColor: `${theme.failed}0f`, borderColor: `${theme.failed}38` }]}>
      <View style={cards.header}><Icon name="alert" size={17} color={theme.failed} /><Text selectable style={[cards.text, styles.error]}>{notice.text}</Text></View>
      {notice.startTimedOut && <StartTimeoutStep />}
    </View>)}</>;
});

const makeStyles = (theme: ThemeTokens) => StyleSheet.create({
  /** The wake line's quiet look (`AgentTurn`). */
  interrupt: { color: theme.textTertiary, fontSize: font.meta },
  /** The header's line beside the icon, in the card's body text. */
  error: { flex: 1, marginTop: 0 },
});
