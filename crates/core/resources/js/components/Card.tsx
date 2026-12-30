/**
 * Surfaces of the admin kit (ADR-admin-shell-react-component-kit): a titled card, a colored state and
 * the empty state of a list.
 *
 * AI-DLC: unit admin-shell · story US-AUI-001
 * @aidlc-unit admin-shell
 * @aidlc-story US-AUI-001
 * @aidlc-story US-UI-002
 * @aidlc-adr ADR-admin-shell-react-component-kit
 */

import { useEffect, useState, type ReactNode } from 'react';
import { Icon } from './Icon';
import { RichLabel } from './RichLabel';

/** The white surface of a panel. */
export const SURFACE = 'rounded-lg border border-gray-200 bg-white dark:border-gray-700 dark:bg-gray-800';

type CardProps = {
    title?: string;
    hint?: string | null;
    actions?: ReactNode;
    /** The content reaches the edges, as a table does. */
    flush?: boolean;
    id?: string;
    testId?: string;
    children: ReactNode;
};

/** A white panel with an optional title line and actions. */
export function Card({ title, hint, actions, flush = false, id, testId, children }: CardProps) {
    return (
        <section id={id} className={`min-w-0 scroll-mt-20 ${SURFACE}`} data-testid={testId}>
            {title || actions ? (
                <header className="flex min-h-13 flex-wrap items-center justify-between gap-x-4 gap-y-2 border-b border-gray-200 px-4 py-2 dark:border-gray-700">
                    <div className="min-w-0">
                        {title ? (
                            <h2 className="text-base font-semibold text-gray-900 dark:text-gray-100">{title}</h2>
                        ) : null}
                        {hint ? (
                            <p className="mt-0.5 text-sm text-gray-500 dark:text-gray-400">
                                <RichLabel text={hint} />
                            </p>
                        ) : null}
                    </div>
                    {actions}
                </header>
            ) : null}
            <div className={flush ? undefined : 'p-4'}>{children}</div>
        </section>
    );
}

type FoldCardProps = {
    title: string;
    /** Anything new and not `null` opens the card: the refused fields inside, say. */
    openFor?: unknown;
    testId?: string;
    children: ReactNode;
};

/** A panel for what is seldom changed: closed until somebody opens it, or a field inside needs attention. */
export function FoldCard({ title, openFor = null, testId, children }: FoldCardProps) {
    const [open, setOpen] = useState(openFor !== null);
    useEffect(() => {
        if (openFor !== null) {
            setOpen(true);
        }
    }, [openFor]);
    return (
        <details
            open={open}
            onToggle={(event) => setOpen(event.currentTarget.open)}
            className={`group min-w-0 ${SURFACE}`}
            data-testid={testId}
        >
            <summary className="flex min-h-13 list-none items-center justify-between gap-4 px-4 py-2 text-base font-semibold text-gray-900 dark:text-gray-100 [&::-webkit-details-marker]:hidden">
                {title}
                <Icon name="chevron-down" className="size-4 transition-transform group-open:rotate-180" />
            </summary>
            <div className="border-t border-gray-200 p-4 dark:border-gray-700">{children}</div>
        </details>
    );
}

/** What a list shows when it has no row. */
export function EmptyState({ message, testId }: { message: string; testId: string }) {
    return (
        <p className="px-4 py-6 text-center text-sm text-gray-500 dark:text-gray-400" data-testid={testId}>
            {message}
        </p>
    );
}

/** What a state means to the shop: just in, waiting for somebody, finished, not started, or gone wrong. */
export type Tone = 'new' | 'todo' | 'done' | 'idle' | 'bad';

const TONES: Record<Tone, string> = {
    new: 'bg-blue-100 text-blue-900 dark:bg-blue-950 dark:text-blue-200',
    todo: 'bg-amber-100 text-amber-900 dark:bg-amber-950 dark:text-amber-200',
    done: 'bg-green-100 text-green-900 dark:bg-green-950 dark:text-green-200',
    idle: 'bg-gray-200 text-gray-700 dark:bg-gray-700 dark:text-gray-200',
    bad: 'bg-red-100 text-red-900 dark:bg-red-950 dark:text-red-200',
};

/** A state in words on the color of its meaning. */
export function Badge({ tone, testId, children }: { tone: Tone; testId?: string; children: ReactNode }) {
    return (
        <span
            className={`inline-block rounded-sm px-2 py-0.5 text-xs font-semibold whitespace-nowrap ${TONES[tone]}`}
            data-testid={testId}
            data-tone={tone}
        >
            {children}
        </span>
    );
}

/** Whether a record is switched on, in the words of the screen. */
export function SwitchBadge({ on, label }: { on: boolean; label: string }) {
    return <Badge tone={on ? 'done' : 'idle'}>{label}</Badge>;
}
