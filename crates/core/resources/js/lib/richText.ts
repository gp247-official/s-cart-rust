/**
 * Safe reading of translated labels that carry a little markup (ADR-admin-shell-admin-client-i18n decision 4): only
 * allowlisted inline tags become elements, everything else stays visible text. No HTML is ever handed to the
 * browser's parser, so a label cannot inject a script, an attribute or a link.
 *
 * AI-DLC: unit admin-shell · story US-admin-shell-language-text-encoded-on-write
 * @aidlc-unit admin-shell
 * @aidlc-story US-UI-007
 * @aidlc-story US-admin-shell-language-text-encoded-on-write
 * @aidlc-adr ADR-admin-shell-admin-client-i18n
 */

/** Tags a label may use; none takes attributes. */
export const RICH_TAGS = ['b', 'strong', 'i', 'em', 'u', 'code', 'small', 'br'] as const;

/** An allowlisted tag. */
export type RichTag = (typeof RICH_TAGS)[number];

/** A piece of a parsed label: text, or an allowlisted element with its children. */
export type RichNode = string | { tag: RichTag; children: RichNode[] };

/** Deepest nesting of elements; deeper opening tags stay as text, so a crafted label cannot blow the render stack. */
export const MAX_DEPTH = 16;

/** Exactly `<tag>`, `</tag>` or `<br>` / `<br/>` / `<br />`, lower or upper case, without attributes. */
const TAG = /<(\/?)([a-zA-Z]+)\s*(\/?)>/g;

/** Entities S-Cart texts use, decoded to the characters they stand for. */
const ENTITIES: Record<string, string> = {
    '&amp;': '&',
    '&lt;': '<',
    '&gt;': '>',
    '&quot;': '"',
    '&#39;': "'",
    '&nbsp;': ' ',
};

function decode(text: string): string {
    return text.replace(/&(amp|lt|gt|quot|#39|nbsp);/g, (entity) => ENTITIES[entity] ?? entity);
}

function isRichTag(name: string): name is RichTag {
    return (RICH_TAGS as readonly string[]).includes(name);
}

type Frame = { tag: RichTag | null; children: RichNode[] };

function append(children: RichNode[], text: string) {
    if (text === '') {
        return;
    }
    const last = children[children.length - 1];
    if (typeof last === 'string') {
        children[children.length - 1] = last + text;
    } else {
        children.push(text);
    }
}

/**
 * Pieces of `label`: allowlisted tags nest as elements; any other tag, a stray closing tag or a tag with attributes
 * stays as text, as does an opening tag nested deeper than {@link MAX_DEPTH}; a tag left open closes at the end.
 *
 * @param label - Translated text, possibly with markup.
 * @returns The pieces to render, in order.
 */
export function parseRichText(label: string): RichNode[] {
    const stack: Frame[] = [{ tag: null, children: [] }];
    const top = () => stack[stack.length - 1];
    let cursor = 0;
    for (const match of label.matchAll(TAG)) {
        const [raw, closing, rawName, selfClosing] = match;
        const name = rawName.toLowerCase();
        append(top().children, decode(label.slice(cursor, match.index)));
        cursor = match.index + raw.length;
        if (!isRichTag(name)) {
            append(top().children, raw);
        } else if (name === 'br') {
            top().children.push({ tag: 'br', children: [] });
        } else if (closing === '' && selfClosing === '' && stack.length <= MAX_DEPTH) {
            stack.push({ tag: name, children: [] });
        } else if (closing === '/' && stack.some((frame) => frame.tag === name)) {
            while (top().tag !== name) {
                close(stack);
            }
            close(stack);
        } else {
            append(top().children, raw);
        }
    }
    append(top().children, decode(label.slice(cursor)));
    while (stack.length > 1) {
        close(stack);
    }
    return stack[0].children;
}

/** Pops the innermost open element into its parent. */
function close(stack: Frame[]) {
    const frame = stack.pop();
    if (frame?.tag) {
        stack[stack.length - 1].children.push({ tag: frame.tag, children: frame.children });
    }
}
