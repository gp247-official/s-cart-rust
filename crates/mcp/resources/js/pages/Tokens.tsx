/**
 * MCP tokens (`mcp::Tokens`): the tokens an administrator gives their AI agents, and how to connect an agent. A token is shown
 * once, right after it was made; the server keeps only its digest.
 *
 * AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-access-token
 * @aidlc-unit plugin-mcp-server
 * @aidlc-story US-plugin-mcp-server-access-token
 * @aidlc-story US-plugin-mcp-server-connect-guide
 */

import { router, useForm, usePage } from '@inertiajs/react';
import { Button, ButtonLink } from '@gp247-core/components/Button';
import { Badge, Card, EmptyState } from '@gp247-core/components/Card';
import { CheckboxList } from '@gp247-core/components/CheckboxList';
import { ConfirmDialog } from '@gp247-core/components/ConfirmDialog';
import { FormField, Select } from '@gp247-core/components/fields';
import { TextField } from '@gp247-core/components/form';
import AdminLayout from '@gp247-core/layouts/AdminLayout';
import { useCan } from '@gp247-core/lib/can';
import { useT } from '@gp247-core/lib/i18n';
import { adminUrl, type AdminSharedProps } from '@gp247-core/lib/types';
import { useState, type FormEvent } from 'react';
import { clientSetups, tryAddress, type Reach } from '../lib/clients';

type Token = {
    id: string;
    name: string;
    owner: string;
    write: boolean;
    tools: string[];
    created_at: string | null;
    expires_at: string | null;
    last_used_at: string | null;
    expired: boolean;
};
type Tool = { name: string; write: boolean };
type TokensProps = {
    tokens: Token[];
    administrator: boolean;
    open: boolean;
    endpoint: string;
    probe: string;
    mayWrite: boolean;
    mayConfigure: boolean;
    tools: Tool[];
    days: number;
    maxDays: number;
};

/** `data-testid` of an element of the screen; the names are those of S-Cart PHP. */
const testId = (element: string) => `plugin-mcp-server-${element}`;
/** `value` as the lists of the admin area show a time. */
const shownTime = (value: string | null) => value?.slice(0, 16).replace('T', ' ');

/** MCP tokens page. */
export default function Tokens(props: TokensProps) {
    const t = useT();
    const page = usePage<AdminSharedProps>();
    const prefix = page.props.app.adminPrefix;
    const url = adminUrl('/mcp/tokens', prefix);
    const canWrite = useCan('POST', url);
    const [revoking, setRevoking] = useState<Token | null>(null);
    const newToken = page.flash?.mcp_token;
    const revoke = (id: string) =>
        router.post(`${url}/${id}/revoke`, {}, { preserveScroll: true, onFinish: () => setRevoking(null) });
    return (
        <AdminLayout titleKey="admin.menu_titles.mcp">
            <div className="flex flex-wrap items-start justify-between gap-4">
                <p className="max-w-3xl text-sm text-gray-600 dark:text-gray-300">{t('admin.mcp.subtitle')}</p>
                {props.mayConfigure ? (
                    <ButtonLink href={adminUrl('/mcp/settings', prefix)} size="sm" testId={testId('settings-link')}>
                        {t('admin.mcp.open_settings')}
                    </ButtonLink>
                ) : null}
            </div>
            {props.open ? null : (
                <p
                    role="alert"
                    className="rounded border border-amber-300 bg-amber-50 p-3 text-sm text-amber-900 dark:border-amber-700 dark:bg-amber-950 dark:text-amber-100"
                    data-testid={testId('endpoint-disabled')}
                >
                    {t('admin.mcp.endpoint_disabled')}
                </p>
            )}
            {typeof newToken === 'string' ? <NewToken key={newToken} value={newToken} /> : null}
            {canWrite ? <TokenForm {...props} url={url} /> : null}
            <Card
                title={t('admin.mcp.list_title')}
                hint={t(props.administrator ? 'admin.mcp.list_subtitle_all' : 'admin.mcp.list_subtitle_own')}
                testId={testId('tokens')}
            >
                {props.tokens.length === 0 ? (
                    <EmptyState message={t('admin.mcp.no_tokens')} testId={testId('no-tokens')} />
                ) : (
                    <TokenTable
                        tokens={props.tokens}
                        administrator={props.administrator}
                        canWrite={canWrite}
                        onRevoke={setRevoking}
                    />
                )}
                <p className="mt-4 text-xs text-gray-500 dark:text-gray-400">{t('admin.mcp.password_revoke_note')}</p>
            </Card>
            <Guide endpoint={props.endpoint} probe={props.probe} />
            <ConfirmDialog
                open={revoking !== null}
                message={t('admin.mcp.revoke_confirm')}
                confirmLabel={t('action.confirm_yes')}
                cancelLabel={t('action.confirm_cancel')}
                testId={testId('revoke-confirm')}
                onConfirm={() => revoking && revoke(revoking.id)}
                onCancel={() => setRevoking(null)}
            />
        </AdminLayout>
    );
}

