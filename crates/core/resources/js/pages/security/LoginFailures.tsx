/**
 * "Login failures" (`core::security/LoginFailures`), for administrators only: the failed and blocked sign-ins of the last
 * days with their filters, and the groups of accounts to record. Rows leave by age alone, so there is no way to delete one.
 *
 * AI-DLC: unit admin-shell · story US-admin-shell-login-failure-list
 * @aidlc-unit admin-shell
 * @aidlc-story US-admin-shell-login-failure-list
 * @aidlc-adr ADR-admin-shell-operation-log-middleware
 */

import { router, useForm } from '@inertiajs/react';
import { useEffect, useState, type FormEvent } from 'react';
import { Button } from '../../components/Button';
import { Card, EmptyState } from '../../components/Card';
import { Pagination } from '../../components/DataTable';
import { FormField, Input, Select } from '../../components/fields';
import AdminLayout from '../../layouts/AdminLayout';
import { useT } from '../../lib/i18n';
import type { PagedRows } from '../../lib/list';
import { failureQuery, type FailureFilters } from '../../lib/operationLog';

type Failure = {
    id: number;
    created_at: string;
    audience: string;
    channel: string;
    identity: string | null;
    known: boolean;
    reason: string;
    ip: string | null;
    user_agent: string | null;
};

type Audience = { key: string; label: string; recorded: boolean };

type LoginFailuresProps = {
    rows: PagedRows<Failure>;
    filters: FailureFilters;
    audiences: Audience[];
    keepDays: number;
};

const testId = (element: string) => `admin-login-failures-${element}`;

/** The screen. */
export default function LoginFailuresPage({ rows, filters, audiences, keepDays }: LoginFailuresProps) {
    const t = useT();
    const url = window.location.pathname;
    const visit = (next: FailureFilters, page = 1) =>
        router.get(url, failureQuery(next, page), { preserveScroll: true, preserveState: true, replace: true });
    const groupName = (key: string) => audiences.find((audience) => audience.key === key)?.label ?? key;
    const headings = ['time', 'group', 'channel', 'identity', 'reason', 'ip', 'user_agent'];

    return (
        <AdminLayout titleKey="admin.login_failures.title">
            <div className="space-y-6" data-testid={testId('page')}>
                <RecordedGroups audiences={audiences} url={url} />
                <Card
                    title={t('admin.login_failures.title')}
                    hint={t('admin.login_failures.subtitle', { days: String(keepDays) })}
                    testId={testId('list')}
                >
                    <Filters filters={filters} audiences={audiences} onApply={visit} />
                    {rows.data.length === 0 ? (
                        <EmptyState message={t('admin.login_failures.empty')} testId={testId('empty')} />
                    ) : (
                        <div className="mt-4 overflow-x-auto">
                            <table className="stack-table" data-testid={testId('table')}>
                                <thead>
                                    <tr>
                                        {headings.map((heading) => (
                                            <th key={heading} scope="col" className="font-semibold">
                                                {t(`admin.login_failures.${heading}`)}
                                                {heading === 'time' ? ' (UTC)' : null}
                                            </th>
                                        ))}
                                    </tr>
                                </thead>
                                <tbody>
                                    {rows.data.map((row) => (
                                        <tr key={row.id} data-testid={testId('row')}>
                                            <td>{row.created_at}</td>
                                            <td data-label={t(`admin.login_failures.${headings[1]}`)}>
                                                {groupName(row.audience)}
                                            </td>
                                            <td data-label={t(`admin.login_failures.${headings[2]}`)}>{row.channel}</td>
                                            <td
                                                data-label={t(`admin.login_failures.${headings[3]}`)}
                                                className="min-w-48 break-all"
                                            >
                                                {row.identity ?? '—'}
                                                {row.known ? (
                                                    <span
                                                        className="ml-2 inline-block rounded bg-amber-100 dark:bg-amber-900 px-1.5 py-0.5 text-xs whitespace-nowrap text-amber-800 dark:text-amber-200"
                                                        data-testid={testId('known')}
                                                    >
                                                        {t('admin.login_failures.account_exists')}
                                                    </span>
                                                ) : null}
                                            </td>
                                            <td data-label={t(`admin.login_failures.${headings[4]}`)}>
                                                {t(`admin.login_failures.reason_${row.reason}`)}
                                            </td>
                                            <td data-label={t(`admin.login_failures.${headings[5]}`)}>
                                                {row.ip ?? '—'}
                                            </td>
                                            <td
                                                data-label={t(`admin.login_failures.${headings[6]}`)}
                                                className="max-w-xs truncate"
                                                title={row.user_agent ?? ''}
                                            >
                                                {row.user_agent ?? '—'}
                                            </td>
                                        </tr>
                                    ))}
                                </tbody>
                            </table>
                        </div>
                    )}
                    <Pagination
                        page={rows}
                        perPageLabel={t('admin.per_page')}
                        onPage={(page) => visit(filters, page)}
                        testId={testId('pager')}
                    />
                </Card>
            </div>
        </AdminLayout>
    );
}

