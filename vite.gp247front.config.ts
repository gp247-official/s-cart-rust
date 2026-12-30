/**
 * Builds the stylesheet of the GP247Front template shipped with S-Cart (ADR-frontend-template-dev-bundled-default-template):
 * Tailwind CSS through the Vite plugin the admin already uses, written into the template package and committed.
 */
import tailwindcss from '@tailwindcss/vite';

import { defineConfig } from 'vite-plus';

export default defineConfig({
    plugins: [tailwindcss()],
    // WHY: the application's public/ folder must not be copied into the template package.
    publicDir: false,
    build: {
        outDir: 'templates/GP247Front/public/css',
        emptyOutDir: false,
        rollupOptions: {
            input: 'resources/css/templates/gp247front.css',
            output: { assetFileNames: 'gp247front.css' },
        },
    },
});
