/**
 * Marketplace screen (`core::extension/Online`): the plugins and templates of the GP247 marketplace with what can be
 * done with each on this site. The page opens at once; the catalog is loaded behind it. Administrators only.
 *
 * AI-DLC: unit plugin-manager · story US-PLG-002
 * @aidlc-unit plugin-manager
 * @aidlc-story US-PLG-002
 * @aidlc-story US-PLG-005
 * @aidlc-story US-PLG-online-catalog-all-cores
 * @aidlc-story US-PLG-config-code-filter
 * @aidlc-adr ADR-plugin-manager-marketplace-online-install
 */

import { Deferred, Link, router, usePage } from '@inertiajs/react';
import { useState, type FormEvent, type ReactNode } from 'react';
import { Button } from '../../components/Button';
import { Card, EmptyState } from '../../components/Card';
import { Checkbox, TextField } from '../../components/form';
import AdminLayout from '../../layouts/AdminLayout';
import { useT } from '../../lib/i18n';
import { adminUrl, type AdminSharedProps } from '../../lib/types';
import { onlineQuery, pageNumbers, toggled, type OnlineFilters } from './online';

/** One line of the catalog. */
type Row = {
    key: string;
    name: string;
    description: string;
    version: string;
    cores: string[];
    free: boolean;
    price: string | null;
    author: string;
    link: string | null;
    rated: number;
    reviews: number;
    downloads: number | null;
} & (
    | { state: 'built_in' | 'on_disk' | 'core_not_supported' }
    | { state: 'orphan'; data_version: string | null }
    | { state: 'pending'; waiting: string }
    | { state: 'update'; current: string; license_needed: boolean }
    | { state: 'installed'; current: string }
    | { state: 'needs_core'; needed: string }
    | { state: 'install'; license_needed: boolean }
);

/** The catalog, or why there is none. */
type Catalog =
    | { rows: Row[]; page: number; last_page: number; total: number; groups: [string, number][] | null }
    | { error: string };

type Connection = {
    readiness: 'off' | 'not_connected' | 'no_keys' | 'ready';
    site: string;
    local_site: boolean;
    /** The license is set in the environment, so it is not changed from here. */
    from_environment: boolean;
};

type OnlineProps = {
    type: 'plugin' | 'template';
    filters: OnlineFilters;
    sorts: string[];
    groups: { key: string; label: string }[];
    core: string;
    connection: Connection;
    catalog?: Catalog;
};

/** Marketplace screen. */
export default function Online(props: OnlineProps) {
    const { type, filters, connection, catalog } = props;
    const t = useT();
    const { app, errors } = usePage<AdminSharedProps & { errors: Record<string, string> }>().props;
    const url = (path: string) => adminUrl(path, app.adminPrefix);
    const [asked, setAsked] = useState<string | null>(null);
    const visit = (next: OnlineFilters, page = 1, nextType: string = type) =>
        router.get(url('/extension/online'), onlineQuery(nextType, next, page), { preserveScroll: page === 1 });
    const act = (row: Row, action: 'install' | 'update', license: string) => {
        setAsked(row.key);
        router.post(
            url(`/extension/online/${type}/${encodeURIComponent(row.key)}/${action}`),
            license === '' ? {} : { license },
            { preserveScroll: true, preserveState: true },
        );
    };

    return (
        <AdminLayout titleKey="admin.extension.online">
            <ConnectionCard connection={connection} url={url} />
            {errors.online && asked === null ? (
                <p
                    className="rounded bg-red-50 dark:bg-red-950 p-3 text-sm text-red-700 dark:text-red-300"
                    role="alert"
                    data-testid="plugin-manager-online-error"
                >
                    {errors.online}
                </p>
            ) : null}
            <Card
                testId="plugin-manager-online"
                actions={<TypeTabs type={type} onChange={(next) => visit({ ...filters, groups: [] }, 1, next)} />}
            >
                <FilterBar {...props} onChange={(next) => visit(next)} />
                {connection.readiness === 'off' || connection.readiness === 'not_connected' ? null : (
                    <Deferred
                        data="catalog"
                        fallback={
                            <p
                                className="py-8 text-center text-sm text-gray-500 dark:text-gray-400"
                                role="status"
                                data-testid="plugin-manager-online-loading"
                            >
                                {t('plugin.online.loading')}
                            </p>
                        }
                    >
                        {catalog && 'error' in catalog ? (
                            <CatalogError code={catalog.error} />
                        ) : catalog ? (
                            <>
                                <GroupChips {...props} counts={catalog.groups} onChange={(next) => visit(next)} />
                                <Rows
                                    rows={catalog.rows}
                                    core={props.core}
                                    installable={connection.readiness === 'ready'}
                                    refused={
                                        asked === null
                                            ? null
                                            : { key: asked, license: errors.license, other: errors.online }
                                    }
                                    reviewUrl={(key) => url(`/extension/${type}/${encodeURIComponent(key)}/review`)}
                                    localUrl={url(`/extension?type=${type}`)}
                                    onAct={act}
                                />
                                <Pager
                                    page={catalog.page}
                                    last={catalog.last_page}
                                    onPage={(page) => visit(filters, page)}
                                />
                            </>
                        ) : null}
                    </Deferred>
                )}
            </Card>
        </AdminLayout>
    );
}

