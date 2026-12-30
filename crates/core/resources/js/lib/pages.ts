/**
 * Resolves Inertia page names to page modules for an application built on GP247
 * (ADR-admin-shell-inertia-page-bundling).
 *
 * - Application pages: `resources/js/pages/Users/Show.tsx` is `Users/Show`.
 * - Crate pages: `crates/<crate>/resources/js/pages/auth/Login.tsx` is `<crate>::auth/Login`.
 * - Bundled extension pages: `extensions/<dir>/resources/js/pages/Reviews.tsx` is `<dir>::Reviews`
 *   (ADR-plugin-manager-bundled-plugin-ui-surfaces).
 *
 * An application calls `import.meta.glob` itself (Vite needs literal patterns) and hands both maps here.
 *
 * AI-DLC: unit admin-shell · story US-admin-shell-inertia-react-shell
 * @aidlc-unit admin-shell
 * @aidlc-story US-admin-shell-inertia-react-shell
 * @aidlc-adr ADR-admin-shell-inertia-page-bundling
 * @aidlc-adr ADR-plugin-manager-bundled-plugin-ui-surfaces
 */

export type PageModule = { default: unknown };
export type PageLoader = () => Promise<PageModule>;

/** Separator between a crate and its page, as in `core::Dashboard`. */
export const CRATE_SEPARATOR = '::';

const APP_PAGE = /^\.\/pages\/(.+)\.(tsx|jsx|ts|js)$/;
const CRATE_PAGE = /^(?:\.\.\/)+(?:crates|extensions)\/([^/]+)\/resources\/js\/pages\/(.+)\.(tsx|jsx|ts|js)$/;

/** The Inertia name of a page file found by `import.meta.glob`, or `null` for a path outside both page trees. */
export function pageName(path: string): string | null {
    const app = APP_PAGE.exec(path);
    if (app) {
        return app[1];
    }
    const crate = CRATE_PAGE.exec(path);
    if (crate) {
        return `${crate[1]}${CRATE_SEPARATOR}${crate[2]}`;
    }
    return null;
}

/** Every page of the application and its crates, by Inertia name. */
export function buildPageRegistry(
    appPages: Record<string, PageLoader>,
    cratePages: Record<string, PageLoader>,
): Map<string, PageLoader> {
    const registry = new Map<string, PageLoader>();
    for (const [path, loader] of [...Object.entries(appPages), ...Object.entries(cratePages)]) {
        const name = pageName(path);
        if (name !== null) {
            registry.set(name, loader);
        }
    }
    return registry;
}

/** The `resolve` function of `createInertiaApp`: loads a page by name, failing loudly for an unknown name. */
export function createPageResolver(registry: Map<string, PageLoader>): (name: string) => Promise<unknown> {
    return async (name: string) => {
        const loader = registry.get(name);
        if (loader === undefined) {
            throw new Error(`Inertia page not found: ${name}`);
        }
        const module = await loader();
        return module.default;
    };
}
