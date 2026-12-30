/**
 * A filterable list of checkboxes for picking several records (roles, permissions, administrators, routes).
 *
 * AI-DLC: unit rbac · story US-RBAC-003
 * @aidlc-unit rbac
 * @aidlc-story US-RBAC-003
 * @aidlc-adr ADR-admin-shell-react-component-kit
 */

import { useId, useState } from 'react';
import { CONTROL } from './fields';

/** A choice of the list. */
export type CheckboxChoice = { id: string; label: string; hint?: string };

type CheckboxListProps = {
    label: string;
    choices: CheckboxChoice[];
    selected: string[];
    onChange: (selected: string[]) => void;
    filterPlaceholder: string;
    emptyLabel: string;
    error?: string;
    disabled?: boolean;
    testId: string;
};

/** The checked ids after toggling `id`, keeping the order of `choices`. */
export function toggled(choices: CheckboxChoice[], selected: string[], id: string): string[] {
    const next = selected.includes(id) ? selected.filter((item) => item !== id) : [...selected, id];
    return choices.map((choice) => choice.id).filter((choiceId) => next.includes(choiceId));
}

/** Choices whose label or hint contains `filter`, ignoring case and outer spaces. */
export function filtered(choices: CheckboxChoice[], filter: string): CheckboxChoice[] {
    const needle = filter.trim().toLowerCase();
    if (needle === '') {
        return choices;
    }
    return choices.filter((choice) => `${choice.label} ${choice.hint ?? ''}`.toLowerCase().includes(needle));
}

/** Checkbox list with a filter box. */
export function CheckboxList(props: CheckboxListProps) {
    const { label, choices, selected, onChange, filterPlaceholder, emptyLabel, error, disabled, testId } = props;
    const [filter, setFilter] = useState('');
    const id = useId();
    const shown = filtered(choices, filter);
    return (
        <fieldset
            // WHY: a fieldset is never narrower than its content unless told so.
            className="min-w-0 space-y-2"
            data-testid={`${testId}-field`}
            aria-describedby={error ? `${id}-error` : undefined}
        >
            <legend className="block text-sm font-medium text-gray-700 dark:text-gray-200">
                {label} <span className="text-xs text-gray-500 dark:text-gray-400">({selected.length})</span>
            </legend>
            {choices.length > 8 ? (
                <input
                    type="search"
                    value={filter}
                    placeholder={filterPlaceholder}
                    aria-label={filterPlaceholder}
                    onChange={(event) => setFilter(event.target.value)}
                    className={CONTROL}
                    data-testid={`${testId}-filter`}
                />
            ) : null}
            {choices.length === 0 ? (
                <p className="text-sm text-gray-500 dark:text-gray-400" data-testid={`${testId}-empty`}>
                    {emptyLabel}
                </p>
            ) : (
                <ul className="max-h-60 space-y-1 overflow-y-auto rounded-md border border-gray-200 p-2 dark:border-gray-700">
                    {shown.map((choice) => (
                        <li key={choice.id}>
                            <label className="flex items-start gap-2 text-sm">
                                <input
                                    type="checkbox"
                                    checked={selected.includes(choice.id)}
                                    disabled={disabled}
                                    onChange={() => onChange(toggled(choices, selected, choice.id))}
                                    className="mt-0.5"
                                    data-testid={`${testId}-option-${choice.id}`}
                                />
                                <span>
                                    {choice.label}
                                    {choice.hint ? (
                                        <span className="ml-1 font-mono text-xs text-gray-500 dark:text-gray-400">
                                            {choice.hint}
                                        </span>
                                    ) : null}
                                </span>
                            </label>
                        </li>
                    ))}
                </ul>
            )}
            {error ? (
                <p
                    id={`${id}-error`}
                    className="text-sm text-red-600 dark:text-red-400"
                    data-testid={`${testId}-error`}
                >
                    {error}
                </p>
            ) : null}
        </fieldset>
    );
}
