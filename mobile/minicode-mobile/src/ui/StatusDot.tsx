import { memo } from 'react';
import { StyleSheet, Text, View } from 'react-native';
import Animated, { Easing, useAnimatedStyle } from 'react-native-reanimated';
import type { SessionRowStatus } from '@minicode/core';
import { useMotion } from '../motion/MotionProvider';
import { font, size } from '../theme/type';
import { useTheme } from '../theme/ThemeProvider';


export const STATUS_LABEL: Record<SessionRowStatus, string> = { needs: 'Needs you', failed: 'Failed', unseen: 'Finished, not opened', working: 'Working', sending: 'Sending…', background: 'Background', idle: 'Idle' };

// Desktop Tailwind theme.css --animate-pulse: 2 s, cubic-bezier(0.4, 0, 0.6, 1),
// full opacity at the ends and half opacity at the midpoint.
const PULSE_MS = 2000;
const pulseEase = Easing.bezierFn(0.4, 0, 0.6, 1);

const PULSING: readonly SessionRowStatus[] = ['needs', 'failed', 'unseen'];

export const StatusDot = memo(function StatusDot({ status, label, accessibilityLabel }: { status: SessionRowStatus; label?: string; accessibilityLabel?: string }) {
  const theme = useTheme();
  const { time, active } = useMotion(PULSING.includes(status));
  const pulse = useAnimatedStyle(() => {
    const phase = (time.value % PULSE_MS) / PULSE_MS;
    return { opacity: active ? 1 - 0.5 * pulseEase(phase < 0.5 ? phase * 2 : (1 - phase) * 2) : 1 };
  });
  if (status === 'idle') return null;
  const ink = status === 'needs' ? theme.needs : status === 'failed' ? theme.failed : status === 'unseen' ? theme.done : theme.working;
  return <View accessible accessibilityLabel={accessibilityLabel ?? STATUS_LABEL[status]} style={styles.box}>
    <Animated.View testID={`${status}-dot`} style={[styles.dot, { backgroundColor: ink }, PULSING.includes(status) && pulse]} />
    {label && <Text numberOfLines={1} style={[styles.label, { color: ink }]}>{label}</Text>}
  </View>;
});
const styles = StyleSheet.create({
  box: { flexShrink: 1, flexDirection: 'row', alignItems: 'center', justifyContent: 'center', gap: 4 },
  dot: { width: size.dot, height: size.dot, borderRadius: size.dot / 2 },
  label: { flexShrink: 1, fontSize: font.meta },
});
