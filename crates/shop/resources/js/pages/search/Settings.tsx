/**
 * Product search index screen (root administrator): state of the index, last build, products indexed, and a
 * rebuild button; while a rebuild runs the state is reloaded every few seconds.
 *
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-product-search-settings
 * @aidlc-adr ADR-shop-admin-product-list-search-and-deferred-count
 */
import { router } from '@inertiajs/react';
import { useEffect } from 'react';
import { Button } from '@gp247-core/components/Button';
import { Card } from '@gp247-core/components/Card';
import AdminLayout from '@gp247-core/layouts/AdminLayout';

type SettingsProps = {
    state: 'empty' | 'building' | 'ready';
    rebuilding: boolean;
    builtAt: string;
    /** How far a running rebuild is, in per cent; `null` when none runs. */
    percent: number | null;
    /** Products searches show as they are, of all that can be found, and the ones that wait. */
    indexed: number;
    products: number;
    waiting: number;
    rebuildUrl: string;
    labels: Record<string, string>;
};

/** Seconds between two reloads of the state while a rebuild runs. */
const POLL_SECONDS = 3;

/** The search index screen. */
export default function SearchSettingsPage({
    state,
    rebuilding,
    builtAt,
    percent,
    indexed,
    products,
    waiting,
    rebuildUrl,
    labels,
}: SettingsProps) {
    const t = (key: string) => labels[key] ?? key;

    useEffect(() => {
        if (!rebuilding) {
            return undefined;
        }
        const timer = window.setInterval(
            () =>
                router.reload({
                    only: ['state', 'rebuilding', 'percent', 'builtAt', 'indexed', 'products', 'waiting'],
                }),
            POLL_SECONDS * 1000,
        );
        return () => window.clearInterval(timer);
    }, [rebuilding]);

    return (
        <AdminLayout titleKey="admin.search_index.title">
            <Card title={t('admin.search_index.title')}>
                {state === 'empty' ? (
                    <p
                        className="mb-4 rounded bg-amber-50 dark:bg-amber-950 p-3 text-sm text-amber-900 dark:text-amber-100"
                        role="alert"
                        data-testid="shop-config-search-warning"
                    >
                        {t('admin.search_index.empty_warning')}
                    </p>
                ) : null}
                <dl className="grid grid-cols-2 gap-2 text-sm">
                    <dt>{t('admin.search_index.state')}</dt>
                    <dd data-testid="shop-config-search-state">
                        {t(`admin.search_index.state_${state}`)}
                        {rebuilding && state === 'ready' ? ` · ${t('admin.search_index.rebuilding')}` : ''}
                    </dd>
                    <dt>{t('admin.search_index.built_at')}</dt>
                    <dd>{builtAt || '—'}</dd>
                    {percent === null ? null : (
                        <>
                            <dt>{t('admin.search_index.progress')}</dt>
                            <dd className="flex items-center gap-2" data-testid="shop-config-search-progress">
                                <progress
                                    max={100}
                                    value={percent}
                                    aria-label={t('admin.search_index.progress')}
                                    className="w-32"
                                />
                                {percent}%
                            </dd>
                        </>
                    )}
                    <dt>{t('admin.search_index.indexed')}</dt>
                    <dd data-testid="shop-config-search-indexed">
                        {indexed} / {products}
                    </dd>
                    {state === 'ready' && waiting > 0 ? (
                        <>
                            <dt>{t('admin.search_index.waiting')}</dt>
                            <dd data-testid="shop-config-search-waiting">
                                {waiting}
                                <p className="text-xs text-gray-600 dark:text-gray-400">
                                    {t('admin.search_index.waiting_hint')}
                                </p>
                            </dd>
                        </>
                    ) : null}
                </dl>
                <div className="mt-4">
                    <Button
                        disabled={rebuilding}
                        onClick={() => router.post(rebuildUrl, {}, { preserveScroll: true })}
                        testId="shop-config-search-rebuild"
                    >
                        {t('admin.search_index.rebuild')}
                    </Button>
                </div>
            </Card>
        </AdminLayout>
    );
}
