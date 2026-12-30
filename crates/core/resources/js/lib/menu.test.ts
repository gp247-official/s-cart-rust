import { describe, expect, it } from 'vite-plus/test';

import { iconName } from '../components/Icon';
import { activeLink, holds, menuUrl, readOpenGroups, withGroup } from './menu';
import type { MenuNode } from './types';

const link = (key: string, path: string): MenuNode => ({ key, label: key, icon: null, path, children: [] });
const menu: MenuNode[] = [
    link('home', ''),
    {
        key: 'orders',
        label: 'orders',
        icon: 'shopping-cart',
        path: null,
        children: [link('orders.list', 'order'), link('orders.status', 'order_status')],
    },
    {
        key: 'extension',
        label: 'extension',
        icon: null,
        path: null,
        children: [link('extension.list', 'extension'), link('extension.online', 'extension/online')],
    },
];

describe('the link the current page belongs to', () => {
    const key = (url: string) => activeLink(menu, url, '/admin')?.key;

    it('is the page itself, whatever its query', () => {
        expect(key('/admin/order')).toBe('orders.list');
        expect(key('/admin/order?page=2')).toBe('orders.list');
        expect(key('/admin/order_status')).toBe('orders.status');
    });

    it('is the closest screen above a page that is not in the menu', () => {
        expect(key('/admin/order/detail/1')).toBe('orders.list');
        expect(key('/admin/extension/online/abc')).toBe('extension.online');
        expect(key('/admin/extension/keys')).toBe('extension.list');
    });

    it('is the start page only on the start page', () => {
        expect(key('/admin')).toBe('home');
        expect(key('/admin/unknown')).toBeUndefined();
    });
});

describe('the open groups', () => {
    it('always hold the current page', () => {
        expect(holds(menu[1]!, 'orders.list')).toBe(true);
        expect(holds(menu[2]!, 'orders.list')).toBe(false);
        expect(holds(menu[2]!, undefined)).toBe(false);
    });

    it('are read from the browser, and anything unreadable counts as none', () => {
        expect(readOpenGroups('["orders"]')).toEqual(['orders']);
        expect(readOpenGroups(null)).toEqual([]);
        expect(readOpenGroups('{"orders":1}')).toEqual([]);
        expect(readOpenGroups('not json')).toEqual([]);
        expect(readOpenGroups('[1,"orders"]')).toEqual(['orders']);
    });

    it('change one at a time', () => {
        expect(withGroup(['orders'], 'extension', true)).toEqual(['orders', 'extension']);
        expect(withGroup(['orders', 'extension'], 'orders', false)).toEqual(['extension']);
        expect(withGroup(['orders'], 'orders', true)).toEqual(['orders']);
    });
});

describe('menu addresses and icons', () => {
    it('put the path below the admin prefix', () => {
        expect(menuUrl('', '/admin')).toBe('/admin');
        expect(menuUrl('order', '/admin')).toBe('/admin/order');
    });

    it('draw the general icon for a name the kit does not know', () => {
        expect(iconName('shopping-cart')).toBe('shopping-cart');
        expect(iconName('rocket-of-a-plugin')).toBe('general');
        expect(iconName('toString')).toBe('general');
        expect(iconName(null)).toBe('general');
    });
});