type FiltersProps = { filters: FailureFilters; audiences: Audience[]; onApply: (filters: FailureFilters) => void };

/** Filters of the list, applied together. */
function Filters({ filters, audiences, onApply }: FiltersProps) {
    const t = useT();
    const [draft, setDraft] = useState(filters);
    const { audience, ip, identity, from, to } = filters;
    // WHY not a new form for every answer: the button just pressed would lose the keyboard focus.
    useEffect(() => setDraft({ audience, ip, identity, from, to }), [audience, ip, identity, from, to]);
    const submit = (event: FormEvent) => {
        event.preventDefault();
        onApply(draft);
    };
    const field = (name: 'ip' | 'identity' | 'from' | 'to', type = 'text') => (
        <FormField id={testId(name)} label={t(`admin.login_failures.${name}`)} testId={testId(`filter-${name}-field`)}>
            <Input
                id={testId(name)}
                type={type}
                value={draft[name] ?? ''}
                maxLength={191}
                onChange={(value) => setDraft({ ...draft, [name]: value || null })}
                testId={testId(`filter-${name}`)}
            />
        </FormField>
    );
    return (
        <form onSubmit={submit} className="grid items-end gap-3 sm:grid-cols-2 xl:grid-cols-6">
            <FormField
                id={testId('audience')}
                label={t('admin.login_failures.group')}
                testId={testId('filter-audience-field')}
            >
                <Select
                    id={testId('audience')}
                    value={draft.audience ?? ''}
                    options={[
                        { value: '', label: t('admin.login_failures.all_groups') },
                        ...audiences.map(({ key, label }) => ({ value: key, label })),
                    ]}
                    onChange={(value) => setDraft({ ...draft, audience: value || null })}
                    testId={testId('filter-audience')}
                />
            </FormField>
            {field('ip')}
            {field('identity')}
            {field('from', 'date')}
            {field('to', 'date')}
            <Button type="submit" variant="secondary" testId={testId('filter-apply')}>
                {t('action.filter')}
            </Button>
        </form>
    );
}

/** Groups of accounts whose failed sign-ins are recorded. */
function RecordedGroups({ audiences, url }: { audiences: Audience[]; url: string }) {
    const t = useT();
    const form = useForm({ audiences: audiences.filter(({ recorded }) => recorded).map(({ key }) => key) });
    const toggle = (key: string) =>
        form.setData((data) => ({
            audiences: data.audiences.includes(key)
                ? data.audiences.filter((chosen) => chosen !== key)
                : [...data.audiences, key],
        }));
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(url, { preserveScroll: true });
    };
    return (
        <Card testId={testId('settings')}>
            <form onSubmit={submit} className="flex flex-wrap items-center gap-x-6 gap-y-3">
                <fieldset className="flex flex-wrap items-center gap-x-6 gap-y-2">
                    <legend className="mb-2 text-sm font-medium text-gray-700 dark:text-gray-200">
                        {t('admin.login_failures.audiences')}
                    </legend>
                    {audiences.map(({ key, label }) => (
                        <label key={key} className="flex items-center gap-2 text-sm">
                            <input
                                type="checkbox"
                                checked={form.data.audiences.includes(key)}
                                onChange={() => toggle(key)}
                                data-testid={testId(`record-${key}`)}
                            />
                            {label}
                        </label>
                    ))}
                </fieldset>
                <Button type="submit" busy={form.processing} testId={testId('save')}>
                    {t('admin.login_failures.save')}
                </Button>
                {form.errors.audiences ? (
                    <p
                        role="alert"
                        className="w-full text-sm text-red-600 dark:text-red-400"
                        data-testid={testId('error')}
                    >
                        {form.errors.audiences}
                    </p>
                ) : null}
            </form>
        </Card>
    );
}
