/**
 * @aidlc-unit plugin-mcp-server
 * @aidlc-story US-plugin-mcp-server-connect-guide
 */
import { afterEach, describe, expect, it, vi } from 'vitest';
import { clientSetups, reachOf, tryAddress } from './clients';

const ENDPOINT = 'https://shop.example.com/api/core/mcp';

describe('clientSetups', () => {
    it('names the address in every setup and holds no token', () => {
        for (const setup of clientSetups(ENDPOINT)) {
            expect(setup.text).toContain(ENDPOINT);
            expect(setup.text).toMatch(/GP247_MCP_TOKEN|gp247-mcp-token/);
        }
    });

    it('writes files that can be read', () => {
        const [, cursor, vscode] = clientSetups(ENDPOINT).map((setup) => setup.text);
        expect(JSON.parse(cursor).mcpServers.gp247.url).toBe(ENDPOINT);
        expect(JSON.parse(vscode).servers.gp247.type).toBe('http');
    });
});

describe('tryAddress', () => {
    afterEach(() => vi.unstubAllGlobals());

    it('tells what the answer of the probe means', () => {
        expect(reachOf({ ok: true, authorization_header: true })).toBe('ok');
        expect(reachOf({ ok: true, authorization_header: false })).toBe('header_missing');
        expect(reachOf({})).toBe('unreachable');
        expect(reachOf(null)).toBe('unreachable');
    });

    it('takes a refused or broken request for an address that does not answer', async () => {
        vi.stubGlobal(
            'fetch',
            vi.fn(async () => new Response('{}', { status: 404 })),
        );
        expect(await tryAddress('/x')).toBe('unreachable');
        vi.stubGlobal(
            'fetch',
            vi.fn(async () => Promise.reject(new TypeError('blocked'))),
        );
        expect(await tryAddress('/x')).toBe('unreachable');
        vi.stubGlobal(
            'fetch',
            vi.fn(async () => Response.json({ ok: true, authorization_header: true })),
        );
        expect(await tryAddress('/x')).toBe('ok');
    });
});
