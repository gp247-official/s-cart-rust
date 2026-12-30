/**
 * Small form controls shared by the admin sign-in screens and settings pages
 * (the full kit lands with ADR-admin-shell-react-component-kit).
 *
 * AI-DLC: unit admin-shell · story US-admin-shell-inertia-react-shell
 * @aidlc-unit admin-shell
 * @aidlc-story US-admin-shell-inertia-react-shell
 */

import type { InputHTMLAttributes, ReactNode } from 'react';
import { buttonClass } from './Button';
import { CONTROL } from './fields';

type TextFieldProps = Omit<InputHTMLAttributes<HTMLInputElement>, 'onChange' | 'value'> & {
    label: string;
    name: string;
    value: string;
    error?: string;
    testId: string;
    onChange: (value: string) => void;
};

/** A labelled text input with its validation error underneath. */
export function TextField({ label, name, value, error, testId, onChange, ...input }: TextFieldProps) {
    const errorId = error ? `${name}-error` : undefined;
    return (
        <div className="space-y-1">
            <label htmlFor={name} className="block text-sm font-medium text-gray-700 dark:text-gray-200">
                {label}
            </label>
            <input
                id={name}
                name={name}
                value={value}
                onChange={(event) => onChange(event.target.value)}
                aria-invalid={error ? true : undefined}
                aria-describedby={errorId}
                data-testid={testId}
                className={CONTROL}
                {...input}
            />
            {error ? (
                <p id={errorId} className="text-sm text-red-600 dark:text-red-400" data-testid={`${testId}-error`}>
                    {error}
                </p>
            ) : null}
        </div>
    );
}

type CheckboxProps = {
    label: string;
    name: string;
    checked: boolean;
    testId: string;
    onChange: (checked: boolean) => void;
};

/** A labelled checkbox. */
export function Checkbox({ label, name, checked, testId, onChange }: CheckboxProps) {
    return (
        <label htmlFor={name} className="flex items-center gap-2 text-sm text-gray-700 dark:text-gray-200">
            <input
                id={name}
                name={name}
                type="checkbox"
                checked={checked}
                onChange={(event) => onChange(event.target.checked)}
                data-testid={testId}
                className="h-4 w-4 rounded border-field dark:border-gray-500 text-brand-600 dark:text-brand-300"
            />
            {label}
        </label>
    );
}

/** The primary submit button of a form; disabled while the request is in flight. */
export function SubmitButton({ children, busy, testId }: { children: ReactNode; busy: boolean; testId: string }) {
    return (
        <button type="submit" disabled={busy} data-testid={testId} className={buttonClass('primary', 'md', 'w-full')}>
            {children}
        </button>
    );
}

/** A one-shot status message (flash) above a form. */
export function StatusMessage({ message, testId }: { message?: string; testId: string }) {
    if (!message) {
        return null;
    }
    return (
        <p
            role="status"
            data-testid={testId}
            className="rounded-md border border-green-300 bg-green-50 px-3 py-2 text-sm font-semibold text-green-800 dark:border-green-800 dark:bg-green-950 dark:text-green-200"
        >
            {message}
        </p>
    );
}
