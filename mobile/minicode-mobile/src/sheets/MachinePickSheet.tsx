import { View } from 'react-native';
import { connectionWord, displayName } from '@minicode/core';
import { useListingMachines, useMachines, useMachineState, type MachineKey } from '../data/machines';
import { useTheme } from '../theme/ThemeProvider';
import { MachineIcon } from '../ui/MachineIcon';
import { SheetHeader } from './SheetHeader';
import { SheetRow } from './SheetRow';
import type { SheetContentProps } from './sheetContext';


/**
 * `title` names what the pick is for ("Add a project" before the folders); `connected` limits the
 * pick to machines that are connected now, for an action that runs on the machine at once (a new
 * session, a new project).
 */
export type MachinePickProps = { selected?: MachineKey; title?: string; connected?: boolean };

export function MachinePickSheet({ selected, title = 'Machine', connected = false, resolve }: SheetContentProps<'machine-pick'>) {
  const machines = useMachines();
  const listing = useListingMachines(machines.map(machine => machine.environmentId));
  return <View>
    <SheetHeader title={title} />
    {machines.map(machine => <MachineRow key={machine.environmentId} machine={machine.environmentId} name={displayName(machine)}
      reachable={connected ? machine.state === 'connected' : listing.includes(machine.environmentId)} on={machine.environmentId === selected} onPress={() => resolve(machine.environmentId)} />)}
  </View>;
}
function MachineRow({ machine, name, reachable, on, onPress }: { machine: MachineKey; name: string; reachable: boolean; on: boolean; onPress: () => void }) {
  const theme = useTheme();
  const view = useMachineState(machine);
  return <SheetRow title={name} lead={<MachineIcon machineKey={machine} size={20} color={theme.textSecondary} />}
    {...(!reachable && view?.row ? { subtitle: connectionWord(view.row) } : {})} disabled={!reachable} on={on} onPress={onPress} />;
}
