import type { AutomationSender } from '@minicode/protocol';
import type { MachineKey } from '../data/machines';
import { useIndexValue, useSessionIndex } from '../data/sessionIndex';
import { useTheme } from '../theme/ThemeProvider';
import { Icon } from '../ui/Icon';
import { Mascot } from '../ui/Mascot';
import { SignatureLine } from './SignatureLine';
import { agentSender, type SessionRow } from '@minicode/core';


/** `automation` sent the message instead of a session: it reads under the name it fired with, and `from` is this session itself. */
export function AgentSenderLine({ machineKey, from, to, automation, onOpen }: { machineKey: MachineKey; from?: string; to?: string; automation?: AutomationSender | null; onOpen?: (row: SessionRow) => void }) {
  const theme = useTheme();
  const opens = automation ? (from !== to ? from : undefined) : from;
  const sender = useIndexValue(useSessionIndex(machineKey), index => opens ? index.getSummary(opens) : undefined);
  const { name } = agentSender({ automation }, automation ? undefined : sender, 'another session');
  return <SignatureLine icon={automation ? <Icon name="automation" size={13} color={theme.textTertiary} /> : <Mascot mascot={sender?.mascot} size={13} />} name={name}
    label={`Message from ${name}`} onPress={sender && onOpen ? () => onOpen(sender) : undefined} />;
}
