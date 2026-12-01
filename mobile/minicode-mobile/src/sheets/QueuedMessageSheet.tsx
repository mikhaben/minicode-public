import { StyleSheet, Text, View } from 'react-native';
import type { ThemeTokens } from '@minicode/theme';
import { font } from '../theme/type';
import { useStyles } from '../theme/ThemeProvider';
import { SheetRow } from './SheetRow';
import { SheetTile } from './sheetParts';
import type { SheetContentProps } from './sheetContext';


export type QueuedMessageAction = 'steer' | 'edit' | 'remove' | 'clear';
/** `clearable` while the user has more than one queued. */
export type QueuedMessageProps = { text: string; clearable: boolean };

/**
 * A queued message's actions (mockup `msgSheet`), opened by a tap on its line over the composer:
 * its text, then Steer, Edit, Remove and Clear queue.
 */
export function QueuedMessageSheet({ text, clearable, resolve }: SheetContentProps<'queued-message'>) {
  const styles = useStyles(makeStyles);
  return <View>
    <Text selectable style={styles.text}>{text}</Text>
    <SheetRow role="button" title="Steer" lead={<SheetTile icon="steer" />} onPress={() => resolve('steer')} />
    <SheetRow role="button" title="Edit" lead={<SheetTile icon="pencil" />} onPress={() => resolve('edit')} />
    <SheetRow role="button" title="Remove" lead={<SheetTile icon="trash" />} onPress={() => resolve('remove')} />
    {clearable && <SheetRow role="button" title="Clear queue" lead={<SheetTile icon="cancel" />} onPress={() => resolve('clear')} />}
  </View>;
}

const makeStyles = (theme: ThemeTokens) => StyleSheet.create({
  text: { marginTop: 4, marginHorizontal: 10, marginBottom: 10, color: theme.textSecondary, fontSize: font.cardHeader, lineHeight: 21 },
});