/** Whether this site is connected, and why nothing can be installed when it cannot. */
function ConnectionCard({ connection, url }: { connection: Connection; url: (path: string) => string }) {
    const t = useT();
    const { errors } = usePage<AdminSharedProps & { errors: Record<string, string> }>().props;
    const [busy, setBusy] = useState(false);
    const send = (action: 'connect' | 'disconnect') => {
        setBusy(true);
        router.post(url(`/extension/online/${action}`), {}, { onFinish: () => setBusy(false) });
    };
    const { readiness } = connection;
    const connected = !connection.from_environment && (readiness === 'ready' || readiness === 'no_keys');
    return (
        <Card title={t('plugin.online.connection')} testId="plugin-manager-online-connection">
            <div className="flex flex-wrap items-center gap-3 text-sm" data-state={readiness}>
                <p className="flex-1" data-testid="plugin-manager-online-connection-state">
                    {t(`plugin.online.state.${readiness}`, { site: connection.site })}
                </p>
                {readiness === 'not_connected' ? (
                    <Button busy={busy} testId="plugin-manager-online-connect" onClick={() => send('connect')}>
                        {t('plugin.online.connect')}
                    </Button>
                ) : null}
                {connected ? (
                    <>
                        <Button
                            variant="secondary"
                            busy={busy}
                            testId="plugin-manager-online-reconnect"
                            onClick={() => send('connect')}
                        >
                            {t('plugin.online.reconnect')}
                        </Button>
                        <Button
                            variant="ghost"
                            busy={busy}
                            testId="plugin-manager-online-disconnect"
                            onClick={() => send('disconnect')}
                        >
                            {t('plugin.online.disconnect')}
                        </Button>
                    </>
                ) : null}
            </div>
            {connection.local_site && readiness !== 'off' ? (
                <p
                    className="mt-2 text-sm text-amber-700 dark:text-amber-300"
                    data-testid="plugin-manager-online-local-site"
                >
                    {t('plugin.online.local_site', { site: connection.site })}
                </p>
            ) : null}
            {errors.connection ? (
                <p
                    className="mt-2 text-sm text-red-600 dark:text-red-400"
                    role="alert"
                    data-testid="plugin-manager-online-connection-error"
                >
                    {errors.connection}
                </p>
            ) : null}
        </Card>
    );
}

/** Plugins or templates. */
function TypeTabs({ type, onChange }: { type: string; onChange: (type: string) => void }) {
    const t = useT();
    return (
        <div className="flex gap-2">
            {['plugin', 'template'].map((slug) => (
                <Button
                    key={slug}
                    variant={type === slug ? 'primary' : 'secondary'}
                    aria-pressed={type === slug}
                    testId={`plugin-manager-online-type-${slug}`}
                    onClick={() => onChange(slug)}
                >
                    {t(slug === 'plugin' ? 'plugin.manager.plugins' : 'plugin.manager.templates')}
                </Button>
            ))}
        </div>
    );
}

