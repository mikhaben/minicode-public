import { memo } from 'react';
import { Text, View } from 'react-native';
import { harnessTitle } from '@minicode/core';
import { useStyles, useTheme } from '../theme/ThemeProvider';
import { Icon } from '../ui/Icon';
import { makeCardStyles } from './cardStyles';
import { useChat } from './chatContext';


export const NoticeCard = memo(function NoticeCard({ harness }: { harness: string }) {
  const styles = useStyles(makeCardStyles);
  const theme = useTheme();
  const chat = useChat();
  const text = `Sign in with the ${harnessTitle(harness)} CLI on ${chat.machineName}.`;
  return <View style={styles.card}>
    <View style={styles.header}><Icon name="alert" size={17} color={theme.needs} /><Text style={styles.title}>{text}</Text></View>
  </View>;
});
