import '../css/app.css';
import { createInertiaApp, router } from '@inertiajs/react';
import { buildPageRegistry, createPageResolver, type PageModule } from '@gp247-core/lib/pages';
import { buildWidgetRegistry, configureWidgets } from '@gp247-core/lib/widgets';

// Application pages ("Welcome"), crate pages ("core::Dashboard") and pages of bundled extensions
// ("product-rating::Reviews"); see ADR-admin-shell-inertia-page-bundling, ADR-plugin-manager-bundled-plugin-ui-surfaces.
const pages = buildPageRegistry(import.meta.glob<PageModule>('./pages/**/*.tsx'), {
    ...import.meta.glob<PageModule>('../../crates/*/resources/js/pages/**/*.tsx'),
    ...import.meta.glob<PageModule>('../../extensions/*/resources/js/pages/**/*.tsx'),
});

// Dashboard and header widgets of the crates ("shop::LatestOrders"); see ADR-admin-shell-ui-slot-registry.
configureWidgets(buildWidgetRegistry(import.meta.glob<PageModule>('../../crates/*/resources/js/widgets/**/*.tsx')));

void createInertiaApp({
    serverHead: true,
    resolve: createPageResolver(pages) as never,
    progress: {
        color: '#F53003',
    },
});

if (import.meta.env.DEV && typeof document !== 'undefined') {
    document.addEventListener('laravel:restarted', (event) => {
        event.preventDefault();
        router.reload();
    });
}
