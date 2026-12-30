/**
 * "Redirect 301" screen (`front::seo/Redirects`): the store's redirects with search and pages, the form adding or
 * changing a manual one (optionally prefilled from the 404 log), deletion, and the switch of automatic redirects
 * written when an alias changes.
 *
 * AI-DLC: unit seo · story US-SEO-006
 * @aidlc-unit seo
 * @aidlc-story US-SEO-006
 * @aidlc-story US-SEO-alias-auto-redirect
 * @aidlc-adr ADR-seo-redirect-and-not-found
 */

import { router, useForm } from '@inertiajs/react';
import { useState, type FormEvent } from 'react';
import { Button } from '@gp247-core/components/Button';
import { Card, EmptyState } from '@gp247-core/components/Card';
import { ConfirmDialog } from '@gp247-core/components/ConfirmDialog';
import { SearchBox } from '@gp247-core/components/DataTable';
import { FormField, Input, Select, Toggle } from '@gp247-core/components/fields';
import AdminLayout from '@gp247-core/layouts/AdminLayout';
import { useT } from '@gp247-core/lib/i18n';
import { Pager, listUrl } from '../../components/seoList';

type RedirectRow = {
    id: number;
    from: string;
    to: string;
    code: number;
    status: number;
    source: string;
    source_label: string;
};

type RedirectsProps = {
    rows: RedirectRow[];
    total: number;
    page: number;
    perPage: number;
    search: string;
    editing: RedirectRow | null;
    editMissing: boolean;
    prefillFrom: string | null;
    autoRedirect: boolean;
    limits: { path: number };
};

type RedirectForm = { from: string; to: string; code: number; status: boolean };

const CODES = [
    { value: '301', label: '301' },
    { value: '302', label: '302' },
];

/** The screen; opening another redirect (or leaving the edit) starts the form afresh. */
export default function SeoRedirectsPage(props: RedirectsProps) {
    return <RedirectsScreen key={`${props.editing?.id ?? 'new'}:${props.prefillFrom ?? ''}`} {...props} />;
}

