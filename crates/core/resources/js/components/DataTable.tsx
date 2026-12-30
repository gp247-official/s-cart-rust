/**
 * List components of the admin kit (ADR-admin-shell-react-component-kit): a table with sortable headings, row
 * selection and an open row; the pager; and the search box that says which columns it searches.
 *
 * AI-DLC: unit admin-shell · story US-UI-002
 * @aidlc-unit admin-shell
 * @aidlc-story US-UI-002
 * @aidlc-story US-LW-002
 * @aidlc-story US-LW-003
 * @aidlc-story US-admin-shell-list-search-trim
 * @aidlc-story US-admin-shell-list-search-scope-hint
 * @aidlc-adr ADR-admin-shell-react-component-kit
 */

import { Link } from '@inertiajs/react';
import { useEffect, useState, type FormEvent, type ReactNode } from 'react';
import type { PagedRows, SortDir } from '../lib/list';
import { plainLabel, useT } from '../lib/i18n';
import { Button } from './Button';
import { CONTROL } from './fields';
import { Icon } from './Icon';

/** Id of a table row: a number, or a text id such as `AU…`. */
export type RowKey = number | string;

/** A column of a table. */
export type TableColumn<T> = {
    key: string;
    label: string;
    sortable?: boolean;
    /** A figure, set against the right edge. */
    end?: boolean;
    render: (row: T) => ReactNode;
};

type DataTableProps<T> = {
    columns: TableColumn<T>[];
    rows: T[];
    rowKey: (row: T) => RowKey;
    sort: string;
    dir: SortDir;
    onSort: (column: string) => void;
    selected: RowKey[];
    onSelect: (ids: RowKey[]) => void;
    activeKey?: RowKey | null;
    onOpen?: (row: T) => void;
    /** Address of the screen of a row, when the row opens one of its own instead of a form beside the table. */
    rowUrl?: (row: T) => string;
    selectLabel: string;
    testId: string;
};

/** A table of rows with selectable rows and sortable headings. */
export function DataTable<T>({
    columns: declared,
    rows,
    rowKey,
    sort,
    dir,
    onSort,
    selected,
    onSelect,
    activeKey,
    onOpen,
    rowUrl,
    selectLabel,
    testId,
}: DataTableProps<T>) {
    const t = useT();
    // WHY pictures second: the name of a row is what leads to it, and a picture may be missing.
    const columns = [
        ...declared.filter((column) => column.key !== 'image').slice(0, 1),
        ...declared.filter((column) => column.key === 'image'),
        ...declared.filter((column) => column.key !== 'image').slice(1),
    ].map((column) => ({ ...column, label: plainLabel(column.label) }));
    const ids = rows.map(rowKey);
    const allSelected = ids.length > 0 && ids.every((id) => selected.includes(id));
    const toggle = (id: RowKey) =>
        onSelect(selected.includes(id) ? selected.filter((value) => value !== id) : [...selected, id]);
    return (
        <div className="overflow-x-auto">
            <div className="flex items-center gap-2 px-4 pb-3 md:hidden">
                <PhoneSort columns={columns} sort={sort} dir={dir} onSort={onSort} testId={testId} />
                <input
                    type="checkbox"
                    aria-label={t('admin.select_all')}
                    className="ml-auto"
                    checked={allSelected}
                    onChange={() => onSelect(allSelected ? [] : ids)}
                    data-testid={`${testId}-phone-select-all`}
                />
            </div>
            <table className="stack-table" data-testid={testId}>
                <thead>
                    <tr>
                        <th scope="col" className="w-10">
                            <input
                                type="checkbox"
                                aria-label={selectLabel}
                                checked={allSelected}
                                onChange={() => onSelect(allSelected ? [] : ids)}
                                data-testid={`${testId}-select-all`}
                            />
                        </th>
                        {columns.map((column) => (
                            <th
                                key={column.key}
                                scope="col"
                                aria-sort={
                                    sort === column.key ? (dir === 'asc' ? 'ascending' : 'descending') : undefined
                                }
                                className={column.end ? 'end' : undefined}
                            >
                                {column.sortable ? (
                                    <button
                                        type="button"
                                        onClick={() => onSort(column.key)}
                                        data-testid={`${testId}-sort-${column.key}`}
                                        className="inline-flex min-h-6 items-center gap-1 hover:text-gray-900 dark:hover:text-white"
                                    >
                                        {column.label}
                                        <span aria-hidden="true">
                                            {sort === column.key ? (dir === 'asc' ? '▲' : '▼') : '↕'}
                                        </span>
                                    </button>
                                ) : (
                                    column.label
                                )}
                            </th>
                        ))}
                    </tr>
                </thead>
                <tbody>
                    {rows.map((row) => {
                        const id = rowKey(row);
                        return (
                            <tr
                                key={id}
                                data-testid={`${testId}-row`}
                                aria-selected={activeKey === id || undefined}
                                className={
                                    activeKey === id
                                        ? 'bg-brand-50 dark:bg-brand-950'
                                        : 'hover:bg-gray-50 dark:hover:bg-gray-700/40'
                                }
                            >
                                <td className="max-md:absolute max-md:top-3 max-md:right-4 max-md:z-1">
                                    <input
                                        type="checkbox"
                                        aria-label={selectLabel}
                                        checked={selected.includes(id)}
                                        onChange={() => toggle(id)}
                                        data-testid={`${testId}-select`}
                                    />
                                </td>
                                {columns.map((column, index) => (
                                    <td
                                        key={column.key}
                                        className={`${column.end ? 'end' : ''} ${index === 0 ? 'max-md:pr-8 max-md:text-base' : 'md:max-w-xs'}`}
                                        data-label={index === 0 ? undefined : column.label || undefined}
                                    >
                                        {index === 0 && rowUrl ? (
                                            <Link
                                                href={rowUrl(row)}
                                                data-testid={`${testId}-open`}
                                                className="inline-block min-h-6 font-semibold hover:underline"
                                            >
                                                {column.render(row)}
                                            </Link>
                                        ) : index === 0 && onOpen ? (
                                            <button
                                                type="button"
                                                onClick={() => onOpen(row)}
                                                data-testid={`${testId}-open`}
                                                className="min-h-6 text-left font-semibold hover:underline"
                                            >
                                                {column.render(row)}
                                            </button>
                                        ) : (
                                            column.render(row)
                                        )}
                                    </td>
                                ))}
                            </tr>
                        );
                    })}
                </tbody>
            </table>
        </div>
    );
}

