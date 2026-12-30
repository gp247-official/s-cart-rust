/**
 * Products list (`shop::catalog/Products`, US-SADM-001, US-SADM-product-list-find): search by sku, URL or name,
 * filter by category with a searchable select, open a product, add a single product / combo / group, duplicate and
 * delete. The server limits everything to the administrator's stores.
 *
 * AI-DLC: unit shop-admin · story US-SADM-product-list-find
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-001
 * @aidlc-story US-SADM-product-list-find
 * @aidlc-story US-SADM-product-duplicate
 * @aidlc-adr ADR-shop-admin-catalog-screen-composition
 */

import { router } from '@inertiajs/react';
import { useState, type ReactNode } from 'react';
import { Button, ButtonLink } from '@gp247-core/components/Button';
import { Badge } from '@gp247-core/components/Card';
import { ConfirmDialog } from '@gp247-core/components/ConfirmDialog';
import { type TableColumn } from '@gp247-core/components/DataTable';
import { Icon } from '@gp247-core/components/Icon';
import { ListPanel } from '@gp247-core/components/ListPanel';
import { SearchableSelect } from '@gp247-core/components/SearchableSelect';
import { Thumb } from '@gp247-core/components/Thumb';
import AdminLayout from '@gp247-core/layouts/AdminLayout';
import { useCan } from '@gp247-core/lib/can';
import { listQuery, onPage, searchFor, sortBy, type ListState, type PagedRows } from '@gp247-core/lib/list';
import { useLabels } from '../../catalog/labels';
import { parentOptions, type ParentChoice } from '../../catalog/tree';

/** A product of the list. */
type ProductRow = {
    id: string;
    sku: string;
    name: string;
    alias: string;
    image: string | null;
    kind: number;
    price: string;
    stock: string;
    sort: number;
    status: number;
};

type ProductsProps = {
    rows: PagedRows<ProductRow>;
    total?: number;
    list: ListState;
    columns: { key: string; label: string; sortable: boolean }[];
    searchHint: string;
    noResult: string;
    category: string | null;
    categories: ParentChoice[];
    labels: Record<string, string>;
};

const testId = (element: string) => `shop-admin-product-list-${element}`;

/** Query of the list in `state`, the category filter kept. */
export function productQuery(state: ListState, category: string | null): Record<string, string> {
    return category ? { ...listQuery(state), category } : listQuery(state);
}

