import { forgetBackendSettings } from '@minicode/core';
import { machineCaches, machineDataDisposed, nativeClient } from './clientRuntime';

import { deleteBlobFiles, disposeBlobCache } from './blobCache';
import { deleteProjectLogos } from './projectLogos';
import type { MachineKey } from './machines';
import { forgetSnapshots } from './machineSnapshots';
import { forgetProjectCatalogs } from './modelCatalog';
import { disposeSessionIndexes } from './sessionIndex';
import { disposeSessionStore } from './sessionStore';
import { clearMachineTranscripts, sweepTranscripts } from './transcriptCache';
import { forgetTurnHeights } from './turnHeights';


export function disposeMachineData(machine?: MachineKey) {
  disposeSessionIndexes(machine);
  disposeSessionStore(machine);
  disposeBlobCache(machine);
  forgetBackendSettings(machine);

  forgetProjectCatalogs(machine);
  forgetSnapshots(machine);
  forgetTurnHeights(machine);
  if (machine === undefined) return;
  machineCaches.forget(machine);
  clearMachineTranscripts(machine);
  deleteBlobFiles(machine);
  deleteProjectLogos(machine);
  for (const listener of [...machineDataDisposed]) listener(machine);
}

export function sweepMachineData(paired: readonly MachineKey[]) {
  machineCaches.sweepMachineData(paired);
  sweepTranscripts(paired);
  const kept = new Set(paired), queued = nativeClient.queuedSends;
  for (const environmentId of new Set(queued?.getSnapshot().map(send => send.environmentId))) if (!kept.has(environmentId)) queued!.forget(environmentId);
}