/** A text to copy, with the button that does it. */
function Copyable({ text, label, name }: { text: string; label: string; name: string }) {
    const t = useT();
    const [copied, setCopied] = useState(false);
    const copy = () =>
        navigator.clipboard?.writeText(text).then(
            () => setCopied(true),
            () => setCopied(false),
        );
    return (
        <div className="space-y-2">
            <div className="flex items-center justify-between gap-2">
                <span className="text-sm font-medium">{label}</span>
                <Button variant="secondary" size="sm" onClick={copy} testId={testId(`${name}-copy`)}>
                    {t(copied ? 'admin.mcp.copy_done' : 'admin.mcp.copy')}
                </Button>
            </div>
            <pre
                className="max-h-80 overflow-y-auto rounded bg-gray-50 p-3 font-mono text-xs break-all whitespace-pre-wrap text-gray-700 select-all dark:bg-gray-900 dark:text-gray-200"
                data-testid={testId(name)}
            >
                {text}
            </pre>
        </div>
    );
}

/** The token just made, to copy now or never. */
function NewToken({ value }: { value: string }) {
    const t = useT();
    return (
        <div
            role="status"
            className="space-y-2 rounded border border-amber-300 bg-amber-50 p-3 text-sm text-amber-900 dark:border-amber-700 dark:bg-amber-950 dark:text-amber-100"
        >
            <p>{t('admin.mcp.token_created_hint')}</p>
            <Copyable text={value} label={t('admin.mcp.token_created_title')} name="plain-token" />
        </div>
    );
}

/** The form of a new token. */
function TokenForm({ url, mayWrite, tools, days, maxDays }: TokensProps & { url: string }) {
    const t = useT();
    const form = useForm({ name: '', level: 'read', days: String(days), tools: [] as string[] });
    const usable = tools.filter((tool) => form.data.level === 'write' || !tool.write);
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(url, { preserveScroll: true, onSuccess: () => form.reset() });
    };
    return (
        <Card title={t('admin.mcp.create_title')} hint={t('admin.mcp.create_subtitle')} testId={testId('create')}>
            <form onSubmit={submit} className="grid gap-4 sm:grid-cols-2" noValidate>
                <TextField
                    label={t('admin.mcp.token_name')}
                    name="name"
                    value={form.data.name}
                    error={form.errors.name}
                    onChange={(value) => form.setData('name', value)}
                    autoComplete="off"
                    testId={testId('name')}
                />
                <TextField
                    label={t('admin.mcp.token_days', { max: String(maxDays) })}
                    name="days"
                    type="number"
                    min={1}
                    max={maxDays}
                    value={form.data.days}
                    error={form.errors.days}
                    onChange={(value) => form.setData('days', value)}
                    testId={testId('days')}
                />
                <FormField
                    id="mcp-level"
                    label={t('admin.mcp.token_level')}
                    hint={t(mayWrite ? 'admin.mcp.level_write_hint' : 'admin.mcp.level_write_off')}
                    error={form.errors.level}
                    testId={testId('level-field')}
                >
                    <Select
                        id="mcp-level"
                        value={form.data.level}
                        options={[
                            { value: 'read', label: t('admin.mcp.level_read') },
                            ...(mayWrite ? [{ value: 'write', label: t('admin.mcp.level_write') }] : []),
                        ]}
                        onChange={(value) => form.setData('level', value)}
                        testId={testId('level')}
                    />
                </FormField>
                <div className="space-y-2">
                    <CheckboxList
                        label={t('admin.mcp.token_tools')}
                        choices={usable.map((tool) => ({
                            id: tool.name,
                            label: t(`admin.mcp.setting_tool_${tool.name}`),
                        }))}
                        selected={form.data.tools}
                        onChange={(selected) => form.setData('tools', selected)}
                        filterPlaceholder={t('admin.mcp.tools_filter')}
                        emptyLabel={t('admin.mcp.all_tools')}
                        error={form.errors.tools}
                        testId={testId('tools')}
                    />
                    <p className="text-xs text-gray-500 dark:text-gray-400">{t('admin.mcp.token_tools_hint')}</p>
                </div>
                <div className="flex justify-end sm:col-span-2">
                    <Button type="submit" busy={form.processing} testId={testId('create-submit')}>
                        {t('admin.mcp.create')}
                    </Button>
                </div>
            </form>
        </Card>
    );
}

type TokenTableProps = {
    tokens: Token[];
    administrator: boolean;
    canWrite: boolean;
    onRevoke: (token: Token) => void;
};

