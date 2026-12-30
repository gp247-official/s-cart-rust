import { describe, expect, it } from 'vite-plus/test';

import { buildWidgetRegistry, configureWidgets, widgetLoader, widgetName, widgetSpan } from './widgets';

describe('widgetName', () => {
    it('names crate widgets with the crate directory and a double colon', () => {
        expect(widgetName('../../crates/shop/resources/js/widgets/LatestOrders.tsx')).toBe('shop::LatestOrders');
        expect(widgetName('../../crates/core/resources/js/widgets/alerts/Shield.tsx')).toBe('core::alerts/Shield');
    });

    it('ignores files outside a widgets directory', () => {
        expect(widgetName('../../crates/core/resources/js/pages/Dashboard.tsx')).toBeNull();
        expect(widgetName('./widgets/Clock.tsx')).toBeNull();
    });
});

describe('widget registry', () => {
    it('finds a configured widget and leaves an unknown one empty', () => {
        const loader = async () => ({ default: 'orders' });
        configureWidgets(
            buildWidgetRegistry({
                '../../crates/shop/resources/js/widgets/LatestOrders.tsx': loader,
                '../../crates/shop/resources/js/pages/Orders.tsx': loader,
            }),
        );
        expect(widgetLoader('shop::LatestOrders')).toBe(loader);
        expect(widgetLoader('shop::Orders')).toBeUndefined();
        expect(widgetLoader('reports::Clock')).toBeUndefined();
    });
});

describe('widgetSpan', () => {
    it('lays a widget over its width in grid columns, full width on small screens', () => {
        expect(widgetSpan(4)).toBe('col-span-12 sm:col-span-4');
        expect(widgetSpan(3)).toBe('col-span-12 sm:col-span-6 lg:col-span-3');
        expect(widgetSpan(12)).toBe('col-span-12 lg:col-span-12');
    });

    it('keeps out-of-range widths inside the grid', () => {
        expect(widgetSpan(0)).toBe('col-span-12 lg:col-span-12');
        expect(widgetSpan(30)).toBe('col-span-12 lg:col-span-12');
        expect(widgetSpan(-2)).toBe('col-span-12 sm:col-span-6 lg:col-span-1');
    });
});
