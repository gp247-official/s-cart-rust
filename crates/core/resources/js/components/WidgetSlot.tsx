/**
 * Renders one registered widget by name; a widget no installed crate ships, or one that fails while loading or
 * rendering, renders nothing, so a removed or broken plugin never breaks the dashboard or the header.
 *
 * AI-DLC: unit admin-shell · story US-admin-shell-plugin-ui-slots
 * @aidlc-unit admin-shell
 * @aidlc-story US-admin-shell-plugin-ui-slots
 * @aidlc-story US-UI-009
 */

import { Component, Suspense, lazy, type ComponentType, type LazyExoticComponent, type ReactNode } from 'react';
import { widgetLoader } from '../lib/widgets';

/** What every widget is given: its key, for the figures of a dashboard widget. */
type WidgetComponent = ComponentType<{ widget: string }>;

const cache = new Map<string, LazyExoticComponent<WidgetComponent>>();

/** The lazy component of a widget, created once per name. */
function lazyWidget(name: string): LazyExoticComponent<WidgetComponent> | null {
    const cached = cache.get(name);
    if (cached) {
        return cached;
    }
    const loader = widgetLoader(name);
    if (loader === undefined) {
        return null;
    }
    const component = lazy(async () => ({ default: (await loader()).default as WidgetComponent }));
    cache.set(name, component);
    return component;
}

type WidgetSlotProps = { component: string; widget?: string };

/** Catches a failing widget so the rest of the page keeps working. */
class WidgetBoundary extends Component<{ name: string; children: ReactNode }, { failed: boolean }> {
    state = { failed: false };

    /** Switches to the empty state after a render or load error below. */
    static getDerivedStateFromError(): { failed: boolean } {
        return { failed: true };
    }

    /** Reports the failure to the browser console for the site's developer. */
    componentDidCatch(error: unknown): void {
        console.error(`Widget ${this.props.name} failed`, error);
    }

    /** The widget, or nothing once it failed. */
    render(): ReactNode {
        return this.state.failed ? null : this.props.children;
    }
}

/** One widget slot. */
export default function WidgetSlot({ component, widget = '' }: WidgetSlotProps) {
    const Widget = lazyWidget(component);
    if (Widget === null) {
        return null;
    }
    return (
        <WidgetBoundary name={component}>
            <Suspense fallback={null}>
                <Widget widget={widget} />
            </Suspense>
        </WidgetBoundary>
    );
}