/** The tokens. */
function TokenTable({ tokens, administrator, canWrite, onRevoke }: TokenTableProps) {
    const t = useT();
    const heading = (name: string) => t(`admin.mcp.${name}`);
    return (
        <div className="-mx-4 overflow-x-auto">
            <table className="stack-table">
                <thead>
                    <tr>
                        <th>{heading('col_name')}</th>
                        {administrator ? <th>{heading('col_owner')}</th> : null}
                        <th>{heading('col_level')}</th>
                        <th>{heading('col_expires')}</th>
                        <th>{heading('col_last_used')}</th>
                        <th>{heading('col_status')}</th>
                        <th />
                    </tr>
                </thead>
                <tbody>
                    {tokens.map((token) => (
                        <tr key={token.id} data-testid={testId('token-row')} data-name={token.name}>
                            <td>{token.name}</td>
                            {administrator ? <td data-label={heading('col_owner')}>{token.owner}</td> : null}
                            <td data-label={heading('col_level')}>
                                {heading(token.write ? 'level_write' : 'level_read')}
                                <p className="font-mono text-xs break-words text-gray-500 dark:text-gray-400">
                                    {token.tools.length === 0 ? heading('all_tools') : token.tools.join(', ')}
                                </p>
                            </td>
                            <td data-label={heading('col_expires')}>{shownTime(token.expires_at) ?? '—'}</td>
                            <td data-label={heading('col_last_used')}>
                                {shownTime(token.last_used_at) ?? heading('never_used')}
                            </td>
                            <td data-label={heading('col_status')}>
                                <Badge tone={token.expired ? 'idle' : 'done'}>
                                    {heading(token.expired ? 'expired' : 'status_active')}
                                </Badge>
                            </td>
                            <td className="end">
                                {canWrite && !token.expired ? (
                                    <Button
                                        variant="danger"
                                        size="sm"
                                        onClick={() => onRevoke(token)}
                                        testId={testId('revoke')}
                                    >
                                        {heading('revoke')}
                                    </Button>
                                ) : null}
                            </td>
                        </tr>
                    ))}
                </tbody>
            </table>
        </div>
    );
}

/** How to connect an agent, and whether it will get through. */
function Guide({ endpoint, probe }: { endpoint: string; probe: string }) {
    const t = useT();
    const setups = clientSetups(endpoint);
    const [shown, setShown] = useState(setups[0].key);
    const [reach, setReach] = useState<Reach | 'running' | null>(null);
    const setup = setups.find((client) => client.key === shown);
    const check = () => {
        setReach('running');
        void tryAddress(probe).then(setReach);
    };
    return (
        <Card title={t('admin.mcp.guide_title')} testId={testId('guide')}>
            <div className="space-y-4">
                <Copyable text={endpoint} label={t('admin.mcp.endpoint_url')} name="endpoint-url" />
                {endpoint.startsWith('https://') ? null : (
                    <p
                        role="alert"
                        className="text-sm text-amber-800 dark:text-amber-200"
                        data-testid={testId('no-https')}
                    >
                        {t('admin.mcp.no_https')}
                    </p>
                )}
                <p className="text-sm text-gray-600 dark:text-gray-300">{t('admin.mcp.guide_hint')}</p>
                <div role="tablist" className="flex flex-wrap gap-2">
                    {[...setups, { key: 'claude-desktop', name: 'Claude Desktop / claude.ai' }].map((client) => (
                        <Button
                            key={client.key}
                            role="tab"
                            aria-selected={shown === client.key}
                            variant={shown === client.key ? 'primary' : 'secondary'}
                            size="sm"
                            onClick={() => setShown(client.key)}
                            testId={testId(`tab-${client.key}`)}
                        >
                            {client.name}
                        </Button>
                    ))}
                </div>
                {setup ? (
                    <Copyable key={setup.key} text={setup.text} label={setup.where} name={`snippet-${setup.key}`} />
                ) : (
                    <p className="text-sm text-gray-600 dark:text-gray-300">{t('admin.mcp.guide_claude_desktop')}</p>
                )}
                <div className="flex flex-wrap items-center gap-3 border-t border-gray-200 pt-4 dark:border-gray-700">
                    <Button variant="secondary" busy={reach === 'running'} onClick={check} testId={testId('check')}>
                        {t('admin.mcp.check')}
                    </Button>
                    <span className="text-xs text-gray-500 dark:text-gray-400">{t('admin.mcp.check_hint')}</span>
                </div>
                {reach ? (
                    <p
                        role="status"
                        className={
                            reach === 'ok'
                                ? 'text-sm text-green-700 dark:text-green-300'
                                : 'text-sm text-amber-800 dark:text-amber-200'
                        }
                        data-testid={testId(`check-${reach.replace('_', '-')}`)}
                    >
                        {t(`admin.mcp.check_${reach}`)}
                    </p>
                ) : null}
            </div>
        </Card>
    );
}
