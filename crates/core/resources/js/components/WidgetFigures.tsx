/**
 * Figures of a dashboard widget, which arrive after the page: a waiting text until then, and a sentence when the server
 * could not read them.
 *
 * AI-DLC: unit admin-shell · story US-AUI-005
 * @aidlc-unit admin-shell
 * @aidlc-story US-AUI-005
 * @aidlc-adr ADR-admin-shell-dashboard-widget-data
 */

import { Deferred, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';
import { useT } from '../lib/i18n';

/** What the dashboard gives a widget. */
export type WidgetProps = { widget: string };

type WidgetFiguresProps<T> = WidgetProps & { children: (figures: T) => ReactNode };

/** Shows `children` with the figures of `widget`. */
export function WidgetFigures<T>({ widget, children }: WidgetFiguresProps<T>) {
    const t = useT();
    const failed = <Note text={t('admin.dashboard.figures_failed')} testId="admin-shell-widget-failed" />;
    return (
        <Deferred
            data="widgetData"
            fallback={<Note text={t('admin.dashboard.figures_loading')} testId="admin-shell-widget-waiting" />}
            rescue={failed}
        >
            <Loaded widget={widget} failed={failed}>
                {children}
            </Loaded>
        </Deferred>
    );
}

/** The figures once they are there. */
function Loaded<T>({ widget, failed, children }: WidgetFiguresProps<T> & { failed: ReactNode }) {
    const data = usePage().props.widgetData as Record<string, T | null> | undefined;
    const figures = data?.[widget];
    // Without an entry the administrator may not have them, which is no failure.
    return figures === undefined ? null : figures === null ? failed : children(figures);
}

/** A plain text in place of the figures. */
function Note({ text, testId }: { text: string; testId: string }) {
    return (
        <p className="py-4 text-sm text-gray-500 dark:text-gray-400" data-testid={testId}>
            {text}
        </p>
    );
}
