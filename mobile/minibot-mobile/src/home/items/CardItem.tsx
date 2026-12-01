import { type CardId } from '@minicode/minibot/demo';
import { useMinibot } from '@minicode/minibot/demoReact';
import { CardFrameView, type CardFrameData } from './CardFrameView';
import { InlineText } from './InlineText';
export function CardItem({ card, onOpen, onRoutine }: { card: CardId; onOpen?(id: CardId): void; onRoutine?(): void }) {
  const f = useMinibot(state => state.preview.data);
  const data: CardFrameData = card === 'brief' ? { kind: card, title: 'Morning brief · 08:00', rows: f.brief.map((row, i) => ({ id: String(i), text: <InlineText value={row.text} />, hot: !!row.hot })) } : card === 'flights' ? { kind: card, title: 'Side chat · Lisbon flights, 14–18 Nov', rows: f.flights.map(f => ({ id: f.airline, title: f.airline, description: f.desc, price: `€${f.price}`, best: f.best })) } : { kind: card, title: 'Build minutes this week', whole: f.stage.usage.value.split(".")[0], days: f.usage, week: f.usage.length ? 'New week Mon 09:00' : 'No usage records', cache: f.usage.length ? '22% cache hits' : 'No cache data' };
  return <CardFrameView card={data} onOpen={onOpen ? () => onOpen(card) : undefined} onRoutine={onRoutine} />;
}
