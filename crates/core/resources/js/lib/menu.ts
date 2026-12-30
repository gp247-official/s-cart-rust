/**
 * Rules of the sidebar (ADR-admin-shell-grouped-navigation): which entry the current page belongs to, and which groups
 * stand open. The groups an administrator opened are kept in the browser: a display preference, not a setting of the site.
 *
 * AI-DLC: unit admin-shell · story US-admin-shell-grouped-navigation
 * @aidlc-unit admin-shell
 * @aidlc-story US-admin-shell-grouped-navigation
 * @aidlc-adr ADR-admin-shell-grouped-navigation
 */

import { adminUrl, type MenuNode } from './types';

/** Where the browser keeps the open groups. */
export const OPEN_GROUPS_KEY = 'gp247-admin-menu-open';

/** Address of a menu link. */
export function menuUrl(path: string, adminPrefix: string): string {
    return adminUrl(path === '' ? '' : `/${path}`, adminPrefix) || '/';
}

/** Every link of the menu, the ones inside groups included. */
function links(nodes: MenuNode[]): MenuNode[] {
    return nodes.flatMap((node) => (node.path === null ? links(node.children) : [node]));
}

/**
 * The link the page at `url` belongs to: the page itself, or the closest screen above it (`/order` for
 * `/order/detail/1`). The start page only stands for itself.
 */
export function activeLink(menu: MenuNode[], url: string, adminPrefix: string): MenuNode | null {
    const page = (url.split(/[?#]/)[0] ?? '').replace(/\/$/, '') || '/';
    let best: MenuNode | null = null;
    for (const link of links(menu)) {
        const target = menuUrl(link.path ?? '', adminPrefix);
        const matches = page === target || (link.path !== '' && page.startsWith(`${target}/`));
        if (matches && (best === null || (link.path ?? '').length > (best.path ?? '').length)) {
            best = link;
        }
    }
    return best;
}

/** Whether `node` is the link `key` or a group around it. */
export function holds(node: MenuNode, key: string | undefined): boolean {
    return key !== undefined && (node.key === key || node.children.some((child) => holds(child, key)));
}

/** The groups the browser remembers as open; none when it remembers nothing readable. */
export function readOpenGroups(stored: string | null): string[] {
    try {
        const value: unknown = JSON.parse(stored ?? '[]');
        return Array.isArray(value) ? value.filter((key): key is string => typeof key === 'string') : [];
    } catch {
        return [];
    }
}

/** `open` after group `key` was opened or closed. */
export function withGroup(open: string[], key: string, isOpen: boolean): string[] {
    const others = open.filter((other) => other !== key);
    return isOpen ? [...others, key] : others;
}
