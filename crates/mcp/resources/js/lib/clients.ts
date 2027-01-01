/**
 * What to put into each program to connect it to the shop. The token is never written into it: the program reads it from the
 * environment, or asks for it.
 *
 * AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-connect-guide
 * @aidlc-unit plugin-mcp-server
 * @aidlc-story US-plugin-mcp-server-connect-guide
 */

/** A program agents run in, and what to give it. */
export type ClientSetup = { key: string; name: string; where: string; text: string };

/** The setups for the shop at `endpoint`. */
export function clientSetups(endpoint: string): ClientSetup[] {
    const json = (value: unknown) => JSON.stringify(value, null, 4);
    return [
        {
            key: 'claude-code',
            name: 'Claude Code',
            where: 'Terminal',
            text: `claude mcp add --transport http gp247 ${endpoint} --header "Authorization: Bearer $GP247_MCP_TOKEN"`,
        },
        {
            key: 'cursor',
            name: 'Cursor',
            where: 'mcp.json',
            text: json({
                mcpServers: { gp247: { url: endpoint, headers: { Authorization: 'Bearer ${env:GP247_MCP_TOKEN}' } } },
            }),
        },
        {
            key: 'vscode',
            name: 'VS Code',
            where: '.vscode/mcp.json',
            text: json({
                servers: {
                    gp247: {
                        type: 'http',
                        url: endpoint,
                        headers: { Authorization: 'Bearer ${input:gp247-mcp-token}' },
                    },
                },
                inputs: [
                    { id: 'gp247-mcp-token', type: 'promptString', description: 'GP247 MCP token', password: true },
                ],
            }),
        },
    ];
}

/** How a try of the address ended. */
export type Reach = 'ok' | 'header_missing' | 'unreachable';

/** What the probe's answer means; `null` for no answer at all. */
export function reachOf(answer: { ok?: unknown; authorization_header?: unknown } | null): Reach {
    if (answer?.ok !== true) {
        return 'unreachable';
    }
    return answer.authorization_header === true ? 'ok' : 'header_missing';
}

/** Calls the probe at `path` the way an agent calls the endpoint. */
export async function tryAddress(path: string): Promise<Reach> {
    try {
        const answer = await fetch(path, {
            headers: { Accept: 'application/json', Authorization: 'Bearer gp247-mcp-probe' },
            credentials: 'omit',
            redirect: 'error',
        });
        return reachOf(answer.ok ? await answer.json() : null);
    } catch {
        return 'unreachable';
    }
}
