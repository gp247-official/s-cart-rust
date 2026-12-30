import inertia from '@inertiajs/vite';
import tailwindcss from '@tailwindcss/vite';
import react from '@vitejs/plugin-react';
import laravel from 'laravel-vite-plugin';
import { fileURLToPath } from 'node:url';

import { defineConfig, lazyPlugins } from 'vite-plus';

export default defineConfig(({ isSsrBuild }) => ({
    lint: {
        ignorePatterns: ['public/**', 'bootstrap/ssr/**', 'storage/**', 'target/**', 'templates/**'],
        options: { denyWarnings: true, typeAware: true, typeCheck: true },
    },
    fmt: {
        printWidth: 120,
        tabWidth: 4,
        singleQuote: true,
        // Seeds and test vectors are generated from S-Cart PHP and compared byte for byte with the canonical
        // copies, so the formatter must leave them as they are.
        ignorePatterns: [
            '**/*.md',
            'resources/views/**',
            'aidlc-docs/**',
            'crates/*/resources/**/*.json',
            'crates/*/tests/vectors/**',
            'extensions/*/tests/vectors/**',
            // Jinja views and test templates: the HTML formatter does not understand template tags.
            'crates/*/resources/theme/**/*.html',
            'crates/*/resources/views/**/*.html',
            'crates/*/tests/fixtures/templates/**',
            'extensions/*/resources/views/**',
            'templates/**',
            'extensions/*/resources/**/*.json',
        ],
    },
    plugins: lazyPlugins(() => [
        laravel({
            input: 'resources/js/app.tsx',
            refresh: ['resources/views/**'],
            // The Rust server uses HTTP by default.
            detectTls: false,
        }),
        inertia(),
        react(),
        tailwindcss(),
    ]),
    build: {
        // Production bundles ship without source maps; `gp247:doctor` warns if any appear (US-security-headers-no-source-maps).
        sourcemap: false,
    },
    resolve: {
        // One alias per GP247 crate whose React code the application imports (ADR-admin-shell-inertia-page-bundling).
        alias: {
            '@gp247-core': fileURLToPath(new URL('./crates/core/resources/js', import.meta.url)),
            '@gp247-front': fileURLToPath(new URL('./crates/front/resources/js', import.meta.url)),
        },
    },
    test: {
        include: ['resources/js/**/*.test.ts', 'crates/*/resources/js/**/*.test.ts'],
        reporters: ['default', ['junit', { outputFile: 'test-results/vitest-junit.xml' }]],
    },
    ssr: isSsrBuild ? { noExternal: true } : undefined,
    server: {
        host: 'localhost',
        // The app writes to storage/ and Cargo to target/: neither is a change to the frontend.
        watch: { ignored: ['**/storage/**', '**/target/**'] },
    },
}));
