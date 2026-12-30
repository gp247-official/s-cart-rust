/**
 * Button of the admin kit (ADR-admin-shell-react-component-kit): one look for every action, busy state while a
 * request is in flight.
 *
 * AI-DLC: unit admin-shell · story US-AUI-004
 * @aidlc-unit admin-shell
 * @aidlc-story US-AUI-004
 * @aidlc-adr ADR-admin-shell-react-component-kit
 */

import { Link } from '@inertiajs/react';
import type { ButtonHTMLAttributes, ComponentProps, ReactNode, Ref } from 'react';

/**
 * Look of a button. `primary` is the one thing to do in its part of the screen; `danger` leads to a deletion and stays an
 * outline, so it never competes with it; `destroy` is the deletion itself, inside a confirmation. In a table, `success` turns
 * something on and `caution` turns it off.
 */
export type ButtonVariant = 'primary' | 'secondary' | 'success' | 'caution' | 'danger' | 'destroy' | 'ghost';

/** `sm` is for tables and card headings. */
export type ButtonSize = 'md' | 'sm';

const VARIANTS: Record<ButtonVariant, string> = {
    primary: 'bg-brand-600 text-white hover:bg-brand-700',
    secondary:
        'border border-field bg-white text-gray-900 hover:bg-gray-100 dark:border-gray-600 dark:bg-gray-800 dark:text-gray-100 dark:hover:bg-gray-700',
    success:
        'border border-green-700 bg-white text-green-800 hover:bg-green-50 dark:border-green-600 dark:bg-gray-800 dark:text-green-300 dark:hover:bg-green-950',
    caution:
        'border border-amber-600 bg-white text-amber-800 hover:bg-amber-50 dark:border-amber-600 dark:bg-gray-800 dark:text-amber-300 dark:hover:bg-amber-950',
    danger: 'border border-red-700 bg-white text-red-700 hover:bg-red-50 dark:border-red-500 dark:bg-gray-800 dark:text-red-300 dark:hover:bg-red-950',
    destroy: 'bg-red-700 text-white hover:bg-red-800',
    ghost: 'text-gray-700 hover:bg-gray-100 dark:text-gray-200 dark:hover:bg-gray-700',
};

const SIZES: Record<ButtonSize, string> = { md: 'min-h-11 px-4 py-2', sm: 'min-h-9 px-3 py-1 whitespace-nowrap' };

/** Classes of a button, for the elements that only look like one. */
export function buttonClass(variant: ButtonVariant = 'primary', size: ButtonSize = 'md', className = ''): string {
    return `inline-flex items-center justify-center gap-2 rounded-md text-sm font-semibold disabled:cursor-not-allowed disabled:opacity-60 ${SIZES[size]} ${VARIANTS[variant]} ${className}`.trimEnd();
}

type ButtonProps = Omit<ButtonHTMLAttributes<HTMLButtonElement>, 'children'> & {
    variant?: ButtonVariant;
    size?: ButtonSize;
    busy?: boolean;
    testId: string;
    ref?: Ref<HTMLButtonElement>;
    children: ReactNode;
};

/** A button; `busy` disables it until the request ends. */
export function Button({
    variant = 'primary',
    size = 'md',
    busy = false,
    testId,
    children,
    type = 'button',
    disabled,
    className,
    ...rest
}: ButtonProps) {
    return (
        <button
            type={type}
            disabled={disabled || busy}
            aria-busy={busy || undefined}
            data-testid={testId}
            className={buttonClass(variant, size, className)}
            {...rest}
        >
            {children}
        </button>
    );
}

type ButtonLinkProps = Omit<ComponentProps<typeof Link>, 'size'> & {
    variant?: ButtonVariant;
    size?: ButtonSize;
    testId: string;
};

/** A link to another screen that looks like a button. */
export function ButtonLink({ variant = 'secondary', size = 'md', testId, className, ...rest }: ButtonLinkProps) {
    return <Link data-testid={testId} className={buttonClass(variant, size, className)} {...rest} />;
}