/** Products list page. */
export default function ProductsPage({
    rows: page,
    total,
    list,
    columns,
    searchHint,
    noResult,
    category,
    categories,
    labels,
}: ProductsProps) {
    const t = useLabels(labels);
    // WHY: the total arrives as a deferred prop after the list renders (counting a large catalog is slow).
    const rows: PagedRows<ProductRow> = {
        ...page,
        total: total ?? null,
        last_page: total === undefined ? null : Math.max(1, Math.ceil(total / page.per_page)),
    };
    const url = window.location.pathname;
    const canWrite = useCan('POST', url);
    const [copying, setCopying] = useState<ProductRow | null>(null);
    const visit = (state: ListState, nextCategory: string | null = category) =>
        router.get(url, productQuery(state, nextCategory), {
            preserveScroll: true,
            preserveState: true,
            replace: true,
        });
    const nav = {
        search: (keyword: string) => visit(searchFor(list, keyword)),
        sort: (column: string) => visit(sortBy(list, column)),
        page: (page: number, lastPage: number) => visit(onPage(list, page, lastPage)),
        open: (id: number | string | null) => (id === null ? undefined : router.visit(`${url}/edit/${id}`)),
    };
    const kindLabel = (kind: number) =>
        t(kind === 1 ? 'product.kind_bundle' : kind === 2 ? 'product.kind_group' : 'product.kind_single');
    const shown = (row: ProductRow, key: string): ReactNode => {
        switch (key) {
            case 'name':
                return (
                    <span className="flex items-center gap-3">
                        <Thumb src={row.image} testId={testId('image')} />
                        <span className="min-w-0" data-testid={testId('edit')}>
                            {row.name || row.sku}
                            {row.kind === 0 ? null : (
                                <span className="block text-xs font-normal text-gray-500 dark:text-gray-400">
                                    {kindLabel(row.kind)}
                                </span>
                            )}
                        </span>
                    </span>
                );
            case 'status':
                return (
                    <Badge tone={row.status === 1 ? 'done' : 'idle'}>
                        {t(row.status === 1 ? 'admin.product.selling' : 'admin.product.hidden')}
                    </Badge>
                );
            case 'stock':
                return (
                    <span
                        className={Number(row.stock) > 0 ? undefined : 'font-semibold text-red-700 dark:text-red-300'}
                        data-testid={testId('stock')}
                    >
                        {Number(row.stock)}
                    </span>
                );
            default:
                return String(row[key as 'sku' | 'price' | 'sort'] ?? '');
        }
    };
    const column = (key: string, end = false): TableColumn<ProductRow>[] =>
        columns
            .filter((known) => known.key === key)
            .map((known) => ({ ...known, end, render: (row: ProductRow) => shown(row, key) }));
    // WHY in this order: the picture and name are what a shop knows its goods by; the address of the page stays searchable.
    const tableColumns: TableColumn<ProductRow>[] = [
        ...column('name'),
        ...column('sku'),
        ...column('price', true),
        { key: 'stock', label: t('product.stock'), end: true, render: (row) => shown(row, 'stock') },
        ...column('status'),
        ...column('sort', true),
        ...(canWrite
            ? [
                  {
                      key: 'actions',
                      label: '',
                      end: true,
                      render: (row: ProductRow) => (
                          <Button
                              variant="ghost"
                              size="sm"
                              onClick={() => setCopying(row)}
                              testId="admin-product-list-duplicate"
                          >
                              <Icon name="copy" className="size-4" />
                              {t('admin.product.duplicate')}
                          </Button>
                      ),
                  },
              ]
            : []),
    ];

    return (
        <AdminLayout
            titleKey="admin.menu_titles.product"
            actions={
                canWrite
                    ? [
                          ['build_create', 'admin.product.add_new_title_build', 'secondary'] as const,
                          ['group_create', 'admin.product.add_new_title_group', 'secondary'] as const,
                          ['create', 'admin.product.add_new_title', 'primary'] as const,
                      ].map(([path, label, variant]) => (
                          <ButtonLink
                              key={path}
                              variant={variant}
                              href={`${url}/${path}`}
                              testId={testId(`add-${path}`)}
                          >
                              {variant === 'primary' ? <Icon name="plus" className="size-4" /> : null}
                              {t(label)}
                          </ButtonLink>
                      ))
                    : null
            }
        >
            <ListPanel
                url={url}
                rows={rows}
                list={list}
                columns={tableColumns}
                rowKey={(row) => row.id}
                rowUrl={(row) => `${url}/edit/${row.id}`}
                searchHint={searchHint}
                noResult={noResult}
                editingId={null}
                nav={nav}
                filters={
                    <div className="max-w-sm">
                        <SearchableSelect
                            id="product-filter-category"
                            value={category ?? ''}
                            options={parentOptions(categories, null)}
                            emptyLabel={t('admin.catalog.all_categories')}
                            filterPlaceholder={t('admin.catalog.filter')}
                            onChange={(value) => visit({ ...list, page: 1 }, value === '' ? null : value)}
                            testId="admin-product-list-filter-category"
                        />
                    </div>
                }
                testId={testId}
            />
            <ConfirmDialog
                open={copying !== null}
                message={t('admin.product.duplicate_confirm')}
                confirmLabel={t('admin.product.duplicate')}
                cancelLabel={t('action.confirm_cancel')}
                busy={false}
                onConfirm={() =>
                    copying
                        ? router.post(`${url}/duplicate/${copying.id}`, {}, { onFinish: () => setCopying(null) })
                        : undefined
                }
                onCancel={() => setCopying(null)}
                testId={testId('duplicate-dialog')}
            />
        </AdminLayout>
    );
}