/** Keyword, price, core and order. */
function FilterBar({ filters, sorts, core, onChange }: OnlineProps & { onChange: (filters: OnlineFilters) => void }) {
    const t = useT();
    const [keyword, setKeyword] = useState(filters.keyword);
    const submit = (event: FormEvent) => {
        event.preventDefault();
        onChange({ ...filters, keyword });
    };
    const select =
        'rounded border border-field bg-white px-3 py-2 min-h-11 text-sm dark:border-gray-500 dark:bg-gray-900';
    return (
        <form onSubmit={submit} className="mb-4 flex flex-wrap items-end gap-3" noValidate>
            <div className="w-56">
                <TextField
                    label={t('admin.extension.search_keyword')}
                    name="keyword"
                    value={keyword}
                    testId="plugin-manager-online-keyword"
                    onChange={setKeyword}
                />
            </div>
            <select
                className={select}
                aria-label={t('admin.extension.compatible')}
                value={filters.compat}
                data-testid="plugin-manager-online-compat-filter"
                onChange={(event) =>
                    onChange({
                        ...filters,
                        keyword,
                        compat: event.target.value === 'compatible' ? 'compatible' : 'all',
                    })
                }
            >
                <option value="all">{t('admin.extension.compat_all')}</option>
                <option value="compatible">{t('admin.extension.compat_only', { current: core })}</option>
            </select>
            <select
                className={select}
                aria-label={t('admin.extension.sort')}
                value={filters.sort}
                data-testid="plugin-manager-online-sort"
                onChange={(event) => onChange({ ...filters, keyword, sort: event.target.value })}
            >
                {sorts.map((sort) => (
                    <option key={sort} value={sort}>
                        {t(`admin.extension.${sort.startsWith('sort_') ? sort : `sort_${sort}`}`)}
                    </option>
                ))}
            </select>
            <div className="flex min-h-11 items-center">
                <Checkbox
                    label={t('admin.extension.only_free')}
                    name="free"
                    checked={filters.free}
                    testId="plugin-manager-online-free"
                    onChange={(free) => onChange({ ...filters, keyword, free })}
                />
            </div>
            <Button type="submit" testId="plugin-manager-online-search">
                {t('admin.extension.search_submit')}
            </Button>
        </form>
    );
}

/** Configuration groups of the whole catalog; a group without any extension is shown but disabled. */
function GroupChips({
    groups,
    filters,
    counts,
    onChange,
}: OnlineProps & { counts: [string, number][] | null; onChange: (filters: OnlineFilters) => void }) {
    const t = useT();
    if (groups.length === 0 || counts === null) {
        return null;
    }
    const total = counts.reduce((sum, [, count]) => sum + count, 0);
    const chip = (active: boolean) =>
        `rounded-full border px-3 py-1 text-xs ${active ? 'border-brand-600 bg-brand-600 text-white' : 'border-field dark:border-gray-500'} disabled:opacity-40`;
    return (
        <div className="mb-3 flex flex-wrap items-center gap-2" data-testid="plugin-config-filter">
            <button
                type="button"
                className={chip(filters.groups.length === 0)}
                aria-pressed={filters.groups.length === 0}
                data-testid="plugin-config-filter-clear"
                onClick={() => onChange({ ...filters, groups: [] })}
            >
                {t('admin.extension.filter_all')} ({total})
            </button>
            {groups.map((group) => {
                const count = counts.find(([key]) => key === group.key)?.[1] ?? 0;
                const active = filters.groups.includes(group.key);
                return (
                    <button
                        key={group.key}
                        type="button"
                        className={chip(active)}
                        aria-pressed={active}
                        disabled={count === 0 && !active}
                        data-testid={`plugin-config-filter-chip-${group.key}`}
                        onClick={() => onChange({ ...filters, groups: toggled(filters.groups, group.key) })}
                    >
                        {t(group.label)} ({count})
                    </button>
                );
            })}
        </div>
    );
}

/** Why the catalog could not be read, with a way to try again. */
function CatalogError({ code }: { code: string }) {
    const t = useT();
    return (
        <div className="py-6 text-center text-sm" role="status" data-testid="plugin-manager-online-catalog-error">
            <p className="mb-3 text-amber-700 dark:text-amber-300">{t(`plugin.error.${code}`)}</p>
            <Button
                variant="secondary"
                testId="plugin-manager-online-retry"
                onClick={() => router.reload({ only: ['catalog'] })}
            >
                {t('plugin.online.retry')}
            </Button>
        </div>
    );
}

