/**
 * Unit tests of the media library client.
 *
 * @aidlc-unit admin-shell
 */

import { describe, expect, it } from 'vite-plus/test';
import {
    below,
    crumbs,
    extensionLabel,
    fileSize,
    firstMessage,
    inLibrary,
    listQuery,
    previewable,
    storeOfFolder,
} from './media';

describe('listQuery', () => {
    it('names only what is set', () => {
        expect(listQuery({ category: 'banner', folder: '' }, ' ', 1)).toBe('category=banner');
        expect(listQuery({ category: 'banner', store: 'STO-1', folder: 'a/b' }, 'sale', 2)).toBe(
            'category=banner&store=STO-1&folder=a%2Fb&q=sale&page=2',
        );
    });
});

describe('crumbs', () => {
    it('opens each folder on the way down', () => {
        expect(crumbs('')).toEqual([]);
        expect(crumbs('a/b')).toEqual([
            { name: 'a', folder: 'a' },
            { name: 'b', folder: 'a/b' },
        ]);
        expect(below('', 'a')).toBe('a');
        expect(below('a', 'b')).toBe('a/b');
    });
});

describe('answers', () => {
    it('reads the first validation message', () => {
        expect(firstMessage({ errors: { file: ['Too large'] } })).toBe('Too large');
        expect(firstMessage({ errors: { file: 'Too large' } })).toBe('Too large');
        expect(firstMessage({ message: 'x' })).toBeNull();
        expect(firstMessage(null)).toBeNull();
    });
});

describe('texts', () => {
    it('writes sizes for people', () => {
        expect(fileSize(820)).toBe('820 B');
        expect(fileSize(12_400)).toBe('12 KB');
        expect(fileSize(3_600_000)).toBe('3.4 MB');
    });

    it('names the type of a file', () => {
        expect(extensionLabel('Terms.docx')).toBe('DOCX');
        expect(extensionLabel('.env')).toBe('?');
    });

    it('tells files of the library from other addresses', () => {
        expect(inLibrary(' /data/banner/a.png')).toBe(true);
        expect(inLibrary('https://cdn.example.com/data/a.png')).toBe(false);
        expect(inLibrary('')).toBe(false);
    });

    it('finds the store of an image folder', () => {
        expect(storeOfFolder('/data/banner/STO-1')).toBe('STO-1');
        expect(storeOfFolder('/data/banner')).toBe('');
        expect(storeOfFolder(null)).toBe('');
    });
});

describe('previewable', () => {
    it('loads paths of the site and web addresses only', () => {
        for (const good of ['/data/a.png', 'data/a.png', 'https://cdn.example.com/a.png']) {
            expect(previewable(good)).toBe(true);
        }
        for (const bad of ['', 'javascript:alert(1)', 'data:image/png;base64,AA', '//evil.example/a.png', '/\\evil']) {
            expect(previewable(bad)).toBe(false);
        }
    });
});
