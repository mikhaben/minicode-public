import { useCallback, useEffect, useRef, type ReactElement } from 'react';
import { StyleSheet, View, type LayoutChangeEvent, type ViewStyle } from 'react-native';
import { FlashList, type FlashListRef, type ListRenderItemInfo } from '@shopify/flash-list';
import type { HostProject } from '@minicode/protocol';
import { projectGroupKey } from '@minicode/core';
import type { MachineKey } from '../../data/machines';
import { NO_CONTENT_ANCHOR } from '../../ui/listAnchor';
import { feedKey, type HomeItem } from '../../data/sessionIndex';
import { ProjectSection, PinnedSection } from './ProjectSection';
import { RowActionsContext, SessionRow, type RowActions } from './SessionRow';


type Props = {
  items: readonly HomeItem[]; projects: ReadonlyMap<string, HostProject>;
  actions: RowActions; machineNames?: ReadonlyMap<MachineKey, string>;
  showRowMachines?: boolean;
  archived?: boolean; reminders?: ReadonlyMap<string, number>; onToggle?: (key: string) => void;
  header?: ReactElement | null; empty?: ReactElement | null; footer?: ReactElement | null;
  contentStyle: ViewStyle; testID?: string; onLayout?: (event: LayoutChangeEvent) => void;
  onInteractionChange?: (active: boolean) => void;
  /** A new value starts the list from the top: another query or view is another list. */
  resetKey?: string;
};

/** Filtered index items, in the same virtualized rows on Home and Archived. Screens own their query and empty-state copy. */
export function SessionList({ items, projects, actions, machineNames, showRowMachines = false, archived = false, reminders, onToggle, header, empty, footer, contentStyle, testID, onLayout, onInteractionChange, resetKey }: Props) {
  const interaction = useRef({ touching: false, dragging: false, momentum: false });
  const interact = useCallback((kind: keyof typeof interaction.current, active: boolean) => {
    interaction.current[kind] = active;
    const state = interaction.current;
    onInteractionChange?.(state.touching || state.dragging || state.momentum);
  }, [onInteractionChange]);
  useEffect(() => () => onInteractionChange?.(false), [onInteractionChange]);
  const list = useRef<FlashListRef<HomeItem>>(null);
  // The list keeps its offset as the data changes, which leaves a new query's results scrolled part
  // way down; a new list starts at its top instead.
  useEffect(() => { list.current?.scrollToOffset({ offset: 0, animated: false }); }, [resetKey]);
  const emptyList = items.length === 0;
  useEffect(() => {
    if (emptyList) {
      interaction.current = { touching: false, dragging: false, momentum: false };
      onInteractionChange?.(false);
    }
  }, [emptyList, onInteractionChange]);
  const renderItem = useCallback(({ item, index }: ListRenderItemInfo<HomeItem>) => {
    if (item.kind === 'header') return item.machine !== undefined && item.projectId !== undefined
      ? <ProjectSection group={item.group} project={projects.get(projectGroupKey(item.machine, item.projectId))} machine={item.machine} title={item.title}
        {...(item.machines ? { machineKeys: JSON.stringify(item.machines) } : {})}
        {...(machineNames ? { machineName: machineNames.get(item.machine) ?? item.machine } : {})}
        total={item.counts.total} needs={item.counts.needs} working={item.counts.working} done={item.counts.done} collapsed={item.collapsed}
        first={index === 0} onToggle={onToggle} archived={archived} />
      : <PinnedSection group={item.group} title={item.title} total={item.counts.total}
        collapsed={item.collapsed} first={index === 0} onToggle={onToggle} />;
    return <SessionRow item={item} showMachine={showRowMachines || (!!machineNames && !!item.session.pinned)} reminder={reminders?.has(feedKey(item.machine, item.session.id)) ?? false} archived={archived} />;
  }, [projects, machineNames, showRowMachines, archived, reminders, onToggle]);
  // Nothing to list: the header and the empty state hold still instead of scrolling.
  if (items.length === 0) return <View style={[styles.list, contentStyle]} testID={testID} onLayout={onLayout}>{header}{empty}{footer}</View>;
  return <RowActionsContext.Provider value={actions}>
    <View style={styles.list} testID={testID} onLayout={onLayout}
      onTouchStart={() => interact('touching', true)} onTouchEnd={() => interact('touching', false)} onTouchCancel={() => interact('touching', false)}>
      <FlashList ref={list} testID={testID ? `${testID}-scroll` : undefined} data={items} renderItem={renderItem} keyExtractor={keyOf} getItemType={item => item.kind}
        ListHeaderComponent={header} ListEmptyComponent={empty} ListFooterComponent={footer} contentContainerStyle={contentStyle} maintainVisibleContentPosition={NO_CONTENT_ANCHOR}
        onScrollBeginDrag={() => interact('dragging', true)} onScrollEndDrag={event => {
          const velocity = event.nativeEvent.velocity;
          if (velocity && (velocity.x !== 0 || velocity.y !== 0)) interact('momentum', true);
          interact('dragging', false);
        }}
        onMomentumScrollBegin={() => interact('momentum', true)} onMomentumScrollEnd={() => interact('momentum', false)}
        {...(!archived ? { keyboardShouldPersistTaps: 'handled' as const, keyboardDismissMode: 'on-drag' as const } : {})} />
    </View>
  </RowActionsContext.Provider>;
}
function keyOf(item: HomeItem) { return item.key; }
const styles = StyleSheet.create({ list: { flex: 1 } });
