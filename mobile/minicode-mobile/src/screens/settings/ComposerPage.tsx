import { Fragment, type ReactNode } from 'react';
import {
  addFallback, applyFallbackAction, canAddFallback, fallbackLimitText, fixedNewChatDefaults, harnessTitle, pickedFallback, replaceFallback,
  reuseLastUsedDefaults, reusesLastUsed, RUNTIME_MODE_LABEL,
  type AccessMode, type HarnessId, type NewChatChoice,
} from '@minicode/core';
import type { FallbackModel } from '@minicode/protocol';
import { retained } from '../../app/types';
import { useModelCatalog } from '../../data/modelCatalog';
import { useConnection, type MachineKey } from '../../data/machines';
import { useNewChat, useNewChatAccess } from '../../data/newChat';
import { usePrefs, type FollowUp, type NewSessionDefaults } from '../../data/prefs';
import { savePrefs } from '../../data/savePrefs';
import { useBackendSetting } from '../../data/settings';
import { effortLabel, effortSetting, modelKey, modelLabel } from '../../features/sessionOptions';
import { openSheet } from '../../sheets/sheetContext';
import { useConnectionBanner } from '../../ui/ConnectionBanner';
import { ControlRow } from '../../ui/ControlRow';
import { Group } from '../../ui/Group';
import { Row } from '../../ui/Row';
import { Seg } from '../../ui/Seg';
import { Switch } from '../../ui/Switch';
import { useMachinePicker } from '../../ui/MachinePickerLabel';
import { SettingsPage } from './SettingsPage';


const FOLLOW_UP = [{ value: 'steer', label: 'Steer' }, { value: 'queue', label: 'Queue' }] as const;
const CHECKOUT = [{ value: 'worktree', label: 'Worktree' }, { value: 'current', label: 'Current' }] as const;

/**
 * Settings → Chat (root D14, D251): what a message sent while a turn
 * runs does and the checkout a new session starts in, this iPhone's own choices on every machine;
 * plus a machine's New chats defaults and Sessions policy. With several machines the title picks whose.
 * While that machine cannot take a change, its banner says why and its settings only read.
 */
export function ComposerPage() {
  const { followUp, undoSend, newSession } = usePrefs().prefs;
  const { machine, header } = useMachinePicker('Chat');
  const setCheckout = (checkout: NewSessionDefaults['checkout']) => savePrefs(prefs => ({ newSession: { ...prefs.newSession, checkout } }));
  const checkout = <ControlRow title="Checkout">
    <Seg options={CHECKOUT} value={newSession.checkout} onChange={setCheckout} />
  </ControlRow>;
  return <SettingsPage title="Chat" header={header}>
    <Group label="Sending" first>
      <ControlRow title="Undo send">
        <Switch label="Undo send" value={undoSend} onChange={value => savePrefs({ undoSend: value })} />
      </ControlRow>
      <ControlRow title="While it works" subtitle="Queue sends after the turn ends; Steer joins it without stopping a tool">
        <Seg options={FOLLOW_UP} value={followUp} onChange={(value: FollowUp) => savePrefs({ followUp: value })} />
      </ControlRow>
    </Group>
    {machine === undefined
      ? <Group label="New chats">{checkout}</Group>
      : <MachineSettings key={machine} machine={machine} checkout={checkout} />}
  </SettingsPage>;
}

function MachineSettings({ machine, checkout }: { machine: MachineKey; checkout: ReactNode }) {
  const [idleCompaction, saveIdleCompaction] = useBackendSetting('sessions.idleCompaction', machine);
  const online = useConnection(machine)?.status.kind === 'open';
  useConnectionBanner([machine]);
  return <>
    <NewChats machine={machine} checkout={checkout} online={online} />
    <FallbackModels machine={machine} online={online} />
    <Group label="Sessions">
      <ControlRow title="Idle compaction" subtitle="Compact sessions after 50 minutes of inactivity, when safe">
        <Switch label="Idle compaction" value={idleCompaction} disabled={!online} onChange={saveIdleCompaction} />
      </ControlRow>
    </Group>
  </>;
}

