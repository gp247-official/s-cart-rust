import { describe, expect, it } from 'vite-plus/test';

import { MAX_DEPTH, parseRichText, type RichNode } from './richText';

describe('parseRichText', () => {
    it('keeps plain text as one piece and decodes the entities stored texts use', () => {
        expect(parseRichText('Tom &amp; Jerry&nbsp;&lt;3')).toEqual(['Tom & Jerry <3']);
    });

    it('turns allowlisted tags into nested elements', () => {
        expect(parseRichText('Save <b>now <i>please</i></b>!')).toEqual([
            'Save ',
            { tag: 'b', children: ['now ', { tag: 'i', children: ['please'] }] },
            '!',
        ]);
        expect(parseRichText('a<br/>b<BR>c')).toEqual([
            'a',
            { tag: 'br', children: [] },
            'b',
            { tag: 'br', children: [] },
            'c',
        ]);
    });

    it('shows any other markup as text, so a label cannot inject a script or an attribute', () => {
        expect(parseRichText('<script>alert(1)</script>')).toEqual(['<script>alert(1)</script>']);
        expect(parseRichText('<b onclick="x()">hi</b>')).toEqual(['<b onclick="x()">hi</b>']);
        expect(parseRichText('<a href="https://evil.test">go</a>')).toEqual(['<a href="https://evil.test">go</a>']);
    });

    it('keeps a stray closing tag as text and closes tags left open', () => {
        expect(parseRichText('x</b>y')).toEqual(['x</b>y']);
        expect(parseRichText('<b>bold <i>both')).toEqual([
            { tag: 'b', children: ['bold ', { tag: 'i', children: ['both'] }] },
        ]);
        expect(parseRichText('<b><i>x</b>y')).toEqual([{ tag: 'b', children: [{ tag: 'i', children: ['x'] }] }, 'y']);
    });

    it('keeps opening tags nested deeper than the limit as text', () => {
        let nodes: RichNode[] = parseRichText(`${'<b>'.repeat(MAX_DEPTH + 4)}x`);
        let depth = 0;
        while (nodes.length === 1 && typeof nodes[0] !== 'string') {
            nodes = nodes[0].children;
            depth += 1;
        }
        expect(depth).toBe(MAX_DEPTH);
        expect(nodes).toEqual(['<b><b><b><b>x']);
    });
});