type RowsProps = {
    rows: Row[];
    core: string;
    installable: boolean;
    /** Why the last install or update asked from here was refused, and of which line. */
    refused: { key: string; license?: string; other?: string } | null;
    reviewUrl: (key: string) => string;
    localUrl: string;
    onAct: (row: Row, action: 'install' | 'update', license: string) => void;
};

/** The lines of one page. */
function Rows({ rows, ...rest }: RowsProps) {
    const t = useT();
    if (rows.length === 0) {
        return <EmptyState message={t('plugin.online.empty')} testId="plugin-manager-online-empty" />;
    }
    return (
        <div className="-mx-4 overflow-x-auto">
            <table className="stack-table">
                <thead>
                    <tr>
                        <th>{t('admin.extension.name')}</th>
                        <th>{t('admin.extension.version')}</th>
                        <th>{t('admin.extension.price')}</th>
                        <th>{t('admin.extension.rated')}</th>
                        <th>{t('admin.extension.action')}</th>
                    </tr>
                </thead>
                <tbody>
                    {rows.map((row) => (
                        <tr
                            key={row.key}
                            data-testid="plugin-manager-online-row"
                            data-key={row.key}
                            data-state={row.state}
                        >
                            <td className="max-w-md">
                                <div className="font-medium">{row.name}</div>
                                <div className="font-mono text-xs text-gray-500 dark:text-gray-400">{row.key}</div>
                                <p className="text-xs text-gray-500 dark:text-gray-400">{row.description}</p>
                                {row.link ? (
                                    <a
                                        className="text-xs text-brand-600 dark:text-brand-300 underline"
                                        href={row.link}
                                        rel="noopener noreferrer"
                                        target="_blank"
                                    >
                                        {t('plugin.update.product_page')}
                                    </a>
                                ) : null}
                            </td>
                            <td className="font-mono text-xs" data-label={t('admin.extension.version')}>
                                {row.version}
                            </td>
                            <td data-label={t('admin.extension.price')}>
                                {row.free ? t('admin.extension.free') : row.price ? `$${row.price}` : '-'}
                            </td>
                            <td className="text-xs" data-label={t('admin.extension.rated')}>
                                {row.reviews > 0 ? `${row.rated.toFixed(1)} (${row.reviews})` : '-'}
                            </td>
                            <td data-label={t('admin.extension.action')}>
                                <RowAction row={row} {...rest} />
                            </td>
                        </tr>
                    ))}
                </tbody>
            </table>
        </div>
    );
}

/** What can be done with one line. */
function RowAction({
    row,
    core,
    installable,
    refused,
    reviewUrl,
    localUrl,
    onAct,
}: Omit<RowsProps, 'rows'> & { row: Row }) {
    const t = useT();
    const note = (text: string, testId: string, extra?: ReactNode, hint?: string) => (
        <span className="text-xs text-gray-600 dark:text-gray-300" data-testid={testId} title={hint}>
            {text}
            {extra}
        </span>
    );
    const link = (href: string, label: string, testId: string) => (
        <Link className="text-brand-600 dark:text-brand-300 underline" href={href} data-testid={testId}>
            {label}
        </Link>
    );
    switch (row.state) {
        case 'built_in':
            return note(t('plugin.online.built_in'), 'plugin-manager-online-built-in');
        case 'orphan':
            return note(
                t('admin.extension.orphan_badge'),
                `plugin-manager-extension-online-orphan-note-${row.key}`,
                <>
                    {row.data_version ? ` · ${t('plugin.online.data_version', { version: row.data_version })}` : ''} ·{' '}
                    {link(localUrl, t('plugin.online.manage'), 'plugin-manager-online-manage')}
                </>,
                t('plugin.error.orphan_source_missing'),
            );
        case 'on_disk':
            return link(localUrl, t('plugin.online.manage'), 'plugin-manager-online-manage');
        case 'pending':
            return link(reviewUrl(row.key), t('plugin.manager.review'), 'plugin-manager-online-review');
        case 'installed':
            return note(t('plugin.online.installed', { version: row.current }), 'plugin-manager-online-installed');
        case 'needs_core':
            return note(
                t('admin.extension.requires_core', { version: row.needed, current: core }),
                `plugin-manager-online-incompatible-${row.key}`,
                <span className="block text-gray-500 dark:text-gray-400">{t('plugin.online.core_hint')}</span>,
            );
        case 'core_not_supported':
            return note(
                t('admin.extension.unsupported_core', { current: core }),
                `plugin-manager-online-incompatible-${row.key}`,
            );
        default:
            return (
                <InstallForm
                    row={row}
                    licenseNeeded={row.license_needed}
                    installable={installable}
                    refused={refused?.key === row.key ? refused : null}
                    onAct={onAct}
                />
            );
    }
}