/** The list and the form of one redirect. */
function RedirectsScreen(props: RedirectsProps) {
    const { rows, total, page, perPage, search, editing, editMissing, prefillFrom, autoRedirect, limits } = props;
    const t = useT();
    const base = window.location.pathname;
    const form = useForm<RedirectForm>({
        from: editing?.from ?? prefillFrom ?? '',
        to: editing?.to ?? '',
        code: editing?.code ?? 301,
        status: editing ? editing.status === 1 : true,
    });
    const errors = form.errors as Partial<Record<string, string>>;
    const [deleting, setDeleting] = useState<RedirectRow | null>(null);
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(editing ? `${base}/${editing.id}` : base, {
            preserveScroll: true,
            onSuccess: () => form.reset(),
        });
    };
    const go = (state: { q?: string; page?: number; edit?: number | null }) =>
        router.get(listUrl(base, { q: state.q ?? search, page: state.page ?? page, edit: state.edit ?? null }));
    return (
        <AdminLayout titleKey="admin.menu_titles.seo_redirect_settings">
            <div className="grid grid-cols-1 gap-6 xl:grid-cols-3">
                <div className="space-y-4 xl:col-span-2">
                    <Card
                        title={t('admin.menu_titles.seo_redirect_settings')}
                        actions={
                            <label className="flex items-center gap-2 text-sm text-gray-800 dark:text-gray-200">
                                <Toggle
                                    id="seo-redirect-auto"
                                    checked={autoRedirect}
                                    label={t('admin.seo_redirect.auto_switch')}
                                    onChange={(next) =>
                                        router.post(`${base}/auto`, { enabled: next }, { preserveScroll: true })
                                    }
                                    testId="seo-redirect-auto-switch"
                                />
                                {t('admin.seo_redirect.auto_switch')}
                            </label>
                        }
                        testId="seo-redirect-list"
                    >
                        <SearchBox
                            value={search}
                            placeholder={t('action.search')}
                            hint={t('admin.seo_redirect.search_hint')}
                            searchLabel={t('action.search')}
                            clearLabel={t('admin.search.clear')}
                            onSearch={(keyword) => go({ q: keyword, page: 1 })}
                            testId="seo-redirect-search"
                        />
                        {rows.length === 0 ? (
                            <EmptyState message={t('admin.seo_redirect.empty')} testId="seo-redirect-empty" />
                        ) : (
                            <div className="-mx-4 overflow-x-auto">
                                <table className="stack-table">
                                    <thead>
                                        <tr>
                                            <th scope="col">{t('admin.seo_redirect.from')}</th>
                                            <th scope="col">{t('admin.seo_redirect.to')}</th>
                                            <th scope="col">{t('admin.seo_redirect.code')}</th>
                                            <th scope="col">{t('admin.seo_redirect.source')}</th>
                                            <th scope="col" />
                                        </tr>
                                    </thead>
                                    <tbody>
                                        {rows.map((row) => (
                                            <tr key={row.id} data-testid="seo-redirect-row">
                                                <td className="max-w-xs truncate">{row.from}</td>
                                                <td
                                                    className="max-w-xs truncate"
                                                    data-label={t('admin.seo_redirect.to')}
                                                >
                                                    {row.to}
                                                </td>
                                                <td data-label={t('admin.seo_redirect.code')}>
                                                    {row.code}
                                                    {row.status === 1 ? '' : ` · ${t('admin.off')}`}
                                                </td>
                                                <td
                                                    data-testid="seo-redirect-source-badge"
                                                    data-label={t('admin.seo_redirect.source')}
                                                >
                                                    {row.source_label ? t(row.source_label) : ''}
                                                </td>
                                                <td className="end space-x-2">
                                                    <Button
                                                        variant="ghost"
                                                        onClick={() => go({ edit: row.id })}
                                                        testId={`seo-redirect-edit-${row.id}`}
                                                    >
                                                        {t('action.edit')}
                                                    </Button>
                                                    <Button
                                                        variant="ghost"
                                                        onClick={() => setDeleting(row)}
                                                        testId={`seo-redirect-delete-${row.id}`}
                                                    >
                                                        {t('action.delete')}
                                                    </Button>
                                                </td>
                                            </tr>
                                        ))}
                                    </tbody>
                                </table>
                            </div>
                        )}
                        <Pager
                            page={page}
                            perPage={perPage}
                            total={total}
                            onPage={(next) => go({ page: next })}
                            testId="seo-redirect-pager"
                        />
                    </Card>
                </div>
                <Card
                    title={t(editing ? 'action.edit' : 'admin.seo_redirect.add_new')}
                    actions={
                        editing ? (
                            <Button variant="ghost" onClick={() => go({ edit: null })} testId="seo-redirect-new">
                                {t('action.add')}
                            </Button>
                        ) : null
                    }
                    testId="seo-redirect-form"
                >
                    {editMissing ? (
                        <p
                            role="alert"
                            data-testid="seo-redirect-missing"
                            className="mb-3 text-sm text-red-700 dark:text-red-300"
                        >
                            {t('admin.list.record_missing')}
                        </p>
                    ) : null}
                    {form.data.from.trim() === '/' ? (
                        <p
                            role="alert"
                            data-testid="seo-redirect-homepage-warning"
                            className="mb-3 rounded bg-amber-50 p-3 text-sm text-amber-900 dark:bg-amber-900/30 dark:text-amber-100"
                        >
                            {t('admin.seo_redirect.homepage_warning')}
                        </p>
                    ) : null}
                    <form onSubmit={submit} noValidate className="space-y-4">
                        <FormField
                            id="seo-redirect-from"
                            label={t('admin.seo_redirect.from')}
                            hint={t('admin.seo_redirect.from_help')}
                            error={errors.from}
                            testId="seo-redirect-from"
                        >
                            <Input
                                id="seo-redirect-from"
                                value={form.data.from}
                                maxLength={limits.path}
                                placeholder="/old-address"
                                invalid={Boolean(errors.from)}
                                onChange={(next) => form.setData('from', next)}
                                testId="seo-redirect-from"
                            />
                        </FormField>
                        <FormField
                            id="seo-redirect-to"
                            label={t('admin.seo_redirect.to')}
                            hint={t('admin.seo_redirect.to_help')}
                            error={errors.to}
                            testId="seo-redirect-to"
                        >
                            <Input
                                id="seo-redirect-to"
                                value={form.data.to}
                                maxLength={limits.path}
                                placeholder="/new-address"
                                invalid={Boolean(errors.to)}
                                onChange={(next) => form.setData('to', next)}
                                testId="seo-redirect-to"
                            />
                        </FormField>
                        <FormField
                            id="seo-redirect-code"
                            label={t('admin.seo_redirect.code')}
                            error={errors.code}
                            testId="seo-redirect-code"
                        >
                            <Select
                                id="seo-redirect-code"
                                value={String(form.data.code)}
                                options={CODES}
                                invalid={Boolean(errors.code)}
                                onChange={(next) => form.setData('code', Number(next))}
                                testId="seo-redirect-code"
                            />
                        </FormField>
                        <label className="flex items-center gap-2 text-sm text-gray-800 dark:text-gray-200">
                            <Toggle
                                id="seo-redirect-status"
                                checked={form.data.status}
                                label={t('admin.seo_redirect.active')}
                                onChange={(next) => form.setData('status', next)}
                                testId="seo-redirect-status"
                            />
                            {t('admin.seo_redirect.active')}
                        </label>
                        <div className="flex justify-end">
                            <Button type="submit" busy={form.processing} testId="seo-redirect-save">
                                {t('action.save')}
                            </Button>
                        </div>
                    </form>
                </Card>
            </div>
            <ConfirmDialog
                open={deleting !== null}
                message={t('action.delete_confirm')}
                confirmLabel={t('action.confirm_yes')}
                cancelLabel={t('action.confirm_cancel')}
                testId="seo-redirect-delete-confirm"
                onCancel={() => setDeleting(null)}
                onConfirm={() =>
                    router.post(
                        `${base}/delete`,
                        { id: deleting?.id },
                        { preserveScroll: true, onFinish: () => setDeleting(null) },
                    )
                }
            />
        </AdminLayout>
    );
}
