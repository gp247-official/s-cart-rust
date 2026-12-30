/**
 * Rules of the rich text editor that need no browser: whether opening some HTML in it would lose anything, and which
 * pasted files it refuses.
 *
 * AI-DLC: unit admin-shell · story US-UI-004
 * @aidlc-unit admin-shell
 * @aidlc-story US-UI-004
 * @aidlc-adr ADR-admin-shell-rich-editor
 */

/** A tag with its attributes, or the start of something that cannot be read as one. */
const TAG = /<([a-z][^\s/<>"']*)((?:[\s/](?:"[^"]*"|'[^']*'|[^'"<>])*)?)>|<([a-z!?][^\s<>]{0,20})/gi;
const ATTRIBUTE = /([^\s=/"']+)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'>]+)))?/g;

/** Tags the editor writes in another way that means the same. */
const SAME_TAG: Readonly<Record<string, string>> = { b: 'strong', strike: 's' };

/** A line break that ends a block shows nothing, and the editor leaves it out. */
const LAST_BREAK = /<br\s*\/?>\s*(?=<\/(?:p|div|li|td|th|dd|dt|h[1-6]|blockquote|figcaption|section|article)>)/gi;

const ENTITIES: Readonly<Record<string, string>> = { amp: '&', lt: '<', gt: '>', quot: '"', apos: "'", nbsp: ' ' };

/** `text` with its common entities written out, so that two ways to write one value compare equal. */
function decoded(text: string): string {
    return text.replace(/&(?:#(\d+)|#x([0-9a-f]+)|([a-z]+));/gi, (whole, decimal, hex, name) => {
        const code = decimal ? Number(decimal) : hex ? parseInt(hex, 16) : null;
        if (code !== null) {
            return code <= 0x10ffff ? String.fromCodePoint(code) : whole;
        }
        return ENTITIES[String(name).toLowerCase()] ?? whole;
    });
}

/** The value of attribute `name` in the form compared: only which properties a style sets, not how it writes them. */
function comparable(name: string, value: string | undefined): string {
    if (value === undefined) {
        // `<video controls>` and `<video controls="controls">` mean the same.
        return name;
    }
    if (name === 'style') {
        const properties = value.split(';').map((rule) => rule.split(':')[0].trim().toLowerCase());
        return properties.filter(Boolean).toSorted().join(';');
    }
    return decoded(value).trim() || name;
}

/** The comments of `html`, and the rest of it. */
function apart(html: string): { comments: string[]; rest: string } {
    const comments: string[] = [];
    let rest = '';
    let from = 0;
    for (;;) {
        const start = html.indexOf('<!--', from);
        const end = start < 0 ? -1 : html.indexOf('-->', start + 4);
        if (end < 0) {
            // A comment without an end is left in the rest, where it counts as something unreadable.
            return { comments, rest: rest + html.slice(from) };
        }
        comments.push(html.slice(start, end));
        rest += html.slice(from, start);
        from = end + 3;
    }
}

/** Every tag, attribute and comment of `html`, with how often it occurs. */
function inventory(html: string): Map<string, number> {
    const found = new Map<string, number>();
    const add = (item: string) => found.set(item, (found.get(item) ?? 0) + 1);
    const { comments, rest } = apart(html);
    comments.forEach(add);
    for (const [, name, attributes, unreadable] of rest.replace(LAST_BREAK, '').matchAll(TAG)) {
        if (name === undefined) {
            add(`unreadable ${unreadable}`);
            continue;
        }
        const lower = name.toLowerCase();
        const tag = SAME_TAG[lower] ?? lower;
        add(`<${tag}`);
        for (const [, key, double, single, bare] of attributes.matchAll(ATTRIBUTE)) {
            const attribute = key.toLowerCase();
            const value = double ?? single ?? bare;
            if (attribute === 'rel') {
                // WHY word by word: the editor adds `noopener` to links opening a window.
                (value ?? '').split(/\s+/).forEach((word) => add(`${tag} rel=${word.toLowerCase()}`));
            } else {
                add(`${tag} ${attribute}=${comparable(attribute, value)}`);
            }
        }
    }
    return found;
}

/** How often an embedded page is kept from running, which the editor does to those it does not know. */
function sandboxed(items: Map<string, number>): number {
    return [...items].reduce((sum, [item, times]) => (item.startsWith('iframe sandbox=') ? sum + times : sum), 0);
}

/**
 * Whether `edited`, which the editor made of `original`, lacks a tag, an attribute or a comment `original` has, or stops
 * an embedded page from working. What else it adds (a paragraph around bare text) and how it writes things (spaces,
 * quotes, entities) does not count.
 */
export function losesMarkup(original: string, edited: string): boolean {
    const kept = inventory(edited);
    const had = inventory(original);
    if (sandboxed(kept) > sandboxed(had)) {
        return true;
    }
    for (const [item, times] of had) {
        if ((kept.get(item) ?? 0) < times) {
            return true;
        }
    }
    return false;
}

/** The part of a clipboard or a drop that says what kind of files it carries. */
export type Carried = { files?: ArrayLike<{ type: string }> | null; types?: ArrayLike<string> | null } | null;

/**
 * Whether what is pasted or dropped is a picture and nothing else. Text copied from a word processor carries a picture of
 * itself besides, and is taken as text.
 */
export function onlyPictures(carried: Carried): boolean {
    const files = Array.from(carried?.files ?? []);
    const text = Array.from(carried?.types ?? []).some((type) => type === 'text/html' || type === 'text/plain');
    return !text && files.length > 0 && files.every((file) => file.type.startsWith('image/'));
}
