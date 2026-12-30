/**
 * A translated label with its allowlisted inline markup rendered as elements (ADR-admin-shell-admin-client-i18n
 * decision 4). Every other character is React text, escaped by React; the label never reaches `innerHTML`.
 *
 * AI-DLC: unit admin-shell · story US-admin-shell-language-text-encoded-on-write
 * @aidlc-unit admin-shell
 * @aidlc-story US-UI-007
 * @aidlc-story US-admin-shell-language-text-encoded-on-write
 * @aidlc-adr ADR-admin-shell-admin-client-i18n
 */

import { createElement, Fragment, type ReactNode } from 'react';
import { parseRichText, type RichNode } from '../lib/richText';

function render(nodes: RichNode[]): ReactNode[] {
    return nodes.map((node, index) =>
        typeof node === 'string'
            ? createElement(Fragment, { key: index }, node)
            : createElement(node.tag, { key: index }, ...(node.tag === 'br' ? [] : render(node.children))),
    );
}

/** `text` with `<b>`, `<i>`, `<br>`… shown as formatting and anything else shown as typed. */
export function RichLabel({ text, testId }: { text: string; testId?: string }) {
    return <span data-testid={testId}>{render(parseRichText(text))}</span>;
}
