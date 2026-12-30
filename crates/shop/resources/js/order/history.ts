/**
 * Order history texts as the screen shows them: the server stores them with every typed value escaped and only `<b>`
 * as markup (S-Cart PHP format); the screen splits on `<b>` and decodes the entities, so nothing is inserted as HTML.
 *
 * AI-DLC: unit shop-admin · story US-SADM-order-audit-trail
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-order-audit-trail
 * @aidlc-adr ADR-shop-admin-order-lifecycle-guards
 */

/** A piece of a history line. */
export type HistoryPart = { text: string; bold: boolean };

const ENTITIES: Record<string, string> = { '&amp;': '&', '&lt;': '<', '&gt;': '>', '&quot;': '"', '&#039;': "'" };

/** Decodes the five entities the server writes. */
export function decodeEntities(text: string): string {
    return text.replace(/&(amp|lt|gt|quot|#039);/g, (entity) => ENTITIES[entity] ?? entity);
}

/** Splits a stored line into plain and bold pieces; any other tag stays text. */
export function historyParts(content: string): HistoryPart[] {
    const parts: HistoryPart[] = [];
    const pattern = /<b>(.*?)<\/b>/g;
    let last = 0;
    for (const match of content.matchAll(pattern)) {
        const at = match.index ?? 0;
        if (at > last) parts.push({ text: decodeEntities(content.slice(last, at)), bold: false });
        parts.push({ text: decodeEntities(match[1] ?? ''), bold: true });
        last = at + match[0].length;
    }
    if (last < content.length) parts.push({ text: decodeEntities(content.slice(last)), bold: false });
    return parts;
}

/** Name of status `id` in `statuses`, or `#id`. */
export function statusName(statuses: [number, string][], id: number): string {
    return statuses.find(([key]) => key === id)?.[1] ?? `#${id}`;
}

/** Translation key of an order field (S-Cart labels: `order.<field>`, the customer's comment is `order.note`). */
export function fieldLabel(field: string): string {
    return field === 'comment' ? 'order.note' : `order.${field}`;
}

/**
 * Text key of a side-effect warning: a placed order tells about its messages and plugin tasks, any other row about a
 * status change.
 *
 * AI-DLC: unit storefront · story US-SADM-003
 */
export function effectLabel(effect: { kind: string; status: string }): string {
    if (effect.kind === 'placed') {
        return effect.status === 'failed' ? 'admin.order.placed_failed' : 'admin.order.placed_pending';
    }
    return effect.status === 'failed' ? 'admin.order.effects_failed' : 'admin.order.effects_pending';
}
