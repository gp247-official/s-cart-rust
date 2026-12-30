/**
 * "404 log" screen (`front::seo/NotFoundLog`): addresses visitors asked for and did not find, most asked first (or
 * most recent first), with a button that opens the redirect form prefilled with the address, deletion of one row
 * or all, and the switch of the log.
 *
 * AI-DLC: unit seo · story US-SEO-not-found-log
 * @aidlc-unit seo
 * @aidlc-story US-SEO-not-found-log
 * @aidlc-adr ADR-seo-redirect-and-not-found
 */

import { router } from '@inertiajs/react';
import { useState } from 'react';
import { Button } from '@gp247-core/components/Button';
import { Card, EmptyState } from '@gp247-core/components/Card';
import { ConfirmDialog } from '@gp247-core/components/ConfirmDialog';
import { SearchBox } from '@gp247-core/components/DataTable';
import { Toggle } from '@gp247-core/components/fields';
import AdminLayout from '@gp247-core/layouts/AdminLayout';
import { useT } from '@gp247-core/lib/i18n';
import { Pager, listUrl } from '../../components/seoList';

type LoggedPath = {
    id: number;
    path: string;
    hits: number;
    referer: string | null;
    first_seen: string | null;
    last_seen: string | null;
};

type NotFoundProps = {
    rows: LoggedPath[];
    total: number;
    page: number;
    perPage: number;
    search: string;
    sort: 'hits' | 'last';
    enabled: boolean;
    redirectUrl: string;
};

/** The screen. */
export default function SeoNotFoundLogPage(props: NotFoundProps) {
    const { rows, total, page, perPage, search, sort, enabled, redirectUrl } = props;
    const t = useT();
    const base = window.location.pathname;
    // `null`: nothing asked; `'all'`: every row; a number: that row.
    const [deleting, setDeleting] = useState<number | 'all' | null>(null);
    const go = (state: { q?: string; page?: number; sort?: string }) =>
        router.get(
            listUrl(base, {
                q: state.q ?? search,
                page: state.page ?? page,
                sort: (state.sort ?? sort) === 'last' ? 'last' : null,
            }),
        );
    return (
        <AdminLayout titleKey="admin.menu_titles.seo_not_found">
            <Card
                title={t('admin.menu_titles.seo_not_found')}
                hint={t('admin.seo_not_found.help')}
                actions={
                    <div className="flex items-center gap-3">
                        <label className="flex items-center gap-2 text-sm text-gray-800 dark:text-gray-200">
                            <Toggle
                                id="seo-not-found-switch"
                                checked={enabled}
                                label={t('admin.seo_not_found.switch')}
                                onChange={(next) =>
                                    router.post(`${base}/switch`, { enabled: next }, { preserveScroll: true })
                                }
                                testId="seo-not-found-switch"
                            />
                            {t('admin.seo_not_found.switch')}
                        </label>
                        {rows.length > 0 ? (
                            <Button variant="danger" onClick={() => setDeleting('all')} testId="seo-not-found-clear">
                                {t('admin.seo_not_found.clear_all')}
                            </Button>
                        ) : null}
                    </div>
                }
                testId="seo-not-found-list"
            >
                <div className="flex flex-wrap items-end justify-between gap-3">
                    <SearchBox
                        value={search}
                        placeholder={t('action.search')}
                        hint={t('admin.seo_not_found.search_hint')}
                        searchLabel={t('action.search')}
                        clearLabel={t('admin.search.clear')}
                        onSearch={(keyword) => go({ q: keyword, page: 1 })}
                        testId="seo-not-found-search"
                    />
                    <Button
                        variant="secondary"
                        onClick={() => go({ sort: sort === 'last' ? 'hits' : 'last', page: 1 })}
                        testId="seo-not-found-sort"
                    >
                        {t(sort === 'last' ? 'admin.seo_not_found.sort_hits' : 'admin.seo_not_found.sort_last')}
                    </Button>
                </div>
                {rows.length === 0 ? (
                    <EmptyState message={t('admin.seo_not_found.empty')} testId="seo-not-found-empty" />
                ) : (
                    <div className="-mx-4 overflow-x-auto">
                        <table className="stack-table">
                            <thead>
                                <tr>
                                    <th scope="col">{t('admin.seo_not_found.path')}</th>
                                    <th scope="col">{t('admin.seo_not_found.hits')}</th>
                                    <th scope="col">{t('admin.seo_not_found.last_seen')}</th>
                                    <th scope="col">{t('admin.seo_not_found.referer')}</th>
                                    <th scope="col" />
                                </tr>
                            </thead>
                            <tbody>
                                {rows.map((row) => (
                                    <tr key={row.id} data-testid="seo-not-found-list-row">
                                        <td className="max-w-xs truncate">{row.path}</td>
                                        <td data-label={t('admin.seo_not_found.hits')}>{row.hits}</td>
                                        <td data-label={t('admin.seo_not_found.last_seen')}>{row.last_seen ?? ''}</td>
                                        <td className="max-w-xs truncate" data-label={t('admin.seo_not_found.referer')}>
                                            {row.referer ?? ''}
                                        </td>
                                        <td className="end space-x-2">
                                            <Button
                                                variant="ghost"
                                                onClick={() => router.get(listUrl(redirectUrl, { from: row.path }))}
                                                testId="seo-not-found-create-redirect"
                                            >
                                                {t('admin.seo_not_found.create_redirect')}
                                            </Button>
                                            <Button
                                                variant="ghost"
                                                onClick={() => setDeleting(row.id)}
                                                testId="seo-not-found-delete"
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
                    testId="seo-not-found-pager"
                />
            </Card>
            <ConfirmDialog
                open={deleting !== null}
                message={t(deleting === 'all' ? 'admin.seo_not_found.clear_confirm' : 'action.delete_confirm')}
                confirmLabel={t('action.confirm_yes')}
                cancelLabel={t('action.confirm_cancel')}
                testId="seo-not-found-delete-confirm"
                onCancel={() => setDeleting(null)}
                onConfirm={() =>
                    router.post(`${base}/delete`, deleting === 'all' ? { all: true } : { id: deleting }, {
                        preserveScroll: true,
                        onFinish: () => setDeleting(null),
                    })
                }
            />
        </AdminLayout>
    );
}