type PhoneSortProps<T> = Pick<DataTableProps<T>, 'columns' | 'sort' | 'dir' | 'onSort' | 'testId'>;

/** Order of the rows on a phone, where the headings of the table do not show. */
function PhoneSort<T>({ columns, sort, dir, onSort, testId }: PhoneSortProps<T>) {
    const t = useT();
    const sortable = columns.filter((column) => column.sortable);
    if (sortable.length === 0) {
        return null;
    }
    // WHY: a list may start in an order that is no column of it, which has no other direction to turn to.
    const chosen = sortable.some((column) => column.key === sort);
    return (
        <>
            <select
                className={CONTROL}
                aria-label={t('action.sort')}
                value={sort}
                onChange={(event) => onSort(event.target.value)}
                data-testid={`${testId}-phone-sort`}
            >
                {chosen ? null : <option value={sort}>{t('action.sort')}</option>}
                {sortable.map((column) => (
                    <option key={column.key} value={column.key}>
                        {column.label}
                    </option>
                ))}
            </select>
            <Button
                variant="secondary"
                disabled={!chosen}
                onClick={() => onSort(sort)}
                aria-label={t(dir === 'asc' ? 'admin.sort_ascending' : 'admin.sort_descending')}
                testId={`${testId}-phone-direction`}
            >
                <span aria-hidden="true">{dir === 'asc' ? '▲' : '▼'}</span>
            </Button>
        </>
    );
}

type PaginationProps = {
    page: PagedRows<unknown>;
    perPageLabel: string;
    onPage: (page: number) => void;
    testId: string;
};

/** Previous / next pager with the range shown. */
export function Pagination({ page, perPageLabel, onPage, testId }: PaginationProps) {
    const t = useT();
    if (page.total === 0) {
        return null;
    }
    return (
        <nav
            className="flex flex-wrap items-center justify-between gap-3 border-t border-gray-200 px-4 py-3 text-sm dark:border-gray-700"
            aria-label={t('admin.pagination')}
            data-testid={testId}
        >
            <span className="text-gray-600 dark:text-gray-300" data-testid={`${testId}-range`}>
                {page.from}–{page.to} / {page.total ?? t('admin.counting')} · {page.per_page} {perPageLabel}
            </span>
            <div className="flex gap-2">
                <Button
                    variant="secondary"
                    size="sm"
                    disabled={page.current_page <= 1}
                    onClick={() => onPage(page.current_page - 1)}
                    testId={`${testId}-previous`}
                    aria-label={t('admin.previous_page')}
                >
                    <Icon name="chevron-left" className="size-4" />
                </Button>
                <span className="self-center" data-testid={`${testId}-current`}>
                    {page.current_page} / {page.last_page ?? '…'}
                </span>
                <Button
                    variant="secondary"
                    size="sm"
                    disabled={page.last_page === null ? !page.next_page_url : page.current_page >= page.last_page}
                    onClick={() => onPage(page.current_page + 1)}
                    testId={`${testId}-next`}
                    aria-label={t('admin.next_page')}
                >
                    <Icon name="chevron-right" className="size-4" />
                </Button>
            </div>
        </nav>
    );
}

type SearchBoxProps = {
    value: string;
    placeholder: string;
    hint: string;
    searchLabel: string;
    clearLabel: string;
    onSearch: (keyword: string) => void;
    testId: string;
};

/** Keyword box searching on submit, with a clear button and the columns it searches underneath. */
export function SearchBox({ value, placeholder, hint, searchLabel, clearLabel, onSearch, testId }: SearchBoxProps) {
    const [keyword, setKeyword] = useState(value);
    useEffect(() => setKeyword(value), [value]);
    const submit = (event: FormEvent) => {
        event.preventDefault();
        onSearch(keyword);
    };
    return (
        <form role="search" onSubmit={submit} className="space-y-1">
            <div className="flex gap-2">
                <input
                    type="search"
                    value={keyword}
                    placeholder={placeholder}
                    aria-label={searchLabel}
                    aria-describedby={`${testId}-hint`}
                    onChange={(event) => setKeyword(event.target.value)}
                    data-testid={testId}
                    className={CONTROL}
                />
                <Button type="submit" variant="secondary" className="shrink-0" testId={`${testId}-submit`}>
                    {searchLabel}
                </Button>
                {value !== '' ? (
                    <Button variant="ghost" onClick={() => onSearch('')} testId={`${testId}-clear`}>
                        {clearLabel}
                    </Button>
                ) : null}
            </div>
            <p
                id={`${testId}-hint`}
                className="text-xs text-gray-500 dark:text-gray-400"
                data-testid={`${testId}-hint`}
            >
                {plainLabel(hint)}
            </p>
        </form>
    );
}
