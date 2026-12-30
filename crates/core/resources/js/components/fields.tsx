/**
 * Form fields of the admin kit (ADR-admin-shell-react-component-kit): a labelled frame with hint and error, and
 * the controlled inputs placed in it. Every input reports its error to assistive technology.
 *
 * AI-DLC: unit admin-shell · story US-AUI-004
 * @aidlc-unit admin-shell
 * @aidlc-story US-AUI-004
 * @aidlc-story US-UI-003
 * @aidlc-adr ADR-admin-shell-react-component-kit
 */

import { plainLabel } from '../lib/i18n';
import { RichLabel } from './RichLabel';
import type { InputHTMLAttributes, ReactNode, SelectHTMLAttributes, TextareaHTMLAttributes } from 'react';

/** Look of every one-line control: 44px high, with an edge that is seen without its text. */
export const CONTROL =
    'block w-full min-h-11 rounded-md border border-field bg-white px-3 py-2 text-sm text-gray-900 disabled:bg-gray-100 disabled:text-gray-500 aria-invalid:border-red-600 dark:border-gray-500 dark:bg-gray-900 dark:text-gray-100 dark:disabled:bg-gray-800 dark:disabled:text-gray-400 dark:aria-invalid:border-red-400';

/** Ids of the hint and error lines of field `id`, for `aria-describedby`. */
export function describedBy(id: string, hint?: string | null, error?: string): string | undefined {
    const ids = [hint ? `${id}-hint` : null, error ? `${id}-error` : null].filter(Boolean);
    return ids.length > 0 ? ids.join(' ') : undefined;
}

type FormFieldProps = {
    id: string;
    label: string;
    hint?: string | null;
    error?: string;
    testId: string;
    children: ReactNode;
};

/** Label, control, hint and error of one field. */
export function FormField({ id, label, hint, error, testId, children }: FormFieldProps) {
    return (
        <div className="space-y-1" data-testid={`${testId}-field`}>
            <label htmlFor={id} className="block text-sm font-medium text-gray-700 dark:text-gray-200">
                {plainLabel(label)}
            </label>
            {children}
            {hint ? (
                <p id={`${id}-hint`} className="text-xs text-gray-500 dark:text-gray-400">
                    <RichLabel text={hint} />
                </p>
            ) : null}
            {error ? (
                <p
                    id={`${id}-error`}
                    className="text-sm text-red-600 dark:text-red-400"
                    data-testid={`${testId}-error`}
                >
                    {error}
                </p>
            ) : null}
        </div>
    );
}

type InputProps = Omit<InputHTMLAttributes<HTMLInputElement>, 'onChange' | 'value'> & {
    id: string;
    value: string;
    invalid?: boolean;
    describedById?: string;
    testId: string;
    onChange: (value: string) => void;
};

/** A one-line input. */
export function Input({ id, value, invalid, describedById, testId, onChange, ...rest }: InputProps) {
    return (
        <input
            id={id}
            name={id}
            value={value}
            onChange={(event) => onChange(event.target.value)}
            aria-invalid={invalid || undefined}
            aria-describedby={describedById}
            data-testid={testId}
            className={CONTROL}
            {...rest}
        />
    );
}

type TextareaProps = Omit<TextareaHTMLAttributes<HTMLTextAreaElement>, 'onChange' | 'value'> & {
    id: string;
    value: string;
    invalid?: boolean;
    describedById?: string;
    testId: string;
    onChange: (value: string) => void;
};

/** A multi-line input. */
export function Textarea({ id, value, invalid, describedById, testId, onChange, rows = 4, ...rest }: TextareaProps) {
    return (
        <textarea
            id={id}
            name={id}
            value={value}
            rows={rows}
            onChange={(event) => onChange(event.target.value)}
            aria-invalid={invalid || undefined}
            aria-describedby={describedById}
            data-testid={testId}
            className={CONTROL}
            {...rest}
        />
    );
}

/** A choice of a select. */
export type SelectOption = { value: string; label: string };

type SelectProps = Omit<SelectHTMLAttributes<HTMLSelectElement>, 'onChange' | 'value'> & {
    id: string;
    value: string;
    options: SelectOption[];
    invalid?: boolean;
    describedById?: string;
    testId: string;
    onChange: (value: string) => void;
};

/** A drop-down choice. */
export function Select({ id, value, options, invalid, describedById, testId, onChange, ...rest }: SelectProps) {
    return (
        <select
            id={id}
            name={id}
            value={value}
            onChange={(event) => onChange(event.target.value)}
            aria-invalid={invalid || undefined}
            aria-describedby={describedById}
            data-testid={testId}
            className={CONTROL}
            {...rest}
        >
            {options.map((option) => (
                <option key={option.value} value={option.value}>
                    {option.label}
                </option>
            ))}
        </select>
    );
}

type ToggleProps = {
    id: string;
    checked: boolean;
    label: string;
    disabled?: boolean;
    describedById?: string;
    testId: string;
    onChange: (checked: boolean) => void;
};

/** An on / off switch, announced as a switch. */
export function Toggle({ id, checked, label, disabled, describedById, testId, onChange }: ToggleProps) {
    return (
        <button
            id={id}
            type="button"
            role="switch"
            aria-checked={checked}
            aria-label={label}
            aria-describedby={describedById}
            disabled={disabled}
            onClick={() => onChange(!checked)}
            data-testid={testId}
            className={`relative inline-flex h-6 w-11 shrink-0 rounded-full border-2 border-transparent transition-colors focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-brand-600 disabled:cursor-not-allowed disabled:opacity-60 ${
                checked ? 'bg-brand-600' : 'bg-gray-300 dark:bg-gray-600'
            }`}
        >
            <span
                aria-hidden="true"
                className={`inline-block h-5 w-5 transform rounded-full bg-white shadow transition ${checked ? 'translate-x-5' : 'translate-x-0'}`}
            />
        </button>
    );
}