/** The New chats group for `machine`: its `models.defaults` as Reuse last used or a fixed choice (D251). */
function NewChats({ machine, checkout, online }: { machine: MachineKey; checkout: ReactNode; online: boolean }) {
  const [defaults, saveDefaults] = useBackendSetting('models.defaults', machine);
  // The machine's home catalog: no project scopes a machine-wide default.
  const catalog = retained(useModelCatalog(machine).state);
  const choice = useNewChat(machine, catalog);
  const access = useNewChatAccess(machine);
  const reuse = reusesLastUsed(defaults);
  const model = choice ? catalog?.models[choice.harness]?.find(item => item.id === choice.model) : undefined;
  const effort = effortSetting(model);
  const fix = (next: Pick<NewChatChoice, 'harness' | 'model' | 'modelSettings'>, mode: AccessMode = access) => saveDefaults(fixedNewChatDefaults(next, mode));

  function chooseModel() {
    if (!choice) return;
    void openSheet('model', {
      machine, selected: modelKey({ harness: choice.harness, id: choice.model }), settings: choice.modelSettings,
      onChange: picked => fix({ harness: picked.model.harness as HarnessId, model: picked.model.id, modelSettings: picked.modelSettings }),
    });
  }
  function chooseEffort() {
    if (!choice || !model) return;
    void openSheet('effort', { model, settings: choice.modelSettings, onChange: modelSettings => fix({ ...choice, modelSettings }) });
  }
  async function chooseAccess() {
    if (!choice) return;
    const picked = await openSheet('access', { selected: access });
    if (picked) fix(choice, picked);
  }

  const rows = [
    <ControlRow key="reuse" title="Reuse last used">
      <Switch label="Reuse last used" value={reuse} disabled={!online || !reuse && !choice}
        onChange={on => { if (on) saveDefaults(reuseLastUsedDefaults()); else if (choice) fix(choice); }} />
    </ControlRow>,
    ...(!reuse && choice ? [
      <Row key="model" title="Model" value={modelLabel(choice.model, choice.harness, catalog)} chevron disabled={!online} onPress={chooseModel} />,
      effort ? <Row key="effort" title="Effort" value={effortLabel(effort, choice.modelSettings)} chevron disabled={!online} onPress={chooseEffort} /> : null,
      <Row key="access" title="Access" value={RUNTIME_MODE_LABEL[access]} chevron disabled={!online} onPress={() => { void chooseAccess(); }} />,
    ] : []),
    <Fragment key="checkout">{checkout}</Fragment>,
  ].filter(row => row !== null);
  return <Group label="New chats">{rows}</Group>;
}

/**
 * The Fallback models group for `machine` (backend model-fallback plan D400): the ordered models a
 * turn continues on when its own model can't serve it. A row opens its actions; Add opens the model sheet.
 */
function FallbackModels({ machine, online }: { machine: MachineKey; online: boolean }) {
  const [list, save] = useBackendSetting('models.fallbacks', machine);
  const catalog = retained(useModelCatalog(machine).state);
  const modelOf = (entry: FallbackModel) => catalog?.models[entry.harness]?.find(item => item.id === entry.model);
  const label = (entry: FallbackModel) => {
    const named = `${harnessTitle(entry.harness)} · ${modelLabel(entry.model, entry.harness, catalog)}`;
    const effort = effortSetting(modelOf(entry));
    return effort && entry.modelSettings?.[effort.id] !== undefined ? `${named} · ${effortLabel(effort, entry.modelSettings)}` : named;
  };
  const pick = (selected: FallbackModel | undefined, onPick: (entry: FallbackModel) => void) => {
    void openSheet('model', {
      machine, ...(selected ? { selected: modelKey({ harness: selected.harness, id: selected.model }), settings: selected.modelSettings ?? {} } : {}),
      onChange: picked => onPick({ ...pickedFallback(picked.model), modelSettings: picked.modelSettings }),
    });
  };
  async function act(entry: FallbackModel, index: number) {
    const model = modelOf(entry);
    const effort = effortSetting(model);
    const action = await openSheet('fallback-actions', {
      title: label(entry), index, length: list.length, ...(effort ? { effort: { label: effort.label, level: effortLabel(effort, entry.modelSettings ?? {}) } } : {}),
    });
    if (action === 'change') pick(entry, next => save(replaceFallback(list, index, next)));
    else if (action === 'effort' && model) void openSheet('effort', { model, settings: entry.modelSettings ?? {}, onChange: modelSettings => save(replaceFallback(list, index, { ...entry, modelSettings })) });
    else if (action && action !== 'effort') save(applyFallbackAction(list, index, action));
  }
  const limit = fallbackLimitText(list);
  return <Group label="Fallback models">
    {list.map((entry, index) => <Row key={`${entry.harness}:${entry.model}`} title={`${index + 1}. ${label(entry)}`} chevron disabled={!online}
      onPress={() => { void act(entry, index); }} />)}
    <Row key="add" title="Add fallback model" icon="plus" disabled={!online || !canAddFallback(list)} {...(limit ? { value: limit } : {})}
      onPress={() => pick(undefined, entry => save(addFallback(list, entry)))} />
  </Group>;
}
