/**
 * A select with a filter box for long option lists (categories, products of a store…): typing narrows the options,
 * the chosen value stays even when filtered out, and an empty option clears the choice.
 *
 * AI-DLC: unit admin-shell · story US-AUI-004
 * @aidlc-unit admin-shell
 * @aidlc-story US-AUI-004
 * @aidlc-story US-UI-003
 * @aidlc-adr ADR-admin-shell-react-component-kit
 */

import { useState } from 'react';
import { CONTROL, type SelectOption } from './fields';

type SearchableSelectProps = {
    id: string;
    value: string;
    options: SelectOption[];
    /** Label of the empty option (no choice). */
    emptyLabel: string;
    filterPlaceholder: string;
    disabled?: boolean;
    invalid?: boolean;
    describedById?: string;
    onChange: (value: string) => void;
    testId: string;
};

/** A shorter list is read at a glance: a box to search in it would only be in the way. */
const LONG_LIST = 12;

/** Options whose label holds `filter` (case-insensitive), the chosen one kept. */
export function filterOptions(options: SelectOption[], filter: string, chosen: string): SelectOption[] {
    const needle = filter.trim().toLowerCase();
    if (needle === '') {
        return options;
    }
    return options.filter((option) => option.value === chosen || option.label.toLowerCase().includes(needle));
}

/** Filter box above a select. */
export function SearchableSelect({
    id,
    value,
    options,
    emptyLabel,
    filterPlaceholder,
    disabled,
    invalid,
    describedById,
    onChange,
    testId,
}: SearchableSelectProps) {
    const [filter, setFilter] = useState('');
    const shown = filterOptions(options, filter, value);
    return (
        <div className="space-y-1" data-testid={testId}>
            {options.length > LONG_LIST ? (
                <input
                    type="search"
                    value={filter}
                    placeholder={filterPlaceholder}
                    aria-label={filterPlaceholder}
                    aria-controls={id}
                    disabled={disabled}
                    onChange={(event) => setFilter(event.target.value)}
                    className={CONTROL}
                    data-testid={`${testId}-filter`}
                />
            ) : null}
            <select
                id={id}
                value={value}
                disabled={disabled}
                aria-invalid={invalid || undefined}
                aria-describedby={describedById}
                onChange={(event) => onChange(event.target.value)}
                className={CONTROL}
                data-testid={`${testId}-select`}
            >
                <option value="">{emptyLabel}</option>
                {shown.map((option) => (
                    <option key={option.value} value={option.value}>
                        {option.label}
                    </option>
                ))}
            </select>
        </div>
    );
}
