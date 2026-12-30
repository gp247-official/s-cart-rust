/*
 * Menus of a page (no library). An open `<details data-gp247-menu>` closes with Escape and with a click elsewhere.
 * Without JavaScript the menus still open and close by their own button; menus with the same `name` never stay open
 * together. Load it on every page that has such menus: `<script src="{{ asset('gp247-menus.js') }}" defer></script>`.
 */
(function () {
    'use strict';

    document.addEventListener('click', function (event) {
        document.querySelectorAll('details[data-gp247-menu][open]').forEach(function (menu) {
            if (!menu.contains(event.target)) {
                menu.open = false;
            }
        });
    });

    document.addEventListener('keydown', function (event) {
        if (event.key !== 'Escape') {
            return;
        }
        document.querySelectorAll('details[data-gp247-menu][open]').forEach(function (menu) {
            var inside = menu.contains(document.activeElement);
            menu.open = false;
            if (inside) {
                menu.querySelector('summary').focus();
            }
        });
    });
})();