/** Install or update, with the license of a paid extension. */
function InstallForm({
    row,
    licenseNeeded,
    installable,
    refused,
    onAct,
}: {
    row: Row;
    licenseNeeded: boolean;
    installable: boolean;
    refused: RowsProps['refused'];
    onAct: RowsProps['onAct'];
}) {
    const t = useT();
    const [license, setLicense] = useState('');
    const [busy, setBusy] = useState(false);
    const action = row.state === 'update' ? 'update' : 'install';
    const label =
        row.state === 'update' ? t('plugin.online.update', { version: row.version }) : t('admin.extension.install');
    const submit = (event: FormEvent) => {
        event.preventDefault();
        setBusy(true);
        const stop = router.on('finish', () => {
            setBusy(false);
            stop();
        });
        onAct(row, action, license.trim());
    };
    if (!installable) {
        return (
            <span className="text-xs text-gray-500 dark:text-gray-400" data-testid="plugin-manager-online-no-keys">
                {t('plugin.error.marketplace_no_keys')}
            </span>
        );
    }
    return (
        <form onSubmit={submit} className="flex flex-wrap items-end gap-2" noValidate>
            {licenseNeeded || refused?.license ? (
                <div className="w-48">
                    <TextField
                        label={t('plugin.license.label')}
                        name={`license-${row.key}`}
                        value={license}
                        error={refused?.license}
                        autoComplete="off"
                        testId="plugin-manager-online-license"
                        onChange={setLicense}
                    />
                </div>
            ) : null}
            <Button
                type="submit"
                busy={busy}
                disabled={licenseNeeded && license.trim() === ''}
                testId={`plugin-manager-online-${action}`}
            >
                <span aria-hidden="true">{label}</span>
                <span className="sr-only">{t('plugin.online.action_for', { action: label, name: row.name })}</span>
            </Button>
            {refused?.other ? (
                <p
                    className="w-full text-sm text-red-600 dark:text-red-400"
                    role="alert"
                    data-testid={`plugin-manager-online-refused-${row.key}`}
                >
                    {refused.other}
                </p>
            ) : null}
        </form>
    );
}

/** Pages of the catalog; every filter is kept. */
function Pager({ page, last, onPage }: { page: number; last: number; onPage: (page: number) => void }) {
    const t = useT();
    const numbers = pageNumbers(page, last);
    if (numbers.length === 0) {
        return null;
    }
    const step = (to: number, label: string, text: string, testId: string) => (
        <button type="button" className="px-2 py-1" aria-label={label} data-testid={testId} onClick={() => onPage(to)}>
            {text}
        </button>
    );
    return (
        <nav
            className="mt-4 flex flex-wrap items-center gap-1 text-sm"
            aria-label={t('plugin.online.pages')}
            data-testid="plugin-manager-online-pagination"
        >
            {page > 1 ? step(page - 1, t('plugin.online.previous'), '«', 'plugin-manager-online-previous') : null}
            {numbers.map((number, index) =>
                number === null ? (
                    <span key={`gap-${index}`}>…</span>
                ) : (
                    <button
                        key={number}
                        type="button"
                        className={`rounded px-2 py-1 ${number === page ? 'bg-brand-600 text-white' : ''}`}
                        aria-current={number === page ? 'page' : undefined}
                        disabled={number === page}
                        data-testid={`plugin-manager-online-page-${number}`}
                        onClick={() => onPage(number)}
                    >
                        {number}
                    </button>
                ),
            )}
            {page < last ? step(page + 1, t('plugin.online.next'), '»', 'plugin-manager-online-next') : null}
        </nav>
    );
}
